//! Receipt-scoped SQL command output for the live Rune workspace.
use super::{ConnectionId, Counter, ExecutionTarget, LiveSession, RuntimeConnectionUseCases};
use datazen::execution::application::ConnectionUseCases;
use datazen::execution::application::requests::{
    CloseMode, CloseSessionRequest, CommandCall, ExecuteAtTargetRequest, ExecuteInSessionRequest,
    OpenSessionRequest,
};
use datazen::execution::{
    IdempotentOperation, RuntimeResultBinding, SessionHandle, WritableMapping,
};
use datazen::shared::context::OwnerRef;
use std::sync::{Arc, Mutex};

/// Worker-local bridge; never changes the published failure text or order.
pub(super) struct QueryReadOnlyObservation<'a> {
    pub backend: &'a crate::backend::HostSessionBackend,
    pub owned: bool,
    pub refused: &'a mut bool,
}

pub(super) async fn explain_query_observed(
    runtime: &Arc<RuntimeConnectionUseCases>,
    profiles: &Arc<crate::backend::HostProfiles>,
    session: &Arc<Mutex<LiveSession>>,
    sql: &str,
    target: Option<&datazen_ui_api::NativeQueryDatabase>,
    stop: &std::sync::atomic::AtomicBool,
    note_execution: impl Fn(bool),
) -> Result<datazen_ui_api::ExplainResult, String> {
    // The opted-in driver also checks its dialect splitter; never accept an EXPLAIN
    // statement as input, so this action cannot request ANALYZE.
    let supported =
        datazen::execution::domain::sql_guard::sql_main_keyword(sql).is_some_and(|keyword| {
            matches!(
                keyword.as_str(),
                "SELECT" | "VALUES" | "TABLE" | "UPDATE" | "INSERT" | "DELETE" | "MERGE"
            )
        });
    if !supported || datazen_driver_api::sql_dump::split_sql_statements(sql).len() != 1 {
        return Err("Explain requires one SELECT or data-change statement.".into());
    }
    let (connection, database) = {
        let session = session
            .lock()
            .map_err(|_| "The live session is unavailable.")?;
        if !session.supports_query_explain() {
            return Err("Explain is not available on this connection.".into());
        }
        let database = match target {
            Some(target) if session.allows_query_database(target) => Some(target.database.clone()),
            Some(_) => return Err("The selected query database is no longer available.".into()),
            None => session.database.clone(),
        };
        (
            session
                .connection
                .clone()
                .ok_or("The live connection is unavailable.")?,
            database,
        )
    };
    let mut plan = None;
    consume_query_command(
        runtime,
        profiles,
        connection,
        database,
        "explain",
        sql,
        None,
        false,
        None,
        stop,
        None,
        None,
        note_execution,
        |mut output| {
            if output["kind"] != "commandResult" {
                return Ok(());
            }
            let data = output
                .get_mut("data")
                .map(serde_json::Value::take)
                .unwrap_or_default();
            let result: datazen_ui_api::ExplainResult = serde_json::from_value(data)
                .map_err(|_| "The server returned an unreadable query plan.")?;
            if result.plan_text.trim().is_empty() || plan.replace(result).is_some() {
                return Err("The server returned ambiguous query plan output.".into());
            }
            Ok(())
        },
    )
    .await?;
    plan.ok_or_else(|| "The server returned no query plan.".into())
}

