//! Native adapters for the shared Agent database-tool surface.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{atomic::AtomicBool, Arc, Mutex},
};

use datazen::ai::{
    application::{
        db_tools, mcp_tools,
        ports::{DatabaseToolHost, McpToolBroker},
        tool_bridge::{parse_bridge_tool, BridgeToolDecision, BridgeToolKind},
        tool_loop::{AiToolContext, AiToolLoopHost},
        tools::{agent_db_tool_definitions, filter_db_tool_definitions},
    },
    AiModelProfile, AiSafetyGateConfig, AiToolPermissionPolicy, ToolCall, ToolDefinition,
};
use datazen::execution::application::ConnectionUseCases as _;
use datazen_driver_api::CommandResult;
use datazen_ui_api::NativeQueryDatabase;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::native_ai_write::{ReviewHost, Target};
use crate::native_approval_bridge::ApprovalBridge;

pub(super) fn permits_review(model: &AiModelProfile) -> bool {
    matches!(
        model.safety_gate.db_tool_policy,
        AiToolPermissionPolicy::RequireConfirm | AiToolPermissionPolicy::Unrestricted
    )
}

pub(super) struct AgentTurn<'a> {
    pub(super) host: &'a ReviewHost,
    pub(super) id: &'a str,
    pub(super) target: Option<Target>,
    pub(super) model_id: &'a str,
    pub(super) cancel: CancellationToken,
    pub(super) max_result_bytes: usize,
    pub(super) mcp_broker: Option<Arc<dyn McpToolBroker>>,
    pub(super) approvals: Option<ApprovalBridge>,
    pub(super) skill_catalog: Option<Arc<datazen::ai::skills::SkillCatalog>>,
    pub(super) plugin_authorizations: Mutex<HashMap<String, AuthorizedPluginCall>>,
    pub(super) workflow_authorizations: Mutex<HashMap<String, AuthorizedWorkflowCall>>,
}

pub(super) struct AuthorizedPluginCall {
    pub(super) plugin_id: String,
    pub(super) tool: datazen::workspace_apps::WappAiTool,
    pub(super) arguments: Value,
}

pub(super) struct AuthorizedWorkflowCall {
    pub(super) workflow: datazen::workflow::domain::model::WorkflowDefinition,
    pub(super) variables: Value,
}

pub(super) fn native_agent_tool_definitions(
    gate: &AiSafetyGateConfig,
    has_target: bool,
    mcp_tools: Vec<ToolDefinition>,
    include_skill_tools: bool,
    plugin_tools: Vec<ToolDefinition>,
    workflow_tools: Vec<ToolDefinition>,
) -> Vec<ToolDefinition> {
    let mut tools =
        filter_db_tool_definitions(agent_db_tool_definitions(true), gate.db_tool_policy);
    if !has_target {
        tools.retain(|tool| tool.name == "list_connections");
    }
    if gate.db_tool_policy == AiToolPermissionPolicy::RequireConfirm {
        // Native's DB write route is a proposal, not a direct execution. Keep
        // only that route until query_readonly has an exact-call review flow.
        tools.retain(|tool| has_target && tool.name == "propose_write");
    }
    if gate.require_sql_confirm {
        // A model-supplied SQL call requires an explicit decision before the
        // command can reach the runtime. Keep it out until Native can render it.
        tools.retain(|tool| tool.name != "query_readonly");
    }
    tools.extend(mcp_tools::filter_mcp_tool_definitions(
        mcp_tools,
        gate.mcp_tool_policy,
    ));
    if include_skill_tools {
        tools.extend(datazen::ai::skills::tools::skill_tool_definitions());
    }
    tools.extend(plugin_tools);
    tools.extend(workflow_tools);
    tools
}

fn execute_native_skill_tool(
    catalog: Option<&datazen::ai::skills::SkillCatalog>,
    call: &ToolCall,
) -> String {
    let Some(catalog) = catalog else {
        return "Error: skills are disabled or unavailable".into();
    };
    if !datazen::ai::skills::tools::is_skill_tool(&call.name) {
        return "Error: this is not a Skills tool".into();
    }
    datazen::ai::skills::tools::execute_skill_tool(catalog, call)
}

