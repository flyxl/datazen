//! Native Agent bridge for explicitly selected, visible user workflows.

use std::collections::HashSet;
use std::sync::Arc;

use datazen::ai::application::tool_bridge::{
    parse_and_validate_arguments, parse_bridge_tool, truncate_bridge_result, workflow_input_schema,
    workflow_is_read_only, workflow_tool_definition, BridgeToolDecision, WORKFLOW_TOOL_PREFIX,
};
use datazen::ai::domain::types::{ToolCall, ToolDefinition};
use datazen::execution::domain::permission::McpPermissionMode;
use datazen::workflow::application::host::WorkflowHost;
use datazen::workflow::domain::command::WorkflowCommandStep;
use datazen::workflow::domain::error::WorkflowError;
use datazen::workflow::domain::model::{ErrorHandlingConfig, WorkflowDefinition, WorkflowStep};
use datazen::workflow::engine::executor::{WorkflowExecuteOptions, WorkflowExecutor};
use datazen_driver_api::{CommandResult, MultiQueryResult, StatementResult};
use datazen_ui_api::{NativeQueryDatabase, WorkflowExecutionResult as UiWorkflowResult};
use serde_json::{json, Map, Value};
use tokio_util::sync::CancellationToken;

use super::native_ai_write::{ReviewHost, Target};
use crate::native_approval_bridge::ApprovalBridge;

use super::native_ai_chat_tools::{AgentTurn, AuthorizedWorkflowCall};

const MAX_APPROVAL_PLAN_BYTES: usize = 64 * 1024;
const WORKFLOW_APPROVAL_TIMEOUT_MS: u64 = 300_000;

pub(super) async fn definitions(host: &ReviewHost, target: Option<&Target>) -> Vec<ToolDefinition> {
    let Some(target) = target.filter(|target| host.target_is_attached(target)) else {
        return Vec::new();
    };
    let Ok(selected) = selected_ids(host) else {
        return Vec::new();
    };
    if selected.is_empty() {
        return Vec::new();
    }

    let scope = crate::dashboards::host_scope();
    let visible = host.workflows_for_ai_tools().list_definitions(&scope).await;
    selected_workflow_tools(visible, &selected, &target.database)
}

fn selected_workflow_tools(
    visible: Vec<WorkflowDefinition>,
    selected: &HashSet<String>,
    target: &NativeQueryDatabase,
) -> Vec<ToolDefinition> {
    let counts = visible.iter().fold(
        std::collections::HashMap::<String, usize>::new(),
        |mut map, row| {
            *map.entry(row.id.clone()).or_insert(0usize) += 1;
            map
        },
    );
    visible
        .into_iter()
        .filter(|workflow| selected.contains(&workflow.id))
        .filter(|workflow| counts.get(&workflow.id) == Some(&1))
        .filter(|workflow| workflow_target_matches(workflow, target))
        .filter(workflow_supported)
        .map(|workflow| {
            workflow_tool_definition(
                &workflow.id,
                &workflow.name,
                &workflow.description,
                &workflow.variables,
            )
        })
        .collect()
}

pub(super) async fn authorize(
    turn: &AgentTurn<'_>,
    request_id: &str,
    tool: &str,
    arguments: &str,
    cancel: Option<&CancellationToken>,
) -> BridgeToolDecision {
    let Some(workflow_id) = workflow_id(tool) else {
        return denied("This Native host only supports selected workflow tools.");
    };
    if cancel.is_some_and(CancellationToken::is_cancelled) || turn.cancel.is_cancelled() {
        return BridgeToolDecision::Cancel;
    }
    let Some(target) = turn.target.as_ref() else {
        return denied("Workflow tools require an active query target.");
    };
    if !turn.host.target_is_attached(target) {
        return denied("The active query target is no longer attached.");
    }
    let workflow = match resolve_enabled_workflow(turn.host, workflow_id, &target.database).await {
        Ok(workflow) => workflow,
        Err(reason) => return denied(reason),
    };
    let variables = match parse_and_validate_arguments(
        arguments,
        &workflow_input_schema(&workflow.variables),
    ) {
        Ok(variables) => variables,
        Err(_) => return denied("The workflow arguments do not match its declared inputs."),
    };

    if !workflow_is_read_only(&workflow) {
        let approval = match workflow_approval_payload(&workflow, &variables) {
            Ok(payload) => payload,
            Err(decision) => return decision,
        };
        let Some(approvals) = turn.approvals.as_ref() else {
            return denied("No Native workflow approval presenter is available.");
        };
        let decision = confirm_workflow_tool(
            approvals,
            cancel.unwrap_or(&turn.cancel),
            request_id,
            tool,
            &approval,
            &target.database,
        )
        .await;
        if !decision.is_allowed() {
            return decision;
        }
    }

    let key = authorization_key(tool, arguments);
    let Ok(mut authorized) = turn.workflow_authorizations.lock() else {
        return denied("Workflow authorization state is unavailable.");
    };
    authorized.insert(
        key,
        AuthorizedWorkflowCall {
            workflow,
            variables,
        },
    );
    BridgeToolDecision::Allow
}

