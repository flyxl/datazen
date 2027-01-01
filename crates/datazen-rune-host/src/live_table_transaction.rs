//! Runtime-backed session for the Native table-data transaction toolbar.

use super::{LiveSession, QueuedSqlAdmission, RuntimeConnectionUseCases};
use datazen::connection::domain::NamespaceTarget;
use datazen::execution::application::requests::{
    CloseMode, CloseSessionRequest, CommandCall, ExecuteInSessionRequest, OpenSessionRequest,
};
use datazen::execution::application::ConnectionUseCases as _;
use datazen::execution::target::ExecutionTarget;
use datazen::execution::{ExecutionState, IdempotentOperation, SessionHandle, SessionState};
use datazen::shared::context::OwnerRef;
use datazen::shared::error::{ApiError, ApiErrorCode};
use datazen::shared::id::ConnectionId;
use datazen::table_browsing::api::{TargetBinding, TargetCommandRunner};
use datazen_ui_api::native_table_transaction::{Operation, Snapshot, State};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub(super) struct ManualSession {
    pub handle: SessionHandle,
    pub live_generation: u32,
    pub connection: String,
    pub database: String,
    pub schema: Option<String>,
    pub table: String,
}

impl ManualSession {
    fn matches(
        &self,
        generation: u32,
        connection: &str,
        database: &str,
        schema: Option<&str>,
        table: &str,
    ) -> bool {
        self.live_generation == generation
            && self.connection == connection
            && self.database == database
            && self.schema.as_deref() == schema
            && self.table == table
    }
}

pub(super) struct RuntimeRunner {
    runtime: Arc<RuntimeConnectionUseCases>,
    manual: ManualSession,
}

impl RuntimeRunner {
    pub fn new(runtime: Arc<RuntimeConnectionUseCases>, manual: ManualSession) -> Self {
        Self { runtime, manual }
    }
}

#[async_trait::async_trait]
impl TargetCommandRunner for RuntimeRunner {
    async fn run(
        &self,
        _context: &datazen::shared::context::RequestContext,
        binding: &TargetBinding,
        command: &str,
        input: serde_json::Value,
    ) -> Result<Vec<serde_json::Value>, ApiError> {
        let database = binding.target.namespace.database.as_deref();
        if binding.target.connection_id.as_str() != self.manual.connection
            || database != Some(self.manual.database.as_str())
            || binding.target.namespace.schema.as_deref() != self.manual.schema.as_deref()
            || binding.manual_handle.as_ref() != Some(&self.manual.handle)
        {
            return Err(ApiError::new(
                ApiErrorCode::ContextConflict,
                "The table transaction target changed. Reopen the table and try again.",
            ));
        }
        execute_in_session(&self.runtime, &self.manual.handle, command, input).await
    }
}

pub(super) async fn run(
    runtime: &Arc<RuntimeConnectionUseCases>,
    live: &Arc<Mutex<LiveSession>>,
    owner: &QueuedSqlAdmission,
    table: &str,
    operation: Operation,
) -> Snapshot {
    if !owner.allows(live) {
        return failed(
            "The SQL connection changed before the table transaction ran.",
            true,
        );
    }
    let target = match current_target(live, table) {
        Ok(target) => target,
        Err(error) => return failed(&error, false),
    };
    let existing = live
        .lock()
        .ok()
        .and_then(|session| session.table_transaction_session.clone());

    if operation == Operation::Refresh {
        let Some(existing) = existing else {
            return Snapshot {
                state: State::None,
                lost: false,
                error: None,
            };
        };
        if !existing.matches(
            target.0,
            &target.1,
            &target.2,
            target.3.as_deref(),
            &target.4,
        ) {
            return snapshot_for(runtime, &existing.handle)
                .await
                .map(|mut state| {
                    state.state = State::None;
                    state.error =
                        Some("A manual transaction belongs to another table target.".into());
                    state
                })
                .unwrap_or_else(|error| failed(&error, true));
        }
        return snapshot_for(runtime, &existing.handle)
            .await
            .unwrap_or_else(|error| failed(&error, is_session_lost(&error)));
    }

    if operation == Operation::OpenNewSession {
        if let Some(existing) = existing {
            close_handle(runtime, existing.handle).await;
            if let Ok(mut session) = live.lock() {
                session.table_transaction_session = None;
            }
        }
        return match open_table_session(runtime, live, &target).await {
            Ok(manual) => {
                if let Ok(mut session) = live.lock() {
                    session.table_transaction_session = Some(manual.clone());
                }
                snapshot_for(runtime, &manual.handle)
                    .await
                    .unwrap_or_else(|error| failed(&error, is_session_lost(&error)))
            }
            Err(error) => failed(&error.to_string(), is_session_lost(&error.to_string())),
        };
    }

    let manual = match existing {
        Some(existing)
            if existing.matches(
                target.0,
                &target.1,
                &target.2,
                target.3.as_deref(),
                &target.4,
            ) =>
        {
            existing
        }
        Some(existing) => {
            match snapshot_for(runtime, &existing.handle).await {
                Ok(snapshot)
                    if matches!(
                        snapshot.state,
                        State::Active | State::Aborted | State::Unknown
                    ) =>
                {
                    return failed(
                        "A manual transaction is still open on another table target. Commit or roll it back first.",
                        false,
                    );
                }
                Ok(_) => {}
                Err(error) if is_session_lost(&error) => {}
                Err(error) => return failed(&error, false),
            }
            close_handle(runtime, existing.handle.clone()).await;
            if let Ok(mut session) = live.lock() {
                session.table_transaction_session = None;
            }
            match open_table_session(runtime, live, &target).await {
                Ok(manual) => manual,
                Err(error) => {
                    return failed(&error.to_string(), is_session_lost(&error.to_string()));
                }
            }
        }
        None => match open_table_session(runtime, live, &target).await {
            Ok(manual) => manual,
            Err(error) => return failed(&error.to_string(), is_session_lost(&error.to_string())),
        },
    };
    if let Ok(mut session) = live.lock() {
        session.table_transaction_session = Some(manual.clone());
    }

    let command = match operation {
        Operation::Begin => "platform.beginTransaction",
        Operation::Commit => "platform.commitTransaction",
        Operation::Rollback => "platform.rollbackTransaction",
        Operation::Refresh | Operation::OpenNewSession => unreachable!(),
    };
    let result = execute_in_session(
        runtime,
        &manual.handle,
        command,
        serde_json::json!({"defersCommit": true}),
    )
    .await;
    match snapshot_for(runtime, &manual.handle).await {
        Ok(mut snapshot) => {
            if let Err(error) = result {
                snapshot.error = Some(error.to_string());
                snapshot.lost |= is_session_lost(&error.to_string());
            }
            snapshot
        }
        Err(error) => failed(&error, is_session_lost(&error)),
    }
}