/// Submit one command against the validated live target, wait for its exact
/// receipt, and consume its published chunks in order.
pub(super) async fn consume_query_command(
    runtime: &Arc<RuntimeConnectionUseCases>,
    profiles: &Arc<crate::backend::HostProfiles>,
    connection: String,
    database: Option<String>,
    command: &'static str,
    sql: &str,
    published_row_limit: Option<u32>,
    retain_writable: bool,
    editor_handle: Option<&SessionHandle>,
    stop: &std::sync::atomic::AtomicBool,
    read_only: Option<QueryReadOnlyObservation<'_>>,
    published: Option<&mut Option<datazen_ui_api::NativePublishedQueryResults>>,
    note_execution: impl Fn(bool),
    consume: impl FnMut(serde_json::Value) -> Result<(), String>,
) -> Result<Option<PublishedQueryArtifact>, String> {
    let ctx = crate::host_request_context().clone();
    let target = ExecutionTarget::new(
        ConnectionId::new(connection.clone()),
        datazen::connection::domain::NamespaceTarget::new(database, None, None, Vec::new()),
    );
    let mut input = serde_json::json!({ "sql": sql });
    if let Some(rows) = published_row_limit {
        input["publishedRowLimit"] = serde_json::json!(rows);
    }
    let handle = if retain_writable {
        open_for_result(runtime, target.clone()).await.ok()
    } else {
        None
    };
    let receipt = async {
        if let Some(session_handle) = editor_handle.or(handle.as_ref()) {
            let session = runtime.get_session(&ctx, session_handle.clone()).await?;
            let token = runtime
                .issue_submission_token(
                    &ctx,
                    IdempotentOperation::ExecuteInSession,
                    Some(session_handle),
                )
                .await?;
            if retain_writable && editor_handle.is_none() {
                input["verifyResultWrite"] = true.into();
            }
            runtime
                .execute_in_session(
                    &ctx,
                    ExecuteInSessionRequest {
                        handle: session_handle.clone(),
                        expected_context_revision: Some(session.context_revision),
                        call: CommandCall {
                            command: command.into(),
                            input,
                        },
                        idempotency_key: token.idempotency_key,
                    },
                )
                .await
        } else {
            let token = runtime
                .issue_submission_token(&ctx, IdempotentOperation::ExecuteAtTarget, None)
                .await?;
            runtime
                .execute_at_target(
                    &ctx,
                    ExecuteAtTargetRequest {
                        target,
                        expected_config_revision: Counter::new(profiles.revision_of(&connection)),
                        call: CommandCall {
                            command: command.into(),
                            input,
                        },
                        idempotency_key: token.idempotency_key,
                    },
                )
                .await
        }
    }
    .await;
    let result = match receipt {
        Ok(receipt) => {
            capture_observed(
                runtime,
                &receipt.execution_id,
                stop,
                read_only,
                published,
                note_execution,
                consume,
            )
            .await
        }
        Err(error) => Err(error.to_string()),
    };
    if let Some(handle) = handle {
        if !result
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .is_some_and(|artifact| artifact.write.is_some())
        {
            close_result_session(runtime, handle).await;
        }
    }
    result
}

pub(super) async fn open_for_editor(
    runtime: &RuntimeConnectionUseCases,
    target: &datazen_ui_api::NativeQueryDatabase,
    editor: datazen::shared::id::EditorSessionId,
) -> Result<SessionHandle, datazen::shared::error::ApiError> {
    let ctx = crate::host_request_context();
    open_query_session(
        runtime,
        ExecutionTarget::new(
            ConnectionId::new(target.connection_id.clone()),
            datazen::connection::domain::NamespaceTarget::new(
                Some(target.database.clone()),
                None,
                None,
                Vec::new(),
            ),
        ),
        OwnerRef::Editor {
            client_instance_id: ctx.client_instance_id.clone(),
            editor_session_id: editor,
        },
    )
    .await
}

async fn open_for_result(
    runtime: &RuntimeConnectionUseCases,
    target: ExecutionTarget,
) -> Result<SessionHandle, datazen::shared::error::ApiError> {
    let ctx = crate::host_request_context();
    open_query_session(
        runtime,
        target,
        OwnerRef::ClientSession {
            client_instance_id: ctx.client_instance_id.clone(),
            purpose: "native-query-result".into(),
        },
    )
    .await
}