pub(super) async fn execute(
    turn: &AgentTurn<'_>,
    context: &datazen::ai::application::tool_loop::AiToolContext,
    call: &ToolCall,
) -> String {
    let Some(target) = turn.target.as_ref() else {
        return "Error: workflow tools require an active query target".into();
    };
    if context.allowed_connection_id.as_deref() != Some(target.database.connection_id.as_str())
        || !turn.host.target_is_attached(target)
    {
        return "Error: the active workflow target is no longer attached".into();
    }
    let key = authorization_key(&call.name, &call.arguments);
    let authorized = turn
        .workflow_authorizations
        .lock()
        .ok()
        .and_then(|mut calls| calls.remove(&key));
    let Some(authorized) = authorized else {
        return "Error: this workflow call was not authorized".into();
    };
    let current = match resolve_enabled_workflow(
        turn.host,
        &authorized.workflow.id,
        &target.database,
    )
    .await
    {
        Ok(workflow) => workflow,
        Err(_) => return "Error: the selected workflow is no longer available".into(),
    };
    if !same_definition(&current, &authorized.workflow) {
        return "Error: the selected workflow changed after authorization".into();
    }
    let variables = match parse_and_validate_arguments(
        &call.arguments,
        &workflow_input_schema(&current.variables),
    ) {
        Ok(variables) if variables == authorized.variables => variables,
        _ => return "Error: workflow inputs changed after authorization".into(),
    };

    let host = NativeWorkflowHost {
        host: turn.host,
        target: target.clone(),
        cancel: turn.cancel.clone(),
    };
    let run = WorkflowExecutor::execute_with_options(
        &current,
        &host,
        Some(&target.database.connection_id),
        &variables,
        WorkflowExecuteOptions {
            permission_mode: None,
            query_row_limit: Some(datazen::workflow::engine::executor::WORKFLOW_QUERY_ROW_LIMIT),
        },
    );
    let result = tokio::select! {
        () = turn.cancel.cancelled() => return "Error: workflow call cancelled".into(),
        result = run => result,
    };
    let result = match result {
        Ok(result) => result,
        Err(_) if turn.cancel.is_cancelled() => {
            return "Error: workflow call cancelled".into();
        }
        Err(_) => return "Error: the selected workflow failed".into(),
    };

    let history_result = to_ui_workflow_result(&result);
    if let Err(error) = turn.host.workflow_history_for_ai_tools().record(
        current.id.clone(),
        current.name.clone(),
        history_result,
    ) {
        tracing::warn!(workflow_id = %current.id, "Could not store Native AI workflow run history: {error}");
    }
    serde_json::to_string(&result)
        .map(|encoded| truncate_bridge_result(&encoded))
        .unwrap_or_else(|_| "Error: workflow result could not be encoded".into())
}