#[async_trait::async_trait]
impl AiToolLoopHost for AgentTurn<'_> {
    async fn egress_summary(&self) -> String {
        "The conversation, selected database context, requested tool results, and any skill content explicitly requested by the Agent are sent.".into()
    }

    async fn execute_skill_tool(&self, call: &ToolCall) -> String {
        if self.cancel.is_cancelled() {
            return "Error: skill call cancelled".into();
        }
        let Some(catalog) = self.skill_catalog.as_ref().map(Arc::clone) else {
            return execute_native_skill_tool(None, call);
        };
        let call = call.clone();
        let work =
            tokio::task::spawn_blocking(move || execute_native_skill_tool(Some(&catalog), &call));
        tokio::select! {
            () = self.cancel.cancelled() => "Error: skill call cancelled".into(),
            result = work => result.unwrap_or_else(|_| "Error: skill lookup failed".into()),
        }
    }

    async fn execute_db_tool(&self, context: &AiToolContext, call: &ToolCall) -> String {
        if self.cancel.is_cancelled() {
            return "This tool call was cancelled.".into();
        }
        let args = match serde_json::from_str::<Value>(&call.arguments) {
            Ok(Value::Object(args)) => Value::Object(args),
            _ => return "The tool arguments are invalid.".into(),
        };
        let connection_id = args["connection_id"].as_str().unwrap_or("").trim();

        if call.name == "list_connections" {
            return self.list_connections().await;
        }
        if call.name == "propose_write" {
            return self.propose_write(context, &args).await;
        }
        let Some(target) = self.target.as_ref() else {
            return "Database inspection requires a connection-bound query context.".into();
        };
        if let Err(error) = allowed_connection_id(context, connection_id) {
            return error;
        }
        let requested_database = args["database"]
            .as_str()
            .map(str::trim)
            .filter(|database| !database.is_empty());
        if requested_database.is_some_and(|database| database != target.database.database.as_str())
        {
            return "This tool is restricted to the active query database.".into();
        }

        let result = match call.name.as_str() {
            "list_databases" => db_tools::list_databases(self, connection_id).await,
            "list_tables" => {
                db_tools::list_tables(
                    self,
                    connection_id,
                    args["database"].as_str(),
                    args["schema"].as_str(),
                )
                .await
            }
            "search_tables" => {
                let limit = bounded_limit(args["limit"].as_u64(), 20, 1000);
                db_tools::search_tables(
                    self,
                    connection_id,
                    args["database"].as_str(),
                    args["schema"].as_str(),
                    args["pattern"].as_str().unwrap_or(""),
                    limit as usize,
                )
                .await
            }
            "get_table_schema" => {
                let tables: Vec<String> = args["tables"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .take(128)
                    .collect();
                db_tools::get_table_schema(
                    self,
                    connection_id,
                    &tables,
                    args["database"].as_str(),
                    args["schema"].as_str(),
                )
                .await
            }
            "query_readonly" => match allowed_connection_id(context, connection_id) {
                Ok(connection_id) => {
                    let sql = args["sql"].as_str().unwrap_or("").trim();
                    if sql.is_empty() {
                        Err("sql is required".into())
                    } else {
                        db_tools::query_readonly(
                            self,
                            connection_id,
                            sql,
                            Some(bounded_limit(args["limit"].as_u64(), 100, 1000)),
                        )
                        .await
                    }
                }
                Err(error) => Err(error),
            },
            "sample_rows" => match allowed_connection_id(context, connection_id) {
                Ok(connection_id) => {
                    let table = args["table"].as_str().unwrap_or("").trim();
                    if table.is_empty() {
                        Err("table is required".into())
                    } else {
                        db_tools::sample_rows(
                            self,
                            connection_id,
                            args["database"].as_str(),
                            args["schema"].as_str(),
                            table,
                            bounded_limit(
                                args["limit"].as_u64(),
                                context.max_sample_rows.max(1),
                                100,
                            ),
                        )
                        .await
                    }
                }
                Err(error) => Err(error),
            },
            _ => Err("This database tool is unavailable in the Native host.".into()),
        };
        result.unwrap_or_else(|error| format!("The database tool failed: {error}"))
    }

    async fn execute_mcp_tool(&self, server: &str, tool: &str, arguments: &str) -> String {
        if self.cancel.is_cancelled() {
            return "This tool call was cancelled.".into();
        }
        let Some(broker) = self.mcp_broker.as_ref() else {
            return "This assistant turn has no external tool permissions.".into();
        };
        mcp_tools::execute_mcp_tool(broker.as_ref(), server, tool, arguments).await
    }

    async fn authorize_bridge_tool(
        &self,
        request_id: &str,
        tool: &str,
        arguments: &str,
        cancel_token: Option<&CancellationToken>,
    ) -> BridgeToolDecision {
        match parse_bridge_tool(tool) {
            Some(BridgeToolKind::Plugin { .. }) => {
                super::native_ai_plugin_tools::authorize(
                    self,
                    request_id,
                    tool,
                    arguments,
                    cancel_token,
                )
                .await
            }
            Some(BridgeToolKind::Workflow { .. }) => {
                super::native_ai_workflow_tools::authorize(
                    self,
                    request_id,
                    tool,
                    arguments,
                    cancel_token,
                )
                .await
            }
            None => BridgeToolDecision::Deny {
                reason: "unknown bridge tool".into(),
            },
        }
    }

    async fn execute_plugin_tool(
        &self,
        request_id: &str,
        context: &AiToolContext,
        call: &ToolCall,
    ) -> String {
        super::native_ai_plugin_tools::execute(self, request_id, context, call).await
    }

    async fn execute_workflow_tool(
        &self,
        _request_id: &str,
        context: &AiToolContext,
        call: &ToolCall,
    ) -> String {
        super::native_ai_workflow_tools::execute(self, context, call).await
    }

    async fn confirm_tool_call(&self, tool: &str, arguments: &str) -> bool {
        // Creating a review cannot execute SQL. Applying it still requires the
        // separate window-owned confirmation with the exact SQL and target.
        if tool == "propose_write" {
            return self.target.is_some() && !self.cancel.is_cancelled();
        }
        if !tool.starts_with("mcp/") || self.cancel.is_cancelled() {
            return false;
        }
        let Some(approvals) = self.approvals.as_ref() else {
            return false;
        };
        confirm_native_mcp_tool(approvals, &self.cancel, tool, arguments).await
    }
}