async fn open_query_session(
    runtime: &RuntimeConnectionUseCases,
    target: ExecutionTarget,
    owner: OwnerRef,
) -> Result<SessionHandle, datazen::shared::error::ApiError> {
    let ctx = crate::host_request_context();
    let token = runtime
        .issue_submission_token(ctx, IdempotentOperation::OpenSession, None)
        .await?;
    let receipt = runtime
        .open_session(
            ctx,
            OpenSessionRequest {
                initial_target: target,
                owner,
                idempotency_key: token.idempotency_key,
            },
        )
        .await?;
    Ok(receipt.session.handle)
}

pub(super) async fn close_result_session(
    runtime: &RuntimeConnectionUseCases,
    handle: SessionHandle,
) {
    let _ = runtime
        .close_session(
            crate::host_request_context(),
            CloseSessionRequest::new(handle, CloseMode::RollbackAndClose),
        )
        .await;
}

pub(super) async fn capture(
    runtime: &RuntimeConnectionUseCases,
    execution: &datazen::shared::id::ExecutionId,
    stop: &std::sync::atomic::AtomicBool,
    note_execution: impl Fn(bool),
    consume: impl FnMut(serde_json::Value) -> Result<(), String>,
) -> Result<Option<PublishedQueryArtifact>, String> {
    capture_observed(
        runtime,
        execution,
        stop,
        None,
        None,
        note_execution,
        consume,
    )
    .await
}