async fn resolve_enabled_workflow(
    host: &ReviewHost,
    id: &str,
    target: &NativeQueryDatabase,
) -> Result<WorkflowDefinition, &'static str> {
    let selected = selected_ids(host).map_err(|_| "AI workflow settings are unavailable.")?;
    if !selected.contains(id) {
        return Err("This workflow is not enabled for AI.");
    }
    let scope = crate::dashboards::host_scope();
    let mut matches = host
        .workflows_for_ai_tools()
        .list_definitions(&scope)
        .await
        .into_iter()
        .filter(|workflow| workflow.id == id);
    let workflow = matches
        .next()
        .ok_or("The selected workflow is no longer visible.")?;
    if matches.next().is_some() {
        return Err("The selected workflow ID is ambiguous.");
    }
    if !workflow_target_matches(&workflow, target) || !workflow_supported(&workflow) {
        return Err("The selected workflow is outside the active query target.");
    }
    Ok(workflow)
}

fn selected_ids(host: &ReviewHost) -> Result<HashSet<String>, String> {
    let document = crate::settings::FileSettingsRepository::open(&crate::settings::settings_path(
        host.data_dir(),
    ))
    .strict_document()
    .map_err(|_| "Could not read AI workflow tool settings.".to_owned())?;
    let Some(object) = document.as_object() else {
        return Err("AI workflow tool settings are malformed.".into());
    };
    let Some(rows) = object.get("aiWorkflowToolIds") else {
        return Ok(HashSet::new());
    };
    let Some(rows) = rows.as_array() else {
        return Err("AI workflow tool settings are malformed.".into());
    };
    Ok(rows
        .iter()
        .filter_map(Value::as_str)
        .filter(|id| !id.is_empty() && id.len() <= 128 && !id.chars().any(char::is_control))
        .map(str::to_owned)
        .collect())
}

fn workflow_target_matches(workflow: &WorkflowDefinition, target: &NativeQueryDatabase) -> bool {
    optional_matches(workflow.connection.as_deref(), &target.connection_id)
        && optional_matches(workflow.database.as_deref(), &target.database)
        && error_target_matches(workflow.error_handling.as_ref(), target)
        && steps_target_match(&workflow.steps, target)
}

fn error_target_matches(error: Option<&ErrorHandlingConfig>, target: &NativeQueryDatabase) -> bool {
    error
        .and_then(|error| error.fallback_steps.as_deref())
        .is_none_or(|steps| steps_target_match(steps, target))
}

fn steps_target_match(steps: &[WorkflowStep], target: &NativeQueryDatabase) -> bool {
    steps.iter().all(|step| match step {
        WorkflowStep::Query {
            connection,
            database,
            on_error,
            ..
        } => {
            optional_matches(connection.as_deref(), &target.connection_id)
                && optional_matches(database.as_deref(), &target.database)
                && error_target_matches(on_error.as_ref(), target)
        }
        WorkflowStep::Command {
            connection,
            input,
            on_error,
            ..
        } => {
            optional_matches(connection.as_deref(), &target.connection_id)
                && input
                    .get("database")
                    .is_none_or(|database| database.as_str() == Some(target.database.as_str()))
                && error_target_matches(on_error.as_ref(), target)
        }
        WorkflowStep::Ai { on_error, .. }
        | WorkflowStep::Merge { on_error, .. }
        | WorkflowStep::Transform { on_error, .. } => {
            error_target_matches(on_error.as_ref(), target)
        }
        WorkflowStep::Condition {
            then_steps,
            else_steps,
            ..
        } => {
            steps_target_match(then_steps, target)
                && else_steps
                    .as_deref()
                    .is_none_or(|steps| steps_target_match(steps, target))
        }
        WorkflowStep::ForEach { steps, .. } => steps_target_match(steps, target),
    })
}

fn optional_matches(configured: Option<&str>, active: &str) -> bool {
    configured.is_none_or(|configured| configured == active)
}

fn workflow_supported(workflow: &WorkflowDefinition) -> bool {
    workflow.blocks.is_empty()
        && variables_supported(&workflow.variables)
        && error_steps_supported(workflow.error_handling.as_ref())
        && workflow.steps.iter().all(step_supported)
}