async fn confirm_native_mcp_tool(
    approvals: &ApprovalBridge,
    cancel: &CancellationToken,
    tool: &str,
    arguments: &str,
) -> bool {
    use datazen::mcp::domain::approval::{approval_preview, McpApprovalPort};
    use datazen::mcp::domain::McpApprovalDecision;

    let Ok(Value::Object(arguments)) = serde_json::from_str(arguments) else {
        return false;
    };
    let now = chrono::Utc::now();
    let expires = now + chrono::Duration::seconds(60);
    let request = approval_preview(
        &uuid::Uuid::new_v4().to_string(),
        tool,
        None,
        None,
        None,
        None,
        Some(&arguments),
        &now.to_rfc3339(),
        &expires.to_rfc3339(),
        60_000,
    );
    tokio::select! {
        () = cancel.cancelled() => false,
        decision = approvals.decide(&request) => decision == McpApprovalDecision::AllowOnce,
    }
}

impl AgentTurn<'_> {
    async fn list_connections(&self) -> String {
        let result = async {
            let connections = self.host.connections_for_ai_tools().await?;
            let rows = connections
                .into_iter()
                .map(|connection| {
                    json!({
                        "id": connection.id,
                        "name": connection.name,
                        "databaseType": connection.database_type,
                        "host": connection.host,
                        "database": connection.database,
                    })
                })
                .collect::<Vec<_>>();
            serde_json::to_string_pretty(&rows).map_err(|error| error.to_string())
        }
        .await;
        result
            .unwrap_or_else(|error: String| format!("The connection list is unavailable: {error}"))
    }

    async fn propose_write(&self, context: &AiToolContext, args: &Value) -> String {
        let unavailable = "No write was made. A review requires the active database target.";
        let Some(target) = self.target.as_ref().filter(|target| {
            !self.cancel.is_cancelled()
                && context.allowed_connection_id.as_deref()
                    == Some(target.database.connection_id.as_str())
        }) else {
            return unavailable.into();
        };
        let Ok(arguments) = serde_json::from_value::<ProposalArguments>(args.clone()) else {
            return "The write proposal arguments are invalid. No write was made.".into();
        };
        if !matches_target(&target.database, &arguments) {
            return unavailable.into();
        }
        match self
            .host
            .propose(
                self.id,
                self.model_id,
                target,
                arguments.sql,
                arguments.previous_sql,
                &self.cancel,
            )
            .await
        {
            Ok(()) => "A local review is available. The statement has not executed.".into(),
            Err(_) => "The write proposal could not be opened. No write was made.".into(),
        }
    }
}