async fn capture_observed(
    runtime: &RuntimeConnectionUseCases,
    execution: &datazen::shared::id::ExecutionId,
    stop: &std::sync::atomic::AtomicBool,
    read_only: Option<QueryReadOnlyObservation<'_>>,
    published: Option<&mut Option<datazen_ui_api::NativePublishedQueryResults>>,
    note_execution: impl Fn(bool),
    mut consume: impl FnMut(serde_json::Value) -> Result<(), String>,
) -> Result<Option<PublishedQueryArtifact>, String> {
    let ctx = crate::host_request_context();
    // The serial host worker is occupied by this query. Read cancellation
    // intent outside its job queue and apply it only to this exact receipt.
    use datazen::execution::CancelDisposition;
    use std::sync::atomic::Ordering;
    let mut stop_seen = false;
    let view = loop {
        let view = match runtime.get_execution(&ctx, execution.clone()).await {
            Ok(view) => view,
            Err(error) => {
                if let Some(observer) = read_only.as_ref() {
                    observer.backend.forget_query_read_only_receipt(execution);
                }
                return Err(error.to_string());
            }
        };
        if view.state.is_terminal() {
            note_execution(true);
            break view;
        }
        if stop.swap(false, Ordering::AcqRel) {
            stop_seen = true;
            let receipt = runtime.cancel_execution(&ctx, execution.clone()).await;
            if !receipt.is_ok_and(|receipt| {
                matches!(
                    receipt.disposition,
                    CancelDisposition::Requested | CancelDisposition::AlreadyFinished
                )
            }) {
                note_execution(false);
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    };
    if let Some(observer) = read_only {
        use datazen::execution::{ExecutionErrorCode, ExecutionState};
        if observer.owned
            && !stop_seen
            && !stop.load(Ordering::Acquire)
            && &view.execution_id == execution
            && view.state == ExecutionState::Failed
            && view.error_code == Some(ExecutionErrorCode::HostRejected)
        {
            *observer.refused = observer.backend.take_query_read_only_receipt(execution);
        } else {
            observer.backend.forget_query_read_only_receipt(execution);
        }
    }
    if let Some(published) = published {
        use datazen::execution::ResultCompleteness;
        if !view.artifact_ids.is_empty() && view.result_completeness != ResultCompleteness::Pending
        {
            *published = Some(datazen_ui_api::NativePublishedQueryResults {
                execution_id: view.execution_id.as_str().to_owned(),
                artifact_ids: view
                    .artifact_ids
                    .iter()
                    .map(|id| id.as_str().to_owned())
                    .collect(),
                truncated: view.result_completeness == ResultCompleteness::Truncated,
            });
        }
    }
    if view.state != datazen::execution::ExecutionState::Succeeded {
        if view.error_code == Some(datazen::execution::ExecutionErrorCode::Cancelled) {
            return Err("the statement failed: Cancelled".into());
        }
        let classification = match view.error_code {
            Some(code) => format!("the statement failed: {code:?}"),
            None => "the statement failed".to_string(),
        };
        let diagnostic = read_execution_diagnostic(runtime, &ctx, &view.artifact_ids).await;
        let Some(diagnostic) = diagnostic else {
            return Err(classification);
        };
        let effect_outcome = match view.effect_outcome {
            datazen::execution::domain::EffectOutcome::NotStarted => "notStarted",
            datazen::execution::domain::EffectOutcome::Completed => "completed",
            datazen::execution::domain::EffectOutcome::RolledBack => "rolledBack",
            datazen::execution::domain::EffectOutcome::PartiallyApplied => "partiallyApplied",
            datazen::execution::domain::EffectOutcome::Unknown => "unknown",
        };
        return Err(format!(
            "{classification}\n\n[DataZen safe diagnostic]\nfailed: {diagnostic}; effect: {}",
            effect_outcome
        ));
    }
    let mut retained = None;
    for artifact in &view.artifact_ids {
        let first = runtime
            .read_artifact_chunk(&ctx, artifact.clone(), Counter::ZERO)
            .await
            .map_err(|error| error.to_string())?;
        if view.artifact_ids.len() == 1 && first.complete {
            retained = Some(PublishedQueryArtifact {
                execution_id: execution.as_str().to_owned(),
                artifact_id: artifact.as_str().to_owned(),
                write: None,
                dashboard_eligible: false,
            });
        }
        let (count, mut first) = (first.published_chunk_count.get(), Some(first));
        for index in 0..count {
            let chunk = if let Some(chunk) = first.take() {
                chunk
            } else {
                runtime
                    .read_artifact_chunk(&ctx, artifact.clone(), Counter::new(index))
                    .await
                    .map_err(|error| error.to_string())?
            };
            if let Some(output) = chunk.output {
                if output["kind"] == "statementMetadata"
                    && chunk.source.writable_mapping == WritableMapping::Verified
                {
                    if let Some((artifact, binding)) =
                        retained.as_mut().zip(view.runtime_binding.as_ref())
                    {
                        if let Ok(keys) =
                            serde_json::from_value::<Vec<String>>(output["primaryKeys"].clone())
                        {
                            if !keys.is_empty() {
                                artifact.write = Some(WritableResult {
                                    binding: binding.clone(),
                                    keys,
                                });
                            }
                        }
                    }
                }
                consume(output)?;
            }
        }
    }
    Ok(retained)
}

async fn read_execution_diagnostic(
    runtime: &RuntimeConnectionUseCases,
    ctx: &datazen::shared::context::RequestContext,
    artifact_ids: &[datazen::shared::id::ArtifactId],
) -> Option<String> {
    for artifact in artifact_ids.iter().rev().take(4) {
        let Ok(first) = runtime
            .read_artifact_chunk(ctx, artifact.clone(), Counter::ZERO)
            .await
        else {
            continue;
        };
        let Some(last_index) = first.published_chunk_count.get().checked_sub(1) else {
            continue;
        };
        let last = if last_index == 0 {
            first
        } else {
            let Ok(last) = runtime
                .read_artifact_chunk(ctx, artifact.clone(), Counter::new(last_index))
                .await
            else {
                continue;
            };
            last
        };
        let Some(output) = last.output else {
            continue;
        };
        if output["kind"] != "executionError" {
            continue;
        }
        let Some(message) = output["message"].as_str() else {
            continue;
        };
        let safe = datazen_infra::redaction::safe_message(message);
        if !safe.trim().is_empty() {
            return Some(safe);
        }
    }
    None
}

pub(super) struct PublishedQueryArtifact {
    pub execution_id: String,
    pub artifact_id: String,
    pub write: Option<WritableResult>,
    pub dashboard_eligible: bool,
}

pub(super) struct WritableResult {
    pub binding: RuntimeResultBinding,
    pub keys: Vec<String>,
}
