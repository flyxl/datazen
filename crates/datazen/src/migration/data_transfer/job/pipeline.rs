//! 有界管道（§6.2）：固定源 reader → 有界 typed row batch → IR 转换 →
//! 有界参数批次 → 固定目标 writer/transaction → commit → checkpoint。
//!
//! - 每 pipeline 缓冲初值 8 MiB（[`PIPELINE_INITIAL_BYTES`]），计入解码行、
//!   转换副本与待发送参数；单值超限明确失败、不扩张缓冲绕过限制。
//! - 批大小受行上限、字节上限与 driver 参数三上限约束。
//! - 慢目标时源暂停（单执行任务 + 在途写入必须先结算）；取消/错误唤醒两端，
//!   停止新读取、终结快照、等待在途写入实际结果后 cleanup。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::jobs::job::{CommitBoundary, JobProgress};
use crate::shared::clock::Clock;
use crate::shared::id::Counter;
use datazen_driver_api::{
    ConnectionHandle, DatabaseDriver, LegacySqlDialect, SqlDialect, TransactionHandle, Value,
};
use sha2::{Digest, Sha256};

use crate::migration::data_transfer::error::TransferError;
use crate::migration::data_transfer::execute::ValueFormatter;
use crate::migration::data_transfer::model::{
    ColumnMapping, TableExecutionOutcome, TableExecutionResult, TableInspectResult, TransferJob,
    WriteMode,
};
use crate::migration::data_transfer::recordset::SourceScope;
use crate::migration::data_transfer::resume::{ChunkedTableResult, TransferResumeCheckpoint};

use crate::migration::data_transfer::job::checkpoint::commit_boundary;

mod budget;
mod page;
mod write_mode;

pub use budget::{row_bytes, value_bytes, PipelineBudget, PIPELINE_INITIAL_BYTES};
pub(crate) use page::{read_page_within_budget, PageSource};
use write_mode::{apply_empty_table_truncate, truncate_statement, EmptyTruncateOutcome};

/// 有界管道执行上下文（与 ChunkedTransferContext 对齐，但带字节账与逐批边界）。
pub struct BoundedPipelineContext<'a> {
    pub job: &'a TransferJob,
    pub table: &'a TableInspectResult,
    pub source_schema: &'a datazen_driver_api::TableSchema,
    pub target_schema: &'a datazen_driver_api::TableSchema,
    pub source_driver: &'a dyn DatabaseDriver,
    pub source_handle: &'a ConnectionHandle,
    pub target_driver: &'a dyn DatabaseDriver,
    pub target_handle: &'a ConnectionHandle,
    pub source_scope: &'a SourceScope,
    pub source_table_ref: &'a str,
    pub target_table_ref: &'a str,
    pub source_quote: char,
    pub target_type: &'a str,
    pub columns: &'a [&'a ColumnMapping],
    pub formatter: &'a ValueFormatter<'a>,
    pub cancelled: Option<Arc<AtomicBool>>,
    pub write_started: Option<&'a AtomicBool>,
    pub checkpoint: &'a mut dyn TransferResumeCheckpoint,
    /// 提交边界的时刻来源，由组装层（[`crate::migration::data_transfer::job::handler::DataTransferHandler`]）注入。
    pub clock: &'a dyn Clock,
}

pub struct BoundedTableOutcome {
    pub result: ChunkedTableResult,
    pub boundaries: Vec<CommitBoundary>,
    pub progress: JobProgress,
    pub max_buffer_bytes: usize,
}

fn payload_digest(params: &[Value], truncates_target: bool) -> String {
    let mut hasher = Sha256::new();
    if truncates_target {
        hasher.update(b"truncate-before-insert");
    }
    for value in params {
        match value {
            Value::Null => hasher.update(b"null"),
            Value::String(s) => {
                hasher.update(s.as_bytes());
            }
            Value::Bytes(b) => hasher.update(b),
            other => hasher.update(format!("{other:?}").as_bytes()),
        }
    }
    format!("{:x}", hasher.finalize())
}

