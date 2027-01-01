//! The narrow result-cell write shared by Desktop and the native workspace.
use crate::execution::application::requests::{CommandCall, ExecuteInSessionRequest};
use crate::execution::application::use_cases::ConnectionUseCases;
use crate::execution::{
    application::idempotency::IdempotentOperation, ExecutionState, ResultChunk,
    RuntimeResultBinding, WritableMapping,
};
use crate::shared::{
    context::RequestContext,
    error::ApiError,
    id::{ArtifactId, Counter},
};
use crate::table_editing::result_edit::{read_only_error_code, GridReadOnlyReason, WriteTarget};
use crate::table_editing::{
    change_set::value_summary, changes_fingerprint, ArtifactChunkReader, PendingRowChange,
    RowChangeTableContext, TableEditingError,
};
use datazen_driver_api::{ColumnInfo, DatabaseDriver, TableSchema, Value};
use serde::Deserialize;
use serde_json::json;

fn result_rows(output: &serde_json::Value) -> Option<&Vec<serde_json::Value>> {
    if output.get("kind").is_some_and(|kind| kind != "rows") {
        return None;
    }
    output.get("rows")?.as_array()
}

fn preserve_original_chunk(
    mut chunk: ResultChunk,
    statement_index: u32,
    remaining: &mut usize,
    metadata: &mut Option<ResultChunk>,
    selected_row: &mut Option<serde_json::Value>,
) {
    if chunk.source.statement_index != statement_index {
        return;
    }
    if metadata.is_none()
        && chunk.source.writable_mapping == WritableMapping::Verified
        && chunk
            .output
            .as_ref()
            .and_then(|output| output.get("kind"))
            .and_then(|kind| kind.as_str())
            == Some("statementMetadata")
    {
        *metadata = Some(chunk);
        return;
    }
    if selected_row.is_some() {
        return;
    }
    if let Some(output) = chunk.output.as_mut() {
        if let Some(len) = result_rows(output).map(Vec::len) {
            if *remaining >= len {
                *remaining -= len;
            } else if let Some(rows) = output
                .get_mut("rows")
                .and_then(serde_json::Value::as_array_mut)
            {
                // This chunk is owned. Move only the requested row; the original
                // artifact remains unchanged and the rest of the chunk is dropped.
                *selected_row = Some(rows.swap_remove(*remaining));
            }
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ResultWriteError {
    #[error("{0}")]
    Validation(String),
    #[error(transparent)]
    Driver(#[from] datazen_driver_api::DriverError),
    #[error(transparent)]
    Runtime(#[from] ApiError),
    #[error(transparent)]
    Plan(#[from] TableEditingError),
}

pub struct ResultWriteContext<'a> {
    pub runtime: &'a dyn ConnectionUseCases,
    pub artifacts: &'a dyn ArtifactChunkReader,
    pub request: &'a RequestContext,
    pub driver: &'a dyn DatabaseDriver,
    pub connection_id: &'a str,
    pub config_revision: Counter,
    pub read_only: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultCellWrite {
    pub binding: RuntimeResultBinding,
    pub statement_index: u32,
    pub row_index: usize,
    pub column: String,
    pub value: Value,
}

async fn visit_artifacts(
    artifacts: &dyn ArtifactChunkReader,
    context: &RequestContext,
    artifact_ids: Vec<ArtifactId>,
    mut visit: impl FnMut(ResultChunk),
) -> Result<(), ResultWriteError> {
    for artifact in artifact_ids {
        let first = artifacts
            .read_chunk(context, &artifact, Counter::ZERO)
            .await?;
        let count = first.published_chunk_count.get();
        if count == 0 {
            continue;
        }
        visit(first);
        for index in 1..count {
            // Reading every page preserves the authorization and error ordering,
            // even if the observer has seen all data it needs.
            visit(
                artifacts
                    .read_chunk(context, &artifact, Counter::new(index))
                    .await?,
            );
        }
    }
    Ok(())
}

async fn visit_chunks(
    runtime: &dyn ConnectionUseCases,
    artifacts: &dyn ArtifactChunkReader,
    context: &RequestContext,
    execution: crate::shared::id::ExecutionId,
    visit: impl FnMut(ResultChunk),
) -> Result<(), ResultWriteError> {
    let view = runtime.get_execution(context, execution).await?;
    visit_artifacts(artifacts, context, view.artifact_ids, visit).await
}

async fn chunks(
    runtime: &dyn ConnectionUseCases,
    artifacts: &dyn ArtifactChunkReader,
    context: &RequestContext,
    execution: crate::shared::id::ExecutionId,
) -> Result<Vec<ResultChunk>, ResultWriteError> {
    let mut chunks = Vec::new();
    visit_chunks(runtime, artifacts, context, execution, |chunk| chunks.push(chunk)).await?;
    Ok(chunks)
}

async fn execute(
    runtime: &dyn ConnectionUseCases,
    artifacts: &dyn ArtifactChunkReader,
    context: &RequestContext,
    binding: &RuntimeResultBinding,
    expected_context: &crate::execution::SessionContext,
    command: &str,
    input: serde_json::Value,
) -> Result<Vec<ResultChunk>, ResultWriteError> {
    let original = runtime
        .get_execution(context, binding.execution_id.clone())
        .await?;
    if original.runtime_binding.as_ref() != Some(binding) {
        return Err(ResultWriteError::Validation(
            "Result resource is no longer writable".into(),
        ));
    }
    let session = runtime.get_session(context, binding.handle.clone()).await?;
    // The same target check the command makes, from the same one representation:
    // a write must not be aimed at a session that now points somewhere else.
    if WriteTarget::of(&session.observed_context) != WriteTarget::of(expected_context) {
        return Err(ResultWriteError::Validation(
            "Result session context changed; execute the query again before editing".into(),
        ));
    }
    let token = runtime
        .issue_submission_token(
            context,
            IdempotentOperation::ExecuteInSession,
            Some(&binding.handle),
        )
        .await?;
    let receipt = runtime
        .execute_in_session(
            context,
            ExecuteInSessionRequest {
                handle: binding.handle.clone(),
                expected_context_revision: Some(session.context_revision),
                call: CommandCall {
                    command: command.into(),
                    input,
                },
                idempotency_key: token.idempotency_key,
            },
        )
        .await?;
    loop {
        let view = runtime
            .get_execution(context, receipt.execution_id.clone())
            .await?;
        if view.state.is_terminal() {
            if view.state != ExecutionState::Succeeded {
                return Err(ResultWriteError::Validation(format!("Result edit failed: {:?}; effect: {:?}. Inspect the current transaction before retrying.", view.error_code, view.effect_outcome)));
            }
            return chunks(runtime, artifacts, context, receipt.execution_id).await;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

/// Commit a single direct base-column edit on its original execution resource.
pub async fn commit_query_result_cell(
    binding: ResultWriteContext<'_>,
    request: ResultCellWrite,
) -> Result<(), ResultWriteError> {
    write_result_cell(binding, request, false).await.map(|_| ())
}

/// Display data derived from the same prepared UPDATE and the same original
/// runtime resource as a commit. The SQL and summaries are never executed.
pub struct ResultCellPreview {
    pub table: String,
    pub fingerprint: String,
    pub sql_template: String,
    pub parameter_summary: Vec<String>,
}

/// Returns the exact prepared UPDATE without executing it. Metadata is resolved
/// on the same session as a commit, so review cannot imply a stale target is valid.
pub async fn preview_query_result_cell(
    binding: ResultWriteContext<'_>,
    request: ResultCellWrite,
) -> Result<ResultCellPreview, ResultWriteError> {
    write_result_cell(binding, request, true)
        .await?
        .ok_or_else(|| ResultWriteError::Validation("Result edit preview unavailable".into()))
}

async fn write_result_cell(
    binding: ResultWriteContext<'_>,
    request: ResultCellWrite,
    preview: bool,
) -> Result<Option<ResultCellPreview>, ResultWriteError> {
    let ResultWriteContext {
        runtime,
        artifacts,
        request: context,
        driver,
        connection_id,
        config_revision,
        read_only,
    } = binding;
    let view = runtime
        .get_execution(context, request.binding.execution_id.clone())
        .await?;
    if view.state != ExecutionState::Succeeded
        || view.runtime_binding.as_ref() != Some(&request.binding)
    {
        return Err(ResultWriteError::Validation(
            "Result requires its original live session".into(),
        ));
    }
    // The connection's own state, read once and up front — before a single
    // statement of this write is built:
    //
    // * the session names the connection the write would go to;
    // * a **read-only connection refuses every write**, and it says so in the
    //   grid's own reason code. The narrow mapping verdict says nothing about
    //   that flag, and the origin verdict is not the only channel that can
    //   open a cell, so the host has to ask for it itself: the refusal
    //   happens before anything of the write leaves the process;
    // * the connection's configuration must still be the one this session was
    //   opened with.
    let session = runtime
        .get_session(context, request.binding.handle.clone())
        .await?;
    if read_only {
        // **Which code a refusal carries is a rule, and the rule lives in the
        // shared layer.** The shell asks `read_only_error_code` for it rather
        // than writing the code out: `SessionReadOnly` is already one of the
        // editability reasons, so a read-only connection is refused with the
        // same code the origin verdict would have used — the two ends of the
        // same decision agree, and the vocabulary stays in one place.
        let code = read_only_error_code(GridReadOnlyReason::SessionReadOnly);
        return Err(ResultWriteError::Validation(format!(
            "{code}: Connection is read-only; result cells cannot be written back"
        )));
    }
    if session.connection_id.as_str() != connection_id || config_revision != session.config_revision
    {
        return Err(ResultWriteError::Validation(
            "Result connection configuration changed".into(),
        ));
    }
    let mut metadata = None;
    let mut selected_row = None;
    let mut remaining = request.row_index;
    visit_chunks(
        runtime,
        artifacts,
        context,
        request.binding.execution_id.clone(),
        |chunk| {
            preserve_original_chunk(
                chunk, request.statement_index, &mut remaining, &mut metadata, &mut selected_row,
            );
        },
    )
    .await?;
    let metadata = metadata.ok_or_else(|| {
        ResultWriteError::Validation("Result has no verified writable source".into())
    })?;
    let source = &metadata.source;
    let relation = source
        .relation
        .as_ref()
        .ok_or_else(|| ResultWriteError::Validation("Result relation unavailable".into()))?;
    // Never silently redirect a retained result to another target. What decides
    // that is **where the write goes and as whom** — the namespace and the
    // effective identity — never the session's *mode*: a statement may open a
    // transaction, change autocommit or move the search path while it runs, and
    // the observed context is captured *after* the statement, so comparing raw
    // contexts would make a verified result permanently unwritable for those
    // drivers. Both sides go through `WriteTarget`, one representation, one
    // place that decides "the same target" (`result_edit::WriteTarget`).
    if session.connection_id != relation.connection_id
        || WriteTarget::of(&session.observed_context) != WriteTarget::of(&source.context)
    {
        return Err(ResultWriteError::Validation(
            "Result session context changed; execute the query again before editing".into(),
        ));
    }
    let columns: Vec<ColumnInfo> = serde_json::from_value(
        metadata
            .output
            .as_ref()
            .and_then(|output| output.get("columns"))
            .cloned()
            .ok_or_else(|| ResultWriteError::Validation("Result columns unavailable".into()))?,
    )
    .map_err(|_| ResultWriteError::Validation("Invalid result columns".into()))?;
    let row: Vec<Option<Value>> = serde_json::from_value(
        selected_row.ok_or_else(|| ResultWriteError::Validation("Result row unavailable".into()))?,
    )
    .map_err(|_| ResultWriteError::Validation("Invalid result row".into()))?;
    let table = relation
        .object
        .as_ref()
        .ok_or_else(|| ResultWriteError::Validation("Result relation unavailable".into()))?
        .name
        .clone();
    let schema_chunks = execute(runtime, artifacts, context, &request.binding, &source.context, "get_table_schema", json!({"table":table,"database":relation.namespace.database,"schema":relation.namespace.schema})).await?;
    let data = schema_chunks
        .iter()
        .filter_map(|chunk| chunk.output.as_ref())
        .find(|output| output.get("kind").and_then(|kind| kind.as_str()) == Some("commandResult"))
        .and_then(|output| output.get("data"))
        .ok_or_else(|| ResultWriteError::Validation("Result schema unavailable".into()))?;
    let schema: TableSchema = serde_json::from_value(
        data.get("schema")
            .cloned()
            .ok_or_else(|| ResultWriteError::Validation("Result schema unavailable".into()))?,
    )
    .map_err(|_| ResultWriteError::Validation("Invalid result schema".into()))?;
    let resolved = data.get("resolvedTarget").ok_or_else(|| {
        ResultWriteError::Validation("Driver cannot confirm result identity".into())
    })?;
    if crate::execution::application::result_mapping::verify_result_mapping(
        relation.connection_id.clone(),
        &columns,
        &schema,
        resolved,
    )
    .as_ref()
        != Some(relation)
    {
        return Err(ResultWriteError::Validation(
            "Result relation changed; execute the query again".into(),
        ));
    }
    let keys = schema.effective_primary_keys();
    if keys.contains(&request.column) {
        return Err(ResultWriteError::Validation(
            "Primary key edits require the table ChangeSet editor".into(),
        ));
    }
    let column_index = columns
        .iter()
        .position(|column| column.name == request.column)
        .ok_or_else(|| ResultWriteError::Validation("Result column unavailable".into()))?;
    let pk = keys
        .iter()
        .map(|key| {
            let index = columns
                .iter()
                .position(|column| &column.name == key)
                .ok_or_else(|| {
                    ResultWriteError::Validation("Result primary key unavailable".into())
                })?;
            let value = row.get(index).cloned().flatten().ok_or_else(|| {
                ResultWriteError::Validation("Null result primary key cannot be edited".into())
            })?;
            Ok((key.as_str(), Some(value)))
        })
        .collect::<Result<Vec<_>, ResultWriteError>>()?;
    let mut statement = driver
        .build_update_statement(
            &table,
            &[(request.column.as_str(), Some(request.value.clone()))],
            &pk,
        )
        .map_err(ResultWriteError::Driver)?;
    statement.sql = driver
        .qualify_sql_target(
            &statement.sql,
            relation.namespace.database.as_deref(),
            relation.namespace.schema.as_deref(),
        )
        .ok_or_else(|| {
            ResultWriteError::Validation("Driver cannot qualify result writes".into())
        })?;
    if preview {
        let change = PendingRowChange {
            row_identity: pk
                .iter()
                .map(|(name, value)| ((*name).to_owned(), value.clone()))
                .collect(),
            original_values: [(
                request.column.clone(),
                row.get(column_index).cloned().flatten(),
            )]
            .into(),
            current_values: [(request.column.clone(), Some(request.value.clone()))].into(),
            changed_columns: vec![request.column.clone()],
            delete_marked: false,
            insert_marked: false,
            expression_values: Default::default(),
        };
        let target = RowChangeTableContext {
            connection_id: connection_id.into(),
            db_session_id: request.binding.handle.db_session_id.as_str().into(),
            driver_type: driver.driver_type(),
            database: relation.namespace.database.clone(),
            schema: relation.namespace.schema.clone(),
            table,
        };
        let fingerprint = changes_fingerprint(&target, std::slice::from_ref(&change))?;
        let parameter_summary = std::iter::once(format!(
            "SET {}={}",
            request.column,
            value_summary(&Some(request.value)),
        ))
        .chain(
            pk.iter()
                .map(|(column, value)| format!("PK {column}={}", value_summary(value))),
        )
        .collect();
        return Ok(Some(ResultCellPreview {
            table: target.table,
            fingerprint,
            sql_template: statement.sql,
            parameter_summary,
        }));
    }
    let output = execute(
        runtime,
        artifacts,
        context,
        &request.binding,
        &source.context,
        "query",
        json!({"sql":statement.sql,"boundParameters":statement.parameters}),
    )
    .await?;
    let affected = output
        .iter()
        .filter_map(|chunk| chunk.output.as_ref())
        .filter_map(|output| output.get("rowsAffected").and_then(|value| value.as_u64()))
        .next();
    if affected == Some(0) {
        // MySQL reports changed rows: a concurrent writer may already have set
        // the requested value. Confirm it on this resource before calling it unchanged.
        // 装配（引用/占位符/谓词）在 modules `result_edit::confirm_unchanged_read_sql`
        // 定稿（host-boundary 残余收口）；限定与执行留宿主运行时侧。
        let (sql, parameters) = crate::table_editing::result_edit::confirm_unchanged_read_sql(
            driver,
            &table,
            &request.column,
            &pk,
        )?;
        let sql = driver
            .qualify_sql_target(
                &sql,
                relation.namespace.database.as_deref(),
                relation.namespace.schema.as_deref(),
            )
            .ok_or_else(|| {
                ResultWriteError::Validation("Driver cannot qualify result reads".into())
            })?;
        let check = execute(
            runtime,
            artifacts,
            context,
            &request.binding,
            &source.context,
            "query",
            json!({"sql":sql,"boundParameters":parameters}),
        )
        .await?;
        let expected = serde_json::to_value(&request.value)
            .map_err(|_| ResultWriteError::Validation("Invalid edit value".into()))?;
        let values: Vec<&serde_json::Value> = check
            .iter()
            .filter_map(|chunk| chunk.output.as_ref())
            .filter_map(result_rows)
            .flatten()
            .collect();
        if values.len() == 1 && values[0].as_array().and_then(|row| row.first()) == Some(&expected)
        {
            return Ok(None);
        }
        return Err(ResultWriteError::Validation(
            "Result row changed or was deleted; inspect the target before retrying".into(),
        ));
    }
    if affected != Some(1) {
        return Err(ResultWriteError::Validation(format!("Result edit reported {:?} affected rows. Inspect the target and current transaction before retrying.", affected)));
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