fn variables_supported(variables: &[datazen::workflow::domain::model::WorkflowVariable]) -> bool {
    let mut names = HashSet::new();
    variables.iter().all(|variable| {
        let kind = variable.var_type.to_ascii_lowercase();
        !variable.name.trim().is_empty()
            && names.insert(variable.name.as_str())
            && matches!(
                kind.as_str(),
                "string"
                    | "text"
                    | "number"
                    | "float"
                    | "double"
                    | "integer"
                    | "int"
                    | "boolean"
                    | "bool"
                    | "array"
                    | "object"
                    | "json"
            )
    })
}

fn error_steps_supported(error: Option<&ErrorHandlingConfig>) -> bool {
    error
        .and_then(|error| error.fallback_steps.as_deref())
        .is_none_or(|steps| steps.iter().all(step_supported))
}

fn step_supported(step: &WorkflowStep) -> bool {
    match step {
        WorkflowStep::Query { on_error, .. } => error_steps_supported(on_error.as_ref()),
        WorkflowStep::Command {
            command, on_error, ..
        } => {
            matches!(
                command.as_str(),
                "query" | "list_tables" | "get_schema" | "describe_table"
            ) && error_steps_supported(on_error.as_ref())
        }
        WorkflowStep::Ai { .. } => false,
        WorkflowStep::Condition {
            then_steps,
            else_steps,
            ..
        } => {
            then_steps.iter().all(step_supported)
                && else_steps
                    .as_deref()
                    .is_none_or(|steps| steps.iter().all(step_supported))
        }
        WorkflowStep::ForEach { steps, .. } => steps.iter().all(step_supported),
        WorkflowStep::Merge { on_error, .. } | WorkflowStep::Transform { on_error, .. } => {
            error_steps_supported(on_error.as_ref())
        }
    }
}

fn workflow_approval_payload(
    workflow: &WorkflowDefinition,
    variables: &Value,
) -> Result<Map<String, Value>, BridgeToolDecision> {
    let payload = json!({
        "workflowId": workflow.id,
        "workflowName": workflow.name,
        "workflow": workflow,
        "variables": variables,
    });
    let size = serde_json::to_vec(&payload)
        .map_err(|_| denied("The workflow plan could not be reviewed."))?
        .len();
    if size > MAX_APPROVAL_PLAN_BYTES {
        return Err(denied("The workflow plan is too large to review safely."));
    }
    payload
        .as_object()
        .cloned()
        .ok_or_else(|| denied("The workflow plan could not be reviewed."))
}

async fn confirm_workflow_tool(
    approvals: &ApprovalBridge,
    cancel: &CancellationToken,
    request_id: &str,
    tool: &str,
    arguments: &Map<String, Value>,
    target: &NativeQueryDatabase,
) -> BridgeToolDecision {
    use datazen::mcp::domain::approval::{approval_preview, McpApprovalPort};
    use datazen::mcp::domain::McpApprovalDecision;

    let now = chrono::Utc::now();
    let expires = now + chrono::Duration::milliseconds(WORKFLOW_APPROVAL_TIMEOUT_MS as i64);
    let request = approval_preview(
        &format!("{request_id}:{}", uuid::Uuid::new_v4()),
        tool,
        Some(&target.connection_id),
        Some(&target.database),
        None,
        None,
        Some(arguments),
        &now.to_rfc3339(),
        &expires.to_rfc3339(),
        WORKFLOW_APPROVAL_TIMEOUT_MS,
    );
    tokio::select! {
        () = cancel.cancelled() => BridgeToolDecision::Cancel,
        decision = approvals.decide(&request) => match decision {
            McpApprovalDecision::AllowOnce => BridgeToolDecision::Allow,
            McpApprovalDecision::Deny => denied("The workflow call was denied."),
            McpApprovalDecision::Timeout => BridgeToolDecision::Timeout,
            McpApprovalDecision::Cancel => BridgeToolDecision::Cancel,
        }
    }
}

fn authorization_key(tool: &str, arguments: &str) -> String {
    format!("{tool}\u{0}{arguments}")
}