#[async_trait::async_trait]
impl DatabaseToolHost for AgentTurn<'_> {
    async fn get_session_config(
        &self,
        connection_id: &str,
    ) -> Result<datazen_driver_api::ConnectionConfig, String> {
        if self.cancel.is_cancelled() {
            return Err("This tool call was cancelled.".into());
        }
        self.host.profile_for_ai_tools(connection_id).await
    }

    async fn driver_for_connection(
        &self,
        connection_id: &str,
    ) -> Result<Arc<dyn datazen_driver_api::DatabaseDriver>, String> {
        if self.cancel.is_cancelled() {
            return Err("This tool call was cancelled.".into());
        }
        self.host
            .execution_backend_for_ai_tools()
            .driver_for_connection(connection_id)
            .await
    }

    async fn execute_target(
        &self,
        connection_id: &str,
        command: &str,
        input: Value,
    ) -> Result<CommandResult, String> {
        if !matches!(
            command,
            "list_databases" | "list_tables" | "get_table_schema" | "query" | "execute"
        ) {
            return Err("This database command is unavailable to AI tools.".into());
        }
        if input.as_object().is_none() || input.to_string().len() > 16_384 {
            return Err("The database tool arguments are invalid or too large.".into());
        }
        let config = self.host.profile_for_ai_tools(connection_id).await?;
        execute_runtime_command(
            self.host,
            connection_id,
            config,
            command,
            input,
            self.cancel.clone(),
            self.max_result_bytes,
        )
        .await
    }

    async fn execution_settings(&self) -> datazen::settings::ExecutionSettings {
        native_execution_settings(self.host.data_dir())
    }
}

fn allowed_connection_id<'a>(
    context: &AiToolContext,
    requested: &'a str,
) -> Result<&'a str, String> {
    let Some(allowed) = context.allowed_connection_id.as_deref() else {
        return Err("A connection-bound query context is required for this tool.".into());
    };
    if requested.is_empty() || requested != allowed {
        return Err("This tool is restricted to the active query connection.".into());
    }
    Ok(requested)
}

fn bounded_limit(raw: Option<u64>, default: u32, max: u32) -> u32 {
    raw.and_then(|value| u32::try_from(value).ok())
        .unwrap_or(default)
        .clamp(1, max)
}

async fn execute_runtime_command(
    host: &ReviewHost,
    connection_id: &str,
    config: datazen_driver_api::ConnectionConfig,
    command: &str,
    input: Value,
    cancel: CancellationToken,
    max_result_bytes: usize,
) -> Result<CommandResult, String> {
    let runtime = Arc::clone(host.runtime_for_ai_tools());
    let profiles = Arc::clone(host.profiles_for_ai_tools());
    let connection_id = connection_id.to_owned();
    let command = command.to_owned();
    let max_result_bytes = max_result_bytes.max(1);
    let task = tokio::spawn(async move {
        let database = if command == "list_databases" {
            None
        } else {
            input["database"]
                .as_str()
                .map(str::to_owned)
                .or(config.database.clone())
        };
        let schema = input["schema"]
            .as_str()
            .map(str::to_owned)
            .or(config.schema.clone());
        let target = datazen::execution::target::ExecutionTarget::new(
            datazen::shared::id::ConnectionId::new(connection_id.clone()),
            datazen::connection::domain::NamespaceTarget::new(database, None, schema, Vec::new()),
        );
        let context = crate::host_request_context().clone();
        let token = runtime
            .issue_submission_token(
                &context,
                datazen::execution::IdempotentOperation::ExecuteAtTarget,
                None,
            )
            .await
            .map_err(|error| error.to_string())?;
        let receipt = runtime
            .execute_at_target(
                &context,
                datazen::execution::application::requests::ExecuteAtTargetRequest {
                    target,
                    expected_config_revision: datazen::shared::id::Counter::new(
                        profiles.revision_of(&connection_id),
                    ),
                    call: datazen::execution::application::requests::CommandCall {
                        command: command.clone(),
                        input,
                    },
                    idempotency_key: token.idempotency_key,
                },
            )
            .await
            .map_err(|error| error.to_string())?;

        let stop = Arc::new(AtomicBool::new(cancel.is_cancelled()));
        let mut outputs = Vec::new();
        let mut output_bytes = 0usize;
        let mut too_large = false;
        let captured = {
            let capture = super::super::live_query_command::capture(
                runtime.as_ref(),
                &receipt.execution_id,
                stop.as_ref(),
                |_| {},
                |output| {
                    let size = serde_json::to_vec(&output)
                        .map_err(|error| format!("Could not read database tool output: {error}"))?
                        .len();
                    output_bytes = output_bytes.saturating_add(size);
                    if output_bytes > max_result_bytes {
                        too_large = true;
                    } else {
                        outputs.push(output);
                    }
                    Ok(())
                },
            );
            tokio::pin!(capture);
            tokio::select! {
                result = &mut capture => result,
                () = cancel.cancelled() => {
                    stop.store(true, std::sync::atomic::Ordering::Release);
                    capture.await
                }
            }
        };
        captured?;
        if cancel.is_cancelled() {
            return Err("The database tool call was cancelled.".into());
        }
        if too_large {
            return Err("The database tool result exceeded the configured size limit.".into());
        }
        command_result(&command, outputs, max_result_bytes)
    });
    task.await
        .map_err(|_| "The database tool worker stopped unexpectedly.".to_owned())?
}