pub(super) fn manual_for_read(
    live: &Arc<Mutex<LiveSession>>,
    table: &str,
    database: &str,
    schema: Option<&str>,
) -> Option<ManualSession> {
    let session = live.lock().ok()?;
    let manual = session.table_transaction_session.as_ref()?;
    let connection = session.connection.as_deref()?;
    (manual.matches(session.generation, connection, database, schema, table)
        && session
            .table_targets
            .resolve(table)
            .is_ok_and(|target| target.database == database && target.schema.as_deref() == schema))
    .then(|| manual.clone())
}

pub(super) async fn manual_for_commit(
    runtime: &Arc<RuntimeConnectionUseCases>,
    live: &Arc<Mutex<LiveSession>>,
    table: &str,
) -> Result<Option<SessionHandle>, String> {
    let Some(manual) = live
        .lock()
        .map_err(|_| "The live table session is unavailable.")?
        .table_transaction_session
        .clone()
    else {
        return Ok(None);
    };
    let target = current_target(live, table)?;
    let matches = manual.matches(
        target.0,
        &target.1,
        &target.2,
        target.3.as_deref(),
        &target.4,
    );
    let snapshot = snapshot_for(runtime, &manual.handle).await?;
    if !matches {
        if matches!(
            snapshot.state,
            State::Active | State::Aborted | State::Unknown
        ) {
            return Err("A manual transaction is still open on another table target. Commit or roll it back first.".into());
        }
        return Ok(None);
    }
    Ok(matches!(
        snapshot.state,
        State::Active | State::Aborted | State::Unknown
    )
    .then_some(manual.handle))
}

pub(super) async fn retire(
    runtime: &Arc<RuntimeConnectionUseCases>,
    live: &Arc<Mutex<LiveSession>>,
) {
    let manual = live
        .lock()
        .ok()
        .and_then(|mut session| session.table_transaction_session.take());
    if let Some(manual) = manual {
        close_handle(runtime, manual.handle).await;
    }
}

pub(super) async fn retire_connection(
    runtime: &Arc<RuntimeConnectionUseCases>,
    live: &Arc<Mutex<LiveSession>>,
    connection: &str,
) {
    let manual = live.lock().ok().and_then(|mut session| {
        session
            .table_transaction_session
            .as_ref()
            .is_some_and(|manual| manual.connection == connection)
            .then(|| session.table_transaction_session.take())
            .flatten()
    });
    if let Some(manual) = manual {
        close_handle(runtime, manual.handle).await;
    }
}