fn same_definition(left: &WorkflowDefinition, right: &WorkflowDefinition) -> bool {
    match (serde_json::to_value(left), serde_json::to_value(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

fn to_ui_workflow_result(
    result: &datazen::workflow::domain::model::WorkflowExecutionResult,
) -> UiWorkflowResult {
    UiWorkflowResult {
        success: result.success,
        final_output: result.final_output.clone(),
        total_time_ms: result.total_time_ms,
        error: result.error.clone(),
        steps: result
            .steps
            .iter()
            .map(|step| datazen_ui_api::StepExecutionResult {
                step_id: step.step_id.clone(),
                step_type: step.step_type.clone(),
                status: match step.status {
                    datazen::workflow::domain::model::StepStatus::Success => {
                        datazen_ui_api::StepStatus::Success
                    }
                    datazen::workflow::domain::model::StepStatus::Failed => {
                        datazen_ui_api::StepStatus::Failed
                    }
                    datazen::workflow::domain::model::StepStatus::Skipped => {
                        datazen_ui_api::StepStatus::Skipped
                    }
                    datazen::workflow::domain::model::StepStatus::TimedOut => {
                        datazen_ui_api::StepStatus::TimedOut
                    }
                },
                result: step.result.clone(),
                execution_time_ms: step.execution_time_ms,
                error: step.error.clone(),
                connection_name: step.connection_name.clone(),
                sql_executed: step.sql_executed.clone(),
            })
            .collect(),
    }
}

struct NativeWorkflowHost<'a> {
    host: &'a ReviewHost,
    target: Target,
    cancel: CancellationToken,
}

#[async_trait::async_trait]
impl WorkflowHost for NativeWorkflowHost<'_> {
    async fn connection_name(&self, connection_id: &str) -> Result<String, WorkflowError> {
        if connection_id != self.target.database.connection_id
            || !self.host.target_is_attached(&self.target)
        {
            return Err(WorkflowError::Step(
                "the active query target changed".into(),
            ));
        }
        self.host
            .profile_for_ai_tools(connection_id)
            .await
            .map(|config| config.name)
            .map_err(WorkflowError::Step)
    }

    async fn execute_command(
        &self,
        step: &WorkflowCommandStep,
        workflow_connection: Option<&str>,
        _permission_mode: Option<McpPermissionMode>,
        deadline: Option<tokio::time::Instant>,
    ) -> Result<CommandResult, WorkflowError> {
        if self.cancel.is_cancelled() {
            return Err(WorkflowError::Step(
                "the workflow call was cancelled".into(),
            ));
        }
        if deadline.is_some_and(|deadline| deadline <= tokio::time::Instant::now()) {
            return Err(WorkflowError::Step("the workflow deadline passed".into()));
        }
        let connection_id = step
            .effective_connection(workflow_connection)
            .ok_or_else(|| WorkflowError::Step("the workflow has no connection".into()))?;
        if connection_id != self.target.database.connection_id
            || !self.host.target_is_attached(&self.target)
        {
            return Err(WorkflowError::Step(
                "the workflow is outside the active query target".into(),
            ));
        }
        if step.input.get("database").is_some_and(|database| {
            database.as_str() != Some(self.target.database.database.as_str())
        }) {
            return Err(WorkflowError::Step(
                "the workflow is outside the active query database".into(),
            ));
        }
        let (driver, handle) =
            {
                let session = self.host.session_for_ai_tools().lock().map_err(|_| {
                    WorkflowError::Step("the database session is unavailable".into())
                })?;
                if !session.is_open()
                    || session.connection.as_deref()
                        != Some(self.target.database.connection_id.as_str())
                    || session.database.as_deref() != Some(self.target.database.database.as_str())
                {
                    return Err(WorkflowError::Step(
                        "the active query target changed".into(),
                    ));
                }
                let driver = session.driver.as_ref().cloned().ok_or_else(|| {
                    WorkflowError::Step("the database driver is unavailable".into())
                })?;
                let handle = session.handle.as_ref().cloned().ok_or_else(|| {
                    WorkflowError::Step("the database session is unavailable".into())
                })?;
                (driver, handle)
            };
        match step.command.as_str() {
            "query" => self.query(&driver, &handle, step).await,
            "list_tables" => {
                let tables = tokio::select! {
                    () = self.cancel.cancelled() => return Err(WorkflowError::Step("the workflow call was cancelled".into())),
                    result = driver.get_tables(&handle, &self.target.database.database, None) => result,
                }
                .map_err(|error| WorkflowError::Step(error.to_string()))?;
                Ok(CommandResult::new(json!({
                    "tables": tables.into_iter().map(|table| table.name).collect::<Vec<_>>()
                })))
            }
            "get_schema" | "describe_table" => {
                let table = step
                    .input
                    .get("table")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        WorkflowError::Step("the schema command needs a table".into())
                    })?;
                let schema = tokio::select! {
                    () = self.cancel.cancelled() => return Err(WorkflowError::Step("the workflow call was cancelled".into())),
                    result = driver.get_table_schema(&handle, table, &self.target.database.database, None) => result,
                }
                .map_err(|error| WorkflowError::Step(error.to_string()))?;
                Ok(CommandResult::new(json!({
                    "table": schema.table_name,
                    "columns": schema.columns.into_iter().map(|column| column.name).collect::<Vec<_>>()
                })))
            }
            _ => Err(WorkflowError::CapabilityUnsupported {
                detail: "this command is not available to Native AI workflows".into(),
            }),
        }
    }

    async fn complete_ai(&self, _prompt: String) -> Result<String, WorkflowError> {
        Err(WorkflowError::CapabilityUnsupported {
            detail: "AI steps are not available inside a Native Agent workflow".into(),
        })
    }

    async fn sql_dialect(&self, connection_id: &str) -> datazen::sql_template::SqlTemplateDialect {
        if connection_id != self.target.database.connection_id
            || !self.host.target_is_attached(&self.target)
        {
            return datazen::sql_template::SqlTemplateDialect::Standard;
        }
        self.host
            .session_for_ai_tools()
            .lock()
            .ok()
            .and_then(|session| {
                session
                    .driver
                    .as_ref()
                    .and_then(|driver| driver.sql_literal_dialect())
                    .map(Into::into)
            })
            .unwrap_or_default()
    }
}