fn command_result(
    command: &str,
    outputs: Vec<Value>,
    max_result_bytes: usize,
) -> Result<CommandResult, String> {
    if command != "query" {
        if let Some(data) = outputs
            .iter()
            .find(|output| output["kind"] == "commandResult")
            .and_then(|output| output.get("data"))
        {
            return Ok(CommandResult::new(data.clone()));
        }
        return Err("The database command returned no typed result.".into());
    }

    let mut statements = BTreeMap::<u64, Value>::new();
    for output in outputs {
        let index = output["statementIndex"].as_u64().unwrap_or(0);
        let statement = statements
            .entry(index)
            .or_insert_with(|| json!({"sql":"", "columns":[], "rows":[], "truncated":false}));
        if let Some(sql) = output["sql"].as_str() {
            statement["sql"] = json!(sql);
        }
        match output["kind"].as_str() {
            Some("rows") | None if output["rows"].is_array() => {
                if let (Some(rows), Some(incoming)) =
                    (statement["rows"].as_array_mut(), output["rows"].as_array())
                {
                    rows.extend(incoming.iter().cloned());
                }
            }
            Some("statementSummary") => {
                if let Some(rows_affected) = output.get("rowsAffected") {
                    statement["rowsAffected"] = rows_affected.clone();
                }
            }
            Some("statementMetadata") => {
                if let Some(columns) = output.get("columns") {
                    statement["columns"] = columns.clone();
                }
                if let Some(truncated) = output.get("truncated") {
                    statement["truncated"] = truncated.clone();
                }
            }
            _ => {}
        }
    }
    let data = json!({"results": statements.into_values().collect::<Vec<_>>()});
    let size = serde_json::to_vec(&data)
        .map_err(|error| format!("Could not encode database results: {error}"))?
        .len();
    if size > max_result_bytes {
        return Err("The database tool result exceeded the configured size limit.".into());
    }
    Ok(CommandResult::new(data))
}

pub(super) fn native_execution_settings(
    data_dir: &std::path::Path,
) -> datazen::settings::ExecutionSettings {
    let settings =
        crate::settings::FileSettingsRepository::open(&crate::settings::settings_path(data_dir))
            .strict_document()
            .ok()
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({}));
    let list = |key: &str| {
        settings[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()
    };
    datazen::settings::ExecutionSettings {
        limit_select_results: settings["limitSelectResults"].as_bool().unwrap_or(false),
        query_result_limit: settings["queryResultLimit"]
            .as_u64()
            .and_then(|value| u32::try_from(value).ok())
            .unwrap_or(datazen_ui_api::DEFAULT_QUERY_RESULT_LIMIT as u32),
        safe_mode: settings["safeMode"].as_bool().unwrap_or(true),
        connection_pool_size: settings["connectionPoolSize"]
            .as_u64()
            .and_then(|value| u32::try_from(value).ok())
            .unwrap_or(10),
        mcp_disabled_tools: list("mcpDisabledTools"),
        mcp_permission_mode: settings["mcpPermissionMode"]
            .as_str()
            .unwrap_or("safe_write")
            .to_owned(),
        mcp_allowed_connection_ids: list("mcpAllowedConnectionIds"),
        mcp_allowed_databases: list("mcpAllowedDatabases"),
        mcp_allowed_namespaces: list("mcpAllowedNamespaces"),
        driver_settings: settings["driverSettings"]
            .as_object()
            .cloned()
            .unwrap_or_default(),
        ai_strict_egress: settings["aiStrictEgress"].as_bool().unwrap_or(true),
    }
}

#[derive(serde::Deserialize)]
struct ProposalArguments {
    connection_id: String,
    database: Option<String>,
    sql: String,
    previous_sql: Option<String>,
}

fn matches_target(target: &NativeQueryDatabase, input: &ProposalArguments) -> bool {
    input.connection_id == target.connection_id
        && input
            .database
            .as_ref()
            .is_none_or(|database| database == &target.database)
}

#[cfg(test)]
#[path = "native_ai_chat_tools_tests.rs"]
mod tests;