async fn open_table_session(
    runtime: &RuntimeConnectionUseCases,
    live: &Arc<Mutex<LiveSession>>,
    target: &(u32, String, String, Option<String>, String),
) -> Result<ManualSession, ApiError> {
    let (read_only, still_current) = live
        .lock()
        .map(|session| {
            (
                session.read_only,
                session.generation == target.0
                    && session.connection.as_deref() == Some(target.1.as_str()),
            )
        })
        .map_err(|_| {
            ApiError::new(
                ApiErrorCode::ServiceUnavailable,
                "The live session is unavailable.",
            )
        })?;
    if !still_current {
        return Err(ApiError::new(
            ApiErrorCode::SessionLost,
            "The selected table session changed.",
        ));
    }
    if read_only {
        return Err(ApiError::new(
            ApiErrorCode::PermissionDenied,
            "The connection is read only.",
        ));
    }
    let context = crate::host_request_context();
    let token = runtime
        .issue_submission_token(context, IdempotentOperation::OpenSession, None)
        .await?;
    let opened = runtime
        .open_session(
            context,
            OpenSessionRequest {
                initial_target: ExecutionTarget::new(
                    ConnectionId::new(target.1.clone()),
                    NamespaceTarget::new(
                        Some(target.2.clone()),
                        None,
                        target.3.clone(),
                        Vec::new(),
                    ),
                ),
                owner: OwnerRef::ClientSession {
                    client_instance_id: context.client_instance_id.clone(),
                    purpose: "native-table-data".into(),
                },
                idempotency_key: token.idempotency_key,
            },
        )
        .await?;
    Ok(ManualSession {
        handle: opened.session.handle,
        live_generation: target.0,
        connection: target.1.clone(),
        database: target.2.clone(),
        schema: target.3.clone(),
        table: target.4.clone(),
    })
}

async fn execute_in_session(
    runtime: &RuntimeConnectionUseCases,
    handle: &SessionHandle,
    command: &str,
    input: serde_json::Value,
) -> Result<Vec<serde_json::Value>, ApiError> {
    let context = crate::host_request_context();
    let session = runtime.get_session(context, handle.clone()).await?;
    let token = runtime
        .issue_submission_token(context, IdempotentOperation::ExecuteInSession, Some(handle))
        .await?;
    let receipt = runtime
        .execute_in_session(
            context,
            ExecuteInSessionRequest {
                handle: handle.clone(),
                expected_context_revision: Some(session.context_revision),
                call: CommandCall {
                    command: command.to_owned(),
                    input,
                },
                idempotency_key: token.idempotency_key,
            },
        )
        .await?;
    let view = loop {
        let view = runtime
            .get_execution(context, receipt.execution_id.clone())
            .await?;
        if view.state.is_terminal() {
            break view;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    };
    if view.state != ExecutionState::Succeeded {
        return Err(ApiError::new(
            view.error_code
                .map(|_| ApiErrorCode::CapabilityUnsupported)
                .unwrap_or(ApiErrorCode::ServiceUnavailable),
            view.error_code
                .map(|code| {
                    format!(
                        "Table command failed: {code:?} ({:?}).",
                        view.effect_outcome
                    )
                })
                .unwrap_or_else(|| "Table command failed; its outcome is unavailable.".into()),
        ));
    }
    let mut outputs = Vec::new();
    for artifact in view.artifact_ids {
        let first = runtime
            .read_artifact_chunk(
                context,
                artifact.clone(),
                datazen::shared::id::Counter::ZERO,
            )
            .await?;
        let (count, mut first) = (first.published_chunk_count.get(), Some(first));
        for index in 0..count {
            let chunk = if let Some(chunk) = first.take() {
                chunk
            } else {
                runtime
                    .read_artifact_chunk(
                        context,
                        artifact.clone(),
                        datazen::shared::id::Counter::new(index),
                    )
                    .await?
            };
            if let Some(output) = chunk.output {
                outputs.push(output);
            }
        }
    }
    Ok(outputs)
}

async fn snapshot_for(
    runtime: &RuntimeConnectionUseCases,
    handle: &SessionHandle,
) -> Result<Snapshot, String> {
    let view = runtime
        .get_session(crate::host_request_context(), handle.clone())
        .await
        .map_err(|error| error.to_string())?;
    Ok(Snapshot {
        state: match view.observed_context.transaction_state {
            datazen::execution::TransactionState::None => State::None,
            datazen::execution::TransactionState::Active => State::Active,
            datazen::execution::TransactionState::Aborted => State::Aborted,
            datazen::execution::TransactionState::Unknown => State::Unknown,
            datazen::execution::TransactionState::Unsupported => State::Unsupported,
        },
        lost: matches!(view.state, SessionState::Lost | SessionState::Closed),
        error: None,
    })
}

async fn close_handle(runtime: &RuntimeConnectionUseCases, handle: SessionHandle) {
    let _ = runtime
        .close_session(
            crate::host_request_context(),
            CloseSessionRequest::new(handle, CloseMode::RollbackAndClose),
        )
        .await;
}

fn current_target(
    live: &Arc<Mutex<LiveSession>>,
    table: &str,
) -> Result<(u32, String, String, Option<String>, String), String> {
    let session = live
        .lock()
        .map_err(|_| "The live table session is unavailable.")?;
    if !session.is_open() {
        return Err("The database session is not open.".into());
    }
    if session.read_only {
        return Err("The connection is read only.".into());
    }
    let target = session.table_targets.resolve(table)?;
    let connection = session
        .connection
        .clone()
        .ok_or("The database connection is unavailable.")?;
    Ok((
        session.generation,
        connection,
        target.database,
        target.schema,
        table.to_owned(),
    ))
}

fn failed(message: &str, lost: bool) -> Snapshot {
    Snapshot {
        state: State::Unknown,
        lost,
        error: Some(message.to_owned()),
    }
}

fn is_session_lost(message: &str) -> bool {
    message.contains("SessionLost") || message.contains("RuntimeEpochMismatch")
}