impl NativeWorkflowHost<'_> {
    async fn query(
        &self,
        driver: &Arc<dyn datazen_driver_api::DatabaseDriver>,
        handle: &datazen_driver_api::ConnectionHandle,
        step: &WorkflowCommandStep,
    ) -> Result<CommandResult, WorkflowError> {
        let sql = step
            .input
            .get("sql")
            .and_then(Value::as_str)
            .ok_or_else(|| WorkflowError::Step("the query command needs SQL".into()))?;
        let limit = step
            .input
            .get("limit")
            .and_then(Value::as_u64)
            .map(|limit| limit.min(1000) as usize)
            .unwrap_or(1000);
        let result = tokio::select! {
            () = self.cancel.cancelled() => return Err(WorkflowError::Step("the workflow call was cancelled".into())),
            result = driver.query(handle, sql) => result,
        }
        .map_err(|error| WorkflowError::Step(error.to_string()))?;
        let truncated = result.rows.len() > limit;
        let statement = StatementResult {
            sql: sql.to_owned(),
            columns: result.columns,
            rows: result.rows.into_iter().take(limit).collect(),
            rows_affected: result.rows_affected,
            execution_time_ms: result.execution_time_ms,
            truncated,
        };
        let report = MultiQueryResult {
            results: vec![statement],
            total_time_ms: 0,
        };
        serde_json::to_value(report)
            .map(CommandResult::new)
            .map_err(|_| WorkflowError::Step("the query result could not be encoded".into()))
    }
}

fn workflow_id(tool: &str) -> Option<&str> {
    if !matches!(
        parse_bridge_tool(tool),
        Some(datazen::ai::application::tool_bridge::BridgeToolKind::Workflow { .. })
    ) {
        return None;
    }
    let id = tool.strip_prefix(WORKFLOW_TOOL_PREFIX)?;
    (!id.is_empty()).then_some(id)
}

fn denied(reason: &str) -> BridgeToolDecision {
    BridgeToolDecision::Deny {
        reason: reason.to_owned(),
    }
}

#[cfg(test)]
#[path = "native_ai_workflow_tools_tests.rs"]
mod tests;
