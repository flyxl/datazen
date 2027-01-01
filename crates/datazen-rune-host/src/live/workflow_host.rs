//! Workflow execution against the live session. The ordinary and AI callers
//! keep their own admission checks, cancellation and row limits.
use super::{local_db, LiveSession, QueuedSqlAdmission};
use datazen::{
    connection::{application::ConnectionService, domain::ConnectionRepository},
    sql_template::SqlTemplateDialect,
    workflow::{
        application::host::WorkflowHost,
        domain::{command::WorkflowCommandStep, error::WorkflowError},
    },
};
use datazen_driver_api::{CommandResult, MultiQueryResult, QueryResult};
use datazen_ui_api::NativeWorkflowRunScope;
use std::sync::{Arc, Mutex};

pub(super) fn template_dialect(
    live: &Mutex<LiveSession>,
    connection_id: &str,
) -> SqlTemplateDialect {
    live.lock()
        .ok()
        .filter(|session| session.is_open() && session.connection.as_deref() == Some(connection_id))
        .and_then(|session| session.driver.as_ref()?.sql_literal_dialect())
        .map(Into::into)
        .unwrap_or_default()
}

pub(super) fn query_result(
    sql: &str,
    mut result: QueryResult,
    limit: usize,
) -> serde_json::Result<CommandResult> {
    let truncated = result.rows.len() > limit;
    result.rows.truncate(limit);
    let mut report = MultiQueryResult::single_statement_with_truncation(sql, result, truncated);
    // Workflow reports track driver time per step. There is no separate wall clock.
    report.total_time_ms = 0;
    serde_json::to_value(report).map(CommandResult::new)
}

fn step_error(error: impl std::fmt::Display) -> WorkflowError {
    WorkflowError::Step(error.to_string())
}

pub(super) fn owns_compact_workflow(session: &LiveSession, scope: &NativeWorkflowRunScope) -> bool {
    session.generation == scope.session_generation
        && session.connection.as_deref() == Some(scope.target.connection_id.as_str())
        && session.catalog_database() == Some(scope.target.database.as_str())
}

#[derive(Clone, Copy)]
pub(super) struct WorkflowAttachment<'a> {
    pub(super) admission: &'a QueuedSqlAdmission,
    pub(super) scope: Option<&'a NativeWorkflowRunScope>,
}

impl WorkflowAttachment<'_> {
    pub(super) fn owns(self, session: &LiveSession) -> bool {
        self.admission.matches_session(session)
            && self.scope.is_none_or(|scope| owns_compact_workflow(session, scope))
    }
}

pub(super) struct LiveWorkflowHost<'a> {
    pub(super) session: Arc<Mutex<LiveSession>>,
    pub(super) attachment: WorkflowAttachment<'a>,
    /// The connection store, for the connection names the report carries:
    /// the host builds its own use case over the shared repository.
    pub(super) repository: Arc<dyn ConnectionRepository>,
}

#[async_trait::async_trait]
impl WorkflowHost for LiveWorkflowHost<'_> {
    async fn connection_name(&self, id: &str) -> Result<String, WorkflowError> {
        let scope = crate::host_connection_scope();
        let service = ConnectionService::new(Arc::clone(&self.repository));
        let config = service
            .get(&scope, id)
            .await
            .map_err(step_error)?
            .ok_or_else(|| WorkflowError::Step(format!("no connection '{id}' in the store")))?;
        Ok(config.name)
    }

    async fn execute_command(
        &self,
        step: &WorkflowCommandStep,
        workflow_connection: Option<&str>,
        _permission_mode: Option<datazen::execution::domain::permission::McpPermissionMode>,
        deadline: Option<tokio::time::Instant>,
    ) -> Result<CommandResult, WorkflowError> {
        // The deadline is the engine's contract: a command that cannot start
        // before it passes is refused here, not run past it.
        if deadline.is_some_and(|deadline| deadline <= tokio::time::Instant::now()) {
            return Err(WorkflowError::Step(
                "the workflow deadline passed before the command ran".into(),
            ));
        }
        let (driver, handle, database, connection) = {
            let unavailable = || WorkflowError::Step("the live session is not open".into());
            let session = self.session.lock().map_err(|_| unavailable())?;
            if !self.attachment.owns(&session) {
                return Err(WorkflowError::Step("The workflow's live attachment changed.".into()));
            }
            (
                session.driver.clone().ok_or_else(unavailable)?,
                session.handle.clone().ok_or_else(unavailable)?,
                session
                    .database
                    .clone()
                    .unwrap_or_else(|| local_db::CATALOG.into()),
                session.connection.clone().unwrap_or_default(),
            )
        };
        // The step's connection — or the workflow's — must be the live one;
        // the engine's report names connections, the host runs one.
        let resolved = datazen::workflow::application::command_runtime::resolve_connection_id(
            step,
            workflow_connection,
        )?;
        if resolved != connection {
            return Err(WorkflowError::Step(format!(
                "the workflow's connection '{resolved}' is not the live session"
            )));
        }
        let not_wired = |command: &str| {
            WorkflowError::Step(format!(
                "the native host runs query and catalog read commands; '{command}' is not wired"
            ))
        };
        match step.command.as_str() {
            "query" => {
                let sql = step
                    .input
                    .get("sql")
                    .and_then(|value| value.as_str())
                    .ok_or_else(|| WorkflowError::Step("a query command needs sql".into()))?;
                let limit = step
                    .input
                    .get("limit")
                    .and_then(|value| value.as_u64())
                    .unwrap_or(datazen::workflow::engine::executor::WORKFLOW_QUERY_ROW_LIMIT as u64)
                    as usize;
                let result = driver.query(&handle, sql).await.map_err(step_error)?;
                query_result(sql, result, limit).map_err(step_error)
            }
            "list_tables" => {
                let tables = driver
                    .get_tables(&handle, &database, None)
                    .await
                    .map_err(step_error)?;
                let names: Vec<&str> = tables.iter().map(|table| table.name.as_str()).collect();
                Ok(CommandResult::new(serde_json::json!({ "tables": names })))
            }
            "get_schema" | "describe_table" => {
                let table = step
                    .input
                    .get("table")
                    .and_then(|value| value.as_str())
                    .ok_or_else(|| not_wired(&step.command))?;
                let schema = driver
                    .get_table_schema(&handle, table, &database, None)
                    .await
                    .map_err(step_error)?;
                Ok(CommandResult::new(serde_json::json!({
                    "table": schema.table_name,
                    "columns": schema.columns.iter().map(|column| column.name.clone()).collect::<Vec<_>>(),
                })))
            }
            other => Err(not_wired(other)),
        }
    }

    async fn complete_ai(&self, _prompt: String) -> Result<String, WorkflowError> {
        // The honest answer: the native host has no AI backend configured.
        Err(WorkflowError::Step(
            "AI is not configured in the native host".into(),
        ))
    }

    async fn sql_dialect(&self, connection_id: &str) -> SqlTemplateDialect {
        template_dialect(&self.session, connection_id)
    }
}

#[cfg(test)]
mod tests;