/// 单表有界数据阶段：读页 → 转换 → 参数批次 → 事务写入 → commit → checkpoint。
pub async fn execute_bounded_table(
    context: &mut BoundedPipelineContext<'_>,
) -> Result<BoundedTableOutcome, TransferError> {
    use crate::migration::data_transfer::resume::fingerprint::{
        cursor_value_supported, effective_chunk_size, fingerprint_source_rows, remaining_page_limit,
        source_projection, verify_snapshot_cursor,
    };
    use crate::migration::data_transfer::resume::{resumable_primary_key, supports_chunk_driver};

    if context.checkpoint.is_invalidated() {
        return Err(TransferError::validation("resume checkpoint was invalidated; return to preview"));
    }
    let mapping = context
        .job
        .tables
        .iter()
        .find(|mapping| mapping.source_table == context.table.source_table);
    let recordset = mapping.and_then(|mapping| mapping.recordset.as_ref());
    let driver_type = context.source_driver.driver_type();
    let (keys, offset_paging) =
        match resumable_primary_key(context.source_schema, recordset, &driver_type) {
            Ok(keys) => (keys, false),
            Err(error) => {
                if context.checkpoint.has_table_progress(&context.table.source_table) {
                    context.checkpoint.invalidate();
                    return Err(error);
                }
                if !context.source_driver.supports_offset() {
                    return Err(error);
                }
                (
                    crate::migration::data_transfer::resume::fingerprint::primary_key_for_snapshot(
                        context.source_schema,
                        recordset,
                        &driver_type,
                    )?,
                    true,
                )
            }
        };
    if !supports_chunk_driver(context.target_type) {
        return Err(TransferError::unsupported(format!(
            "target driver '{}' has no verified bounded chunk transaction contract",
            context.target_type
        )));
    }
    if context
        .source_schema
        .table_options
        .supports_consistent_snapshot
        != Some(true)
    {
        return Err(TransferError::unsupported(
            "source relation is not proven to use a stable transactional snapshot",
        ));
    }
    if context
        .target_schema
        .table_options
        .supports_consistent_snapshot
        != Some(true)
    {
        return Err(TransferError::unsupported(
            "target relation is not proven transactional",
        ));
    }
    if context.source_handle.id == context.target_handle.id {
        return Err(TransferError::unsupported(
            "in-table resume requires separate source and target database sessions",
        ));
    }

    let projection = source_projection(context.columns, &keys);
    // 绑参上限来自 SqlDialect 契约；旧驱动 API 只报数字，取 limit() 保持一致。
    let chunk_size = effective_chunk_size(
        context.job.options.batch_size,
        context.columns.len(),
        LegacySqlDialect::new(context.target_driver)
            .max_bound_parameters()
            .limit(),
    )?;
    let cursor_indexes = keys
        .iter()
        .map(|key| {
            projection
                .iter()
                .position(|column| column == key)
                .ok_or_else(|| TransferError::validation("key projection is incomplete"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let select_from = format!(
        "SELECT {} FROM {}",
        projection
            .iter()
            .map(|column| {
                datazen_driver_api::sql_identifiers::quote_ident_sql(column, context.source_quote)
            })
            .collect::<Vec<_>>()
            .join(", "),
        context.source_table_ref
    );
    let row_limit = recordset
        .map(|recordset| {
            crate::migration::data_transfer::recordset::resolve_recordset(
                recordset,
                context.source_schema,
            )
        })
        .transpose()?
        .and_then(|resolved| resolved.limit)
        .map(|limit| limit as u64);

    let prior_committed = context
        .checkpoint
        .table_has_committed_chunks(&context.table.source_table);
    let prior_outcome = if prior_committed {
        TableExecutionOutcome::PartiallyApplied
    } else {
        TableExecutionOutcome::NotStarted
    };
    let mut budget = PipelineBudget::new();
    let mut progress = JobProgress::default();
    let truncate_sql = if context.job.write_mode == WriteMode::TruncateInsert {
        Some(truncate_statement(context)?)
    } else {
        None
    };

    // 显式写入的 identity / 自增值不会推进目标序列：导入 (41, 42) 后下一次
    // 自增插入会拿到 1，与已提交的 id 撞车。列清单与目标 schema 在这里算一次，
    // 每个成功批次在自己的事务里推进（与 `execute/dispatcher.rs` 的收敛点一致）。
    // 目标 schema 取不到时留 `None`：驱动按自己的默认 schema 解析，而
    // `database_target()` 在数据阶段缺失早已在上游被拒。
    let identity_schema: Option<String> = context
        .job
        .database_target()
        .ok()
        .and_then(|target| target.schema.clone());
    let explicit_identity_columns: Vec<String> = context
        .columns
        .iter()
        .filter(|mapping| {
            context
                .target_schema
                .columns
                .iter()
                .any(|column| column.name == mapping.target_column && column.is_auto_increment)
        })
        .map(|mapping| mapping.target_column.clone())
        .collect();

    // 源快照证明：打不开快照/指纹取证失败都禁止续写（§6.3）。
    let (snapshot, source_fingerprint) = {
        let snapshot = context
            .source_driver
            .begin_read_snapshot(context.source_handle)
            .await
            .map_err(|error| {
                TransferError::unsupported(format!(
                    "source driver could not open a stable read snapshot: {error}"
                ))
            })?;
        let fingerprint = fingerprint_source_rows(
            context.source_driver,
            context.source_handle,
            &select_from,
            context.source_scope,
            &keys,
            &cursor_indexes,
            &projection,
            context.source_schema,
            context.source_quote,
            chunk_size,
            row_limit,
            context.checkpoint,
            context.cancelled.as_deref(),
            offset_paging,
        )
        .await;
        match fingerprint {
            Ok(fingerprint) => (snapshot, fingerprint),
            Err(error) => {
                let rollback = context.source_driver.rollback(snapshot).await;
                return match rollback {
                    Ok(()) => Err(error),
                    Err(rollback_error) => {
                        context.checkpoint.invalidate();
                        Ok(BoundedTableOutcome {
                            result: ChunkedTableResult {
                                result: TableExecutionResult::database(
                                    &context.table.source_table,
                                    &context.table.target_table,
                                    None,
                                    prior_outcome,
                                    Some(format!(
                                        "{error}; source snapshot rollback outcome is UNKNOWN and the resume token was fenced: {rollback_error}"
                                    )),
                                ),
                                cancelled: false,
                                confirmed_rows: 0,
                                stop_later_tables_reason: Some(
                                    "not started because source snapshot cleanup was not confirmed and resume was fenced",
                                ),
                            },
                            boundaries: Vec::new(),
                            progress,
                            max_buffer_bytes: budget.max_used(),
                        })
                    }
                };
            }
        }
    };

    let mut saved = match context.checkpoint.prepare_table(
        &context.table.source_table,
        &context.table.target_table,
        &keys,
        chunk_size,
        &source_fingerprint,
    ) {
        Ok(progress) => progress,
        Err(error) => {
            return Ok(finish_resume_fence(
                context, snapshot, prior_outcome, error.to_string(), progress, budget.max_used(),
            ).await);
        }
    };

    let malformed_cursor = match saved.cursor.as_deref() {
        Some(cursor) => saved.rows_seen == 0 || cursor.len() != keys.len()
            || cursor.iter().any(|value| !cursor_value_supported(value)),
        None => saved.rows_seen != 0,
    };
    let validation = if malformed_cursor {
        Err(TransferError::validation(
            "resume cursor no longer matches the complete source primary key; return to preview",
        ))
    } else if context.checkpoint.is_invalidated()
        || saved.source_table != context.table.source_table
        || saved.target_table != context.table.target_table
        || saved.key_columns != keys
        || saved.chunk_size != chunk_size
        || saved.source_fingerprint != source_fingerprint
    {
        Err(TransferError::validation(
            "resume cursor checkpoint identity or source fingerprint changed; return to preview",
        ))
    } else if (saved.rows_seen > 0) != prior_committed
        || row_limit.is_some_and(|limit| saved.rows_seen > limit)
        || (saved.rows_seen > 0 && (offset_paging || context.job.write_mode != WriteMode::Insert))
    {
        Err(TransferError::validation(
            "resume cursor has no matching confirmed source ordinal or resumable write mode; return to preview",
        ))
    } else if let Some(cursor) = saved.cursor.as_deref() {
        verify_snapshot_cursor(
            context.source_driver, context.source_handle, &select_from, context.source_scope,
            &keys, &cursor_indexes, &projection, context.source_quote, saved.rows_seen, cursor,
        ).await
    } else {
        Ok(())
    };
    if let Err(error) = validation {
        return Ok(finish_resume_fence(
            context, snapshot, prior_outcome, error.to_string(), progress, budget.max_used(),
        ).await);
    }

    let mut rows_inserted = 0u64;
    let mut terminal_error: Option<String> = None;
    let mut stop_later_tables_reason = None;
    let mut was_cancelled = false;
    let mut target_transaction_attempted = false;
    let mut target_effect_committed = false;
    let mut truncate_applied = false;
    let mut boundaries: Vec<CommitBoundary> = Vec::new();
    let mut batch_index = 0u64;

    loop {
        if let Err(error) = context.checkpoint.renew() {
            context.checkpoint.invalidate();
            terminal_error = Some(format!(
                "resume execution lease could not be renewed; further writes are fenced: {error}"
            ));
            stop_later_tables_reason = Some(
                "not started because the resume execution lease could not be renewed and writes were fenced",
            );
            break;
        }
        if context
            .cancelled
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::SeqCst))
        {
            was_cancelled = true;
            let _ = context
                .source_driver
                .cancel_query(context.source_handle)
                .await;
            let _ = context
                .target_driver
                .cancel_query(context.target_handle)
                .await;
            break;
        }
        let Some(limit) = remaining_page_limit(chunk_size, saved.rows_seen, row_limit) else {
            break;
        };
        // 读页在字节额度内完成：读之前按行数预留额度，额度不够就缩窗重读同一
        // 游标位置，只有 1 行仍超限才明确失败。
        let source = PageSource {
            driver: context.source_driver,
            handle: context.source_handle,
            scope: context.source_scope,
            quote: context.source_quote,
            schema: context.source_schema,
            columns: context.columns,
            offset: offset_paging.then_some(saved.rows_seen),
        };
        let mut prepared = match read_page_within_budget(
            source,
            &mut budget,
            &select_from,
            &projection,
            &keys,
            saved.cursor.as_deref(),
            limit,
        )
        .await
        {
            Ok(Some(page)) => page,
            Ok(None) => {
                if let Some(statement) = truncate_sql.as_deref().filter(|_| !truncate_applied) {
                    match apply_empty_table_truncate(context, statement, &source_fingerprint).await
                    {
                        EmptyTruncateOutcome::Committed(boundary) => {
                            target_effect_committed = true;
                            boundaries.push(boundary);
                        }
                        EmptyTruncateOutcome::Cancelled {
                            transaction_started,
                        } => {
                            target_transaction_attempted |= transaction_started;
                            was_cancelled = true;
                        }
                        EmptyTruncateOutcome::Failed {
                            transaction_started,
                            reason,
                        } => {
                            target_transaction_attempted |= transaction_started;
                            terminal_error = Some(reason);
                        }
                        EmptyTruncateOutcome::Unknown(reason) => {
                            context.checkpoint.invalidate();
                            let source_close =
                                rollback_source_snapshot(context.source_driver, snapshot).await;
                            return Ok(BoundedTableOutcome {
                                result: ChunkedTableResult {
                                    result: TableExecutionResult::database(
                                        &context.table.source_table,
                                        &context.table.target_table,
                                        None,
                                        TableExecutionOutcome::Unknown,
                                        Some(format!("{reason}{source_close}")),
                                    ),
                                    cancelled: false,
                                    confirmed_rows: rows_inserted,
                                    stop_later_tables_reason: Some(
                                        "not started because the target truncate outcome is unknown",
                                    ),
                                },
                                boundaries,
                                progress,
                                max_buffer_bytes: budget.max_used(),
                            });
                        }
                    }
                }
                break;
            }
            Err(error) => {
                terminal_error = Some(error.to_string());
                break;
            }
        };
        let page_len = prepared.rows.len();
        let page_requested = prepared.requested_rows as usize;
        let converted_bytes = prepared.converted_bytes;
        progress.read = Counter::new(progress.read.get().saturating_add(page_len as u64));
        progress.converted = Counter::new(
            progress
                .converted
                .get()
                .saturating_add(prepared.projected.len() as u64),
        );

        let mut next_cursor = Vec::with_capacity(keys.len());
        for index in &cursor_indexes {
            let value = prepared
                .rows
                .last()
                .and_then(|row| row.get(*index))
                .cloned()
                .flatten();
            let Some(value) = value else {
                terminal_error = Some("source primary-key cursor contains NULL".into());
                break;
            };
            if !offset_paging
                && !crate::migration::data_transfer::resume::fingerprint::cursor_value_supported(
                    &value,
                )
            {
                terminal_error =
                    Some("source primary-key cursor has an unsupported decoded value type".into());
                break;
            }
            next_cursor.push(value);
        }
        if terminal_error.is_some() {
            // 游标没取到，这一页不会写：解码行与转换副本一次性还账。
            budget.release(prepared.page_bytes + converted_bytes);
            break;
        }
        // 游标已取走，解码行不再需要：只剩转换副本与待发送参数留在账上。
        prepared.release_source_rows(&mut budget);
        let projected = prepared.projected;

        if context
            .cancelled
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::SeqCst))
        {
            was_cancelled = true;
            let _ = context
                .source_driver
                .cancel_query(context.source_handle)
                .await;
            let _ = context
                .target_driver
                .cancel_query(context.target_handle)
                .await;
            break;
        }

        let (sql, params) = match crate::migration::data_transfer::writer::bound_insert_batch(
            context.target_driver,
            &context.table.source_table,
            context.target_table_ref,
            context.columns,
            context.target_schema,
            &projected,
            context.formatter,
        ) {
            Ok(statement) => statement,
            Err(error) => {
                terminal_error = Some(error.to_string());
                break;
            }
        };
        // 待发送参数计入缓冲账；参数装不进剩余额度就明确失败，不扩张缓冲。
        let param_bytes: usize = params.iter().map(|p| value_bytes(Some(p))).sum();
        if !budget.try_account(param_bytes) {
            terminal_error = Some(format!(
                "one batch needs {param_bytes} more bytes of pipeline buffer, over the {} byte bound; lower the batch size",
                budget.capacity()
            ));
            break;
        }
        progress.attempted = Counter::new(
            progress
                .attempted
                .get()
                .saturating_add(projected.len() as u64),
        );

        let tx = match context
            .target_driver
            .begin_transaction(context.target_handle)
            .await
        {
            Ok(tx) => tx,
            Err(error) => {
                terminal_error = Some(format!("cannot start target chunk transaction: {error}"));
                break;
            }
        };
        target_transaction_attempted = true;
        if let Some(write_started) = context.write_started {
            write_started.store(true, Ordering::SeqCst);
        }
        let truncate_this_batch = truncate_sql.is_some() && !truncate_applied;
        let (write_result, dispatched_rows) =
            if let Some(statement) = truncate_sql.as_ref().filter(|_| truncate_this_batch) {
                match context
                    .target_driver
                    .execute(context.target_handle, statement)
                    .await
                {
                    Ok(_) => (
                        context
                            .target_driver
                            .execute_with_params(context.target_handle, &sql, &params)
                            .await,
                        projected.len() as u64,
                    ),
                    Err(error) => (Err(error), 0),
                }
            } else {
                (
                    context
                        .target_driver
                        .execute_with_params(context.target_handle, &sql, &params)
                        .await,
                    projected.len() as u64,
                )
            };
        match write_result {
            Err(error) => {
                terminal_error = Some(format!("target chunk write failed: {error}"));
                if let Err(rollback_error) = context.target_driver.rollback(tx).await {
                    budget.release(converted_bytes + param_bytes);
                    return Ok(finish_unknown_target(
                        context,
                        snapshot,
                        format!(
                            "{}; target rollback outcome is UNKNOWN: {rollback_error}",
                            terminal_error
                                .as_deref()
                                .unwrap_or("target chunk write failed")
                        ),
                        rows_inserted,
                        boundaries,
                        progress,
                        dispatched_rows,
                        budget.max_used(),
                    )
                    .await);
                }
                budget.release(converted_bytes + param_bytes);
                break;
            }
            Ok(affected) => {
                if context
                    .cancelled
                    .as_ref()
                    .is_some_and(|flag| flag.load(Ordering::SeqCst))
                {
                    was_cancelled = true;
                    let _ = context
                        .source_driver
                        .cancel_query(context.source_handle)
                        .await;
                    if let Err(rollback_error) = context.target_driver.rollback(tx).await {
                        budget.release(converted_bytes + param_bytes);
                        return Ok(finish_unknown_target(
                            context,
                            snapshot,
                            format!("target rollback outcome is UNKNOWN: {rollback_error}"),
                            rows_inserted,
                            boundaries,
                            progress,
                            dispatched_rows,
                            budget.max_used(),
                        )
                        .await);
                    }
                    budget.release(converted_bytes + param_bytes);
                    break;
                }
                if !explicit_identity_columns.is_empty() {
                    if let Err(error) = context
                        .target_driver
                        .advance_transfer_identity_sequences(
                            context.target_handle,
                            identity_schema.as_deref(),
                            &context.table.target_table,
                            &explicit_identity_columns,
                        )
                        .await
                    {
                        let reason =
                            format!("cannot safely synchronize generated identity values: {error}");
                        if let Err(rollback_error) = context.target_driver.rollback(tx).await {
                            budget.release(converted_bytes + param_bytes);
                            return Ok(finish_unknown_target(
                                context,
                                snapshot,
                                format!("{reason}; target rollback outcome is UNKNOWN: {rollback_error}"),
                                rows_inserted,
                                boundaries,
                                progress,
                                dispatched_rows,
                                budget.max_used(),
                            ).await);
                        }
                        terminal_error = Some(reason);
                        budget.release(converted_bytes + param_bytes);
                        break;
                    }
                }
                #[cfg(test)]
                let commit_result = super::tests::commit_with_test_ack_loss(
                    context.target_driver, tx, &context.table.target_table, batch_index,
                ).await;
                #[cfg(not(test))]
                let commit_result = context.target_driver.commit(tx).await;
                if let Err(error) = commit_result {
                    budget.release(converted_bytes + param_bytes);
                    return Ok(finish_unknown_target(
                        context,
                        snapshot,
                        format!("target chunk commit outcome is UNKNOWN: {error}"),
                        rows_inserted,
                        boundaries,
                        progress,
                        dispatched_rows,
                        budget.max_used(),
                    )
                    .await);
                }

                // 提交确认 → 版本化边界 + checkpoint advance。
                rows_inserted = rows_inserted.saturating_add(affected);
                if truncate_this_batch {
                    truncate_applied = true;
                    target_effect_committed = true;
                }
                progress.committed =
                    Counter::new(progress.committed.get().saturating_add(affected));
                boundaries.push(commit_boundary(
                    context.clock,
                    "data",
                    &format!("{}#b{}", context.table.source_table, batch_index),
                    &payload_digest(&params, truncate_this_batch),
                    affected,
                    "target-commit-ack",
                    &format!("sha256:{source_fingerprint}"),
                    None,
                ));
                batch_index += 1;
                let next_rows_seen = saved.rows_seen.saturating_add(page_len as u64);
                if let Err(error) = context.checkpoint.advance_table(
                    &context.table.source_table,
                    next_cursor.clone(),
                    next_rows_seen,
                ) {
                    context.checkpoint.invalidate();
                    budget.release(converted_bytes + param_bytes);
                    let source_close =
                        rollback_source_snapshot(context.source_driver, snapshot).await;
                    let confirmed_rows = rows_inserted;
                    let scope_finished = page_len < page_requested
                        || row_limit.is_some_and(|total_limit| next_rows_seen >= total_limit);
                    let outcome = if scope_finished {
                        TableExecutionOutcome::Committed
                    } else {
                        TableExecutionOutcome::PartiallyApplied
                    };
                    return Ok(BoundedTableOutcome {
                        result: ChunkedTableResult {
                            result: TableExecutionResult::database(
                                &context.table.source_table,
                                &context.table.target_table,
                                Some(confirmed_rows),
                                outcome,
                                Some(format!(
                                    "target chunk committed but checkpoint advancement failed; replay is fenced: {error}"
                                ) + &source_close),
                            ),
                            cancelled: false,
                            confirmed_rows,
                            stop_later_tables_reason: Some(
                                "not started because checkpoint advancement failed after a confirmed target commit; resume was fenced",
                            ),
                        },
                        boundaries,
                        progress,
                        max_buffer_bytes: budget.max_used(),
                    });
                }
                // 提交后释放该批账；在途未提交批期间字节持续占用（背压）。
                budget.release(converted_bytes + param_bytes);
                saved.cursor = Some(next_cursor);
                saved.rows_seen = next_rows_seen;
            }
        }
        if terminal_error.is_some() || was_cancelled {
            break;
        }
    }

    let source_snapshot_result = if terminal_error.is_some() || was_cancelled {
        context.source_driver.rollback(snapshot).await
    } else {
        context.source_driver.commit(snapshot).await
    };
    if let Err(error) = source_snapshot_result {
        context.checkpoint.invalidate();
        let has_committed_chunks = saved.rows_seen > 0 || target_effect_committed;
        let outcome = if has_committed_chunks {
            if terminal_error.is_some() || was_cancelled {
                TableExecutionOutcome::PartiallyApplied
            } else {
                TableExecutionOutcome::Committed
            }
        } else if target_transaction_attempted {
            TableExecutionOutcome::RolledBack
        } else {
            TableExecutionOutcome::NotStarted
        };
        return Ok(BoundedTableOutcome {
            result: ChunkedTableResult {
                result: TableExecutionResult::database(
                    &context.table.source_table,
                    &context.table.target_table,
                    Some(rows_inserted),
                    outcome,
                    Some(format!(
                        "source snapshot close outcome is UNKNOWN; target chunk outcomes remain confirmed and resume is fenced: {error}"
                    )),
                ),
                cancelled: was_cancelled,
                confirmed_rows: rows_inserted,
                stop_later_tables_reason: Some(
                    "not started because source snapshot cleanup was not confirmed and resume was fenced",
                ),
            },
            boundaries,
            progress,
            max_buffer_bytes: budget.max_used(),
        });
    }

    if offset_paging && (terminal_error.is_some() || was_cancelled) {
        // Offsets are scoped to this snapshot, never a cross-run resume cursor.
        context.checkpoint.invalidate();
    }
    let has_committed_chunks = saved.rows_seen > 0 || target_effect_committed;
    let outcome = if terminal_error.is_some() || was_cancelled {
        if has_committed_chunks {
            TableExecutionOutcome::PartiallyApplied
        } else if target_transaction_attempted {
            TableExecutionOutcome::RolledBack
        } else {
            TableExecutionOutcome::NotStarted
        }
    } else {
        TableExecutionOutcome::Committed
    };
    Ok(BoundedTableOutcome {
        result: ChunkedTableResult {
            result: TableExecutionResult::database(
                &context.table.source_table,
                &context.table.target_table,
                Some(rows_inserted),
                outcome,
                terminal_error,
            ),
            cancelled: was_cancelled,
            confirmed_rows: rows_inserted,
            stop_later_tables_reason,
        },
        boundaries,
        progress,
        max_buffer_bytes: budget.max_used(),
    })
}

async fn finish_resume_fence(
    context: &mut BoundedPipelineContext<'_>,
    snapshot: TransactionHandle,
    prior_outcome: TableExecutionOutcome,
    reason: String,
    progress: JobProgress,
    max_buffer_bytes: usize,
) -> BoundedTableOutcome {
    context.checkpoint.invalidate();
    let (rows_inserted, error) = match context.source_driver.rollback(snapshot).await {
        Ok(()) => (Some(0), reason),
        Err(error) => (
            None,
            format!("{reason}; source snapshot rollback outcome is UNKNOWN and the resume token was fenced: {error}"),
        ),
    };
    BoundedTableOutcome {
        result: ChunkedTableResult {
            result: TableExecutionResult::database(
                &context.table.source_table,
                &context.table.target_table,
                rows_inserted,
                prior_outcome,
                Some(error),
            ),
            cancelled: false,
            confirmed_rows: 0,
            stop_later_tables_reason: Some(
                "not started because resume cursor could not be verified and the resume token was fenced",
            ),
        },
        boundaries: Vec::new(),
        progress,
        max_buffer_bytes,
    }
}

async fn finish_unknown_target(
    context: &mut BoundedPipelineContext<'_>,
    snapshot: TransactionHandle,
    reason: String,
    confirmed_rows: u64,
    boundaries: Vec<CommitBoundary>,
    mut progress: JobProgress,
    dispatched_rows: u64,
    max_buffer_bytes: usize,
) -> BoundedTableOutcome {
    progress.unknown = Counter::new(progress.unknown.get().saturating_add(dispatched_rows));
    context.checkpoint.invalidate();
    let source_close = rollback_source_snapshot(context.source_driver, snapshot).await;
    BoundedTableOutcome {
        result: ChunkedTableResult {
            result: TableExecutionResult::database(
                &context.table.source_table,
                &context.table.target_table,
                None,
                TableExecutionOutcome::Unknown,
                Some(reason + &source_close),
            ),
            cancelled: false,
            confirmed_rows,
            stop_later_tables_reason: None,
        },
        boundaries,
        progress,
        max_buffer_bytes,
    }
}

async fn rollback_source_snapshot(
    driver: &dyn DatabaseDriver,
    snapshot: TransactionHandle,
) -> String {
    match driver.rollback(snapshot).await {
        Ok(()) => String::new(),
        Err(error) => format!("; source snapshot rollback outcome is UNKNOWN: {error}"),
    }
}
