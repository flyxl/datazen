//! apply 阶段实现：结构指纹重验 → 选中子集核验 → 权限 → 事务作用域判定 →
//! 逐批 begin / before 重验 / execute / commit / CommitBoundary（§7、§10.1.1）。
//!
//! 终态语义：提交边界为空即整体回滚（RolledBack），有边界即部分提交
//! （PartiallyApplied）；生效范围不可判定时必须给 `Unknown`，绝不把
//! 「取消请求已送达驱动」当作「写入已回滚」的证据。

use std::sync::Arc;

use crate::execution::domain::{EffectOutcome, ExecutionErrorCode};
use crate::jobs::job::{CommitBoundary, JobProgress};
use crate::jobs::{CancelToken, JobError, StageOutcome, StageTerminal};
use crate::shared::id::{ArtifactId, Counter, ExecutionId, StageId, Timestamp};
use sha2::{Digest, Sha256};

use crate::migration::data_sync::error::DataSyncError;
use crate::migration::data_sync::gate::check_table_gate;
use crate::migration::data_sync::model::{ChangeOperation, Row, RowChange, SyncOptions};

use super::super::artifact::{
    structure_fingerprint, ChangeBlock, ChangeSetArtifact, RelationIdentity,
};
use super::super::body::ApplySpec;
use super::super::host::{DataSyncHost, EndpointSession};
use super::{op_name, stage_failed, DataSyncHandler};

/// 一次冻结批次：同 relation + operation 的块按 options.batch_size 切分；
/// batchId/payload digest 由 plan 与块集合唯一决定，重复切分不变。
struct Batch<'a> {
    first: &'a mut ChangeBlock,
    rest: Vec<&'a mut ChangeBlock>,
    batch_id: String,
    payload_digest: String,
}

fn build_batches<'a>(
    plan_id: &str,
    selection: &'a mut [ChangeBlock],
    options: &SyncOptions,
) -> Result<Vec<Batch<'a>>, DataSyncError> {
    options.validate()?;
    let mut groups: Vec<(String, ChangeOperation, Vec<&mut ChangeBlock>)> = Vec::new();
    for block in selection {
        let key = format!(
            "{}/{}/{}",
            block.relation.database,
            block.relation.schema.as_deref().unwrap_or_default(),
            block.relation.table
        );
        match groups
            .iter_mut()
            .find(|(k, op, _)| k == &key && *op == block.operation)
        {
            Some((_, _, blocks)) => blocks.push(block),
            None => groups.push((key, block.operation, vec![block])),
        }
    }
    let mut out = Vec::new();
    for (_, operation, blocks) in groups {
        let mut blocks = blocks.into_iter();
        let mut i = 0;
        while let Some(first) = blocks.next() {
            let rest: Vec<_> = blocks
                .by_ref()
                .take(options.batch_size as usize - 1)
                .collect();
            let batch_id = format!(
                "{}:{}:{}:{}",
                plan_id,
                first.relation.table,
                op_name(operation),
                i
            );
            let mut hasher = Sha256::new();
            hasher.update(batch_id.as_bytes());
            for block in std::iter::once(&first).chain(&rest) {
                if let Ok(bytes) = serde_json::to_vec(block) {
                    hasher.update(bytes);
                }
            }
            let payload_digest = format!("{:x}", hasher.finalize());
            out.push(Batch {
                first,
                rest,
                batch_id,
                payload_digest,
            });
            i += 1;
        }
    }
    Ok(out)
}

/// The accepted selection alone is mutable (the artifact remains immutable).
/// Consume its values only after the corresponding before evidence is verified.
fn take_row_parts(block: &mut ChangeBlock) -> (&RelationIdentity, &str, RowChange) {
    let row = RowChange {
        operation: block.operation,
        key: std::mem::take(&mut block.key),
        source_row: block.after.take(),
        target_row: block.before.take(),
        changed_columns: std::mem::take(&mut block.changed_columns),
        selected: true,
    };
    (&block.relation, &block.source_table, row)
}
/// apply：重验 → 子集核验 → 权限 → 事务能力证明 → 逐批 begin/verify/execute/commit/boundary。
impl DataSyncHandler {
    pub(super) async fn run_apply(&self, cancel: &CancelToken) -> Result<StageOutcome, JobError> {
        let Self::Apply {
            spec,
            host,
            source_endpoint,
            target_endpoint,
        } = self
        else {
            return Err(JobError::PlanProjectionInvalid(
                "run_apply on a prepare handler".into(),
            ));
        };
        let artifact = match host.load_artifact(&spec.plan_id).await {
            Ok(Some(a)) => a,
            Ok(None) => {
                return Ok(stage_failed(
                    host.as_ref(),
                    "apply",
                    EffectOutcome::NotStarted,
                    ExecutionErrorCode::HostRejected,
                    DataSyncError::validation(format!("plan not found: {}", spec.plan_id)),
                    Vec::new(),
                    JobProgress::default(),
                ));
            }
            Err(e) => {
                return Ok(stage_failed(
                    host.as_ref(),
                    "apply",
                    EffectOutcome::NotStarted,
                    ExecutionErrorCode::HostRejected,
                    e,
                    Vec::new(),
                    JobProgress::default(),
                ));
            }
        };
        let source_binding = source_endpoint.as_ref().unwrap_or(&artifact.source);
        let target_binding = target_endpoint.as_ref().unwrap_or(&artifact.target);
        let source = match host.open_endpoint(source_binding).await {
            Ok(s) => s,
            Err(e) => {
                return Ok(stage_failed(
                    host.as_ref(),
                    "apply",
                    EffectOutcome::NotStarted,
                    ExecutionErrorCode::HostRejected,
                    e,
                    Vec::new(),
                    JobProgress::default(),
                ));
            }
        };
        let target = match host.open_endpoint(target_binding).await {
            Ok(t) => t,
            Err(e) => {
                host.close_endpoint(source).await;
                return Ok(stage_failed(
                    host.as_ref(),
                    "apply",
                    EffectOutcome::NotStarted,
                    ExecutionErrorCode::HostRejected,
                    e,
                    Vec::new(),
                    JobProgress::default(),
                ));
            }
        };
        let result = self
            .apply_execute(spec, host, &artifact, &source, &target, cancel)
            .await;
        host.close_endpoint(source).await;
        host.close_endpoint(target).await;
        match result {
            Ok((boundaries, progress)) => Ok(StageOutcome {
                stage_id: StageId::new("apply"),
                terminal: StageTerminal::Succeeded,
                progress,
                commit_boundaries: boundaries,
                execution_ids: vec![ExecutionId::new(format!("exec-apply-{}", spec.plan_id))],
                artifact_ids: vec![ArtifactId::new(format!("changeset-{}", spec.plan_id))],
                effect_outcome: EffectOutcome::Completed,
                error_code: None,
            }),
            Err(ApplyFailure {
                terminal,
                effect,
                code,
                err,
                boundaries,
                progress,
            }) => {
                // The reason is evidence, not a log line: the host records it so
                // the IPC message can name the rejection instead of guessing.
                host.record_stage_failure("apply", err.to_string());
                Ok(StageOutcome {
                    stage_id: StageId::new("apply"),
                    terminal,
                    progress,
                    commit_boundaries: boundaries,
                    execution_ids: Vec::new(),
                    artifact_ids: vec![ArtifactId::new(format!("changeset-{}", spec.plan_id))],
                    effect_outcome: effect,
                    error_code: code.or(Some(ExecutionErrorCode::HostRejected)),
                })
            }
        }
    }

    /// apply 的写入阶段主体。
    pub(super) async fn apply_execute(
        &self,
        spec: &ApplySpec,
        host: &Arc<dyn DataSyncHost>,
        artifact: &ChangeSetArtifact,
        source: &EndpointSession,
        target: &EndpointSession,
        cancel: &CancelToken,
    ) -> Result<(Vec<CommitBoundary>, JobProgress), ApplyFailure> {
        // 1. 重验结构/PK（指纹 + 门闸）
        let pairs = host
            .mapped_table_schemas(source, target, &artifact.mappings)
            .await
            .map_err(|e| ApplyFailure::rejected(e))?;
        let current_fp = structure_fingerprint(pairs.iter().flat_map(|p| [&p.source, &p.target]));
        if current_fp != artifact.structure_fingerprint {
            return Err(ApplyFailure::rejected(DataSyncError::incompatible(
                "structure fingerprint changed — PlanStale，需要重新准备",
            )));
        }
        for pair in &pairs {
            let verdict = check_table_gate(&source.family, &pair.source, &pair.target);
            if !verdict.is_compatible() {
                return Err(ApplyFailure::rejected(DataSyncError::incompatible(
                    format!(
                        "table {}: {} — 门闸复验失败",
                        pair.source_table,
                        verdict.reason_text()
                    ),
                )));
            }
        }
        // 2. 权限
        host.check_permissions(target)
            .await
            .map_err(|e| ApplyFailure::rejected(e))?;
        // 3. 事务能力证明：无法证明批次事务支持则拒绝
        let scope = host
            .transaction_scope(target)
            .await
            .map_err(|e| ApplyFailure::rejected(e))?;
        if !scope.supports_batch_atomicity() {
            return Err(ApplyFailure::rejected(DataSyncError::incompatible(
                "target does not prove batch transaction support (NonAtomic scope)",
            )));
        }
        // 4. 选中子集核验
        let mut selection = host
            .selection(&spec.plan_id, spec.selection_revision)
            .await
            .map_err(|e| ApplyFailure::rejected(e))?;
        let subset_ok = selection.iter().all(|b| {
            artifact.blocks.iter().any(|ab| {
                ab.relation == b.relation
                    && ab.operation == b.operation
                    && crate::migration::data_sync::model::keys_equal(&ab.key, &b.key)
            })
        });
        if !subset_ok {
            return Err(ApplyFailure::rejected(DataSyncError::validation(
                "selection is not a subset of the frozen ChangeSet (客户端增加了行或改写了值)",
            )));
        }
        // 5. 固定目标 Lease 开执行器
        let mut executor = host
            .target_executor(target, cancel)
            .await
            .map_err(|e| ApplyFailure::rejected(e))?;
        let selected_rows = selection.len() as u64;
        let batches = build_batches(&spec.plan_id, &mut selection, &spec.options)
            .map_err(ApplyFailure::rejected)?;
        let mut boundaries = Vec::new();
        let mut committed_rows = 0u64;
        let mut attempted = 0u64;
        let unknown_rows = 0u64;
        let mut statements_generated = 0u64;

        for batch in batches {
            let batch_rows = (1 + batch.rest.len()) as u64;
            if cancel.is_cancelled() {
                // 提交前取消：回滚当前批（若已 begin 则未 commit 的部分由 rollback 处理）
                let _ = executor.rollback().await;
                return Err(ApplyFailure::cancelled(boundaries, committed_rows));
            }
            if let Err(e) = executor.begin().await {
                return Err(ApplyFailure::failed(
                    DataSyncError::outcome_unknown(format!("begin: {e}")),
                    boundaries,
                    committed_rows,
                    unknown_rows,
                ));
            }
            // before 证据重验
            let mut conflict: Option<String> = None;
            for block in std::iter::once(&batch.first).chain(&batch.rest) {
                match executor.read_by_key(&block.relation, &block.key).await {
                    Ok(None) if block.operation == ChangeOperation::Insert => {}
                    Ok(Some(current))
                        if block.operation != ChangeOperation::Insert
                            && option_rows_equal(&current, &block.before) => {}
                    Ok(_) => {
                        conflict = Some(format!(
                            "TargetConflictRows: target row at {:?} changed since review",
                            block.key
                        ));
                        break;
                    }
                    Err(e) if matches!(e, DataSyncError::Cancelled(_)) => {
                        return Err(cancelled_after_rollback(
                            executor.as_mut(),
                            boundaries,
                            committed_rows,
                            unknown_rows,
                            0,
                        )
                        .await);
                    }
                    Err(e) if matches!(e, DataSyncError::OutcomeUnknown(_)) => {
                        let _ = executor.discard().await;
                        return Err(ApplyFailure::unknown(
                            boundaries,
                            committed_rows,
                            batch_rows,
                        ));
                    }
                    Err(e) => {
                        return Err(failed_after_rollback(
                            executor.as_mut(),
                            e,
                            boundaries,
                            committed_rows,
                            unknown_rows,
                            0,
                        )
                        .await);
                    }
                }
            }
            if let Some(reason) = conflict {
                return Err(failed_after_rollback(
                    executor.as_mut(),
                    DataSyncError::conflict(reason),
                    boundaries,
                    committed_rows,
                    unknown_rows,
                    0,
                )
                .await);
            }
            // 生成 SQL 并执行
            let (relation, source_table, first) = take_row_parts(batch.first);
            let operation = first.operation;
            let changes = std::iter::once(first)
                .chain(batch.rest.into_iter().map(|block| take_row_parts(block).2))
                .collect();
            let statements = host
                .generate_statements(
                    relation,
                    source_table,
                    &relation.table,
                    changes,
                    &spec.options,
                )
                .await
                .map_err(ApplyFailure::rejected);
            let statements = match statements {
                Ok(s) => s,
                Err(f) => {
                    return Err(failed_after_rollback(
                        executor.as_mut(),
                        f.err,
                        f.boundaries,
                        f.progress.committed.0,
                        f.progress.unknown.0,
                        0,
                    )
                    .await);
                }
            };
            statements_generated += statements.len() as u64;
            let mut batch_conflict: Option<String> = None;
            let mut cancelled = false;
            let mut unknown = false;
            for stmt in &statements {
                attempted += 1;
                match executor.execute(stmt).await {
                    Ok(1) => {}
                    Ok(n) => {
                        batch_conflict = Some(format!(
                            "TargetConflictRows: expected 1 affected row, got {n}"
                        ));
                        break;
                    }
                    Err(e) if matches!(e, DataSyncError::Cancelled(_)) => {
                        cancelled = true;
                        break;
                    }
                    Err(e) if matches!(e, DataSyncError::OutcomeUnknown(_)) => {
                        unknown = true;
                        e_log_warn(e);
                        break;
                    }
                    Err(e) => {
                        return Err(failed_after_rollback(
                            executor.as_mut(),
                            e,
                            boundaries,
                            committed_rows,
                            unknown_rows,
                            batch_rows,
                        )
                        .await);
                    }
                }
            }
            if unknown {
                let _ = executor.discard().await;
                return Err(ApplyFailure::unknown(
                    boundaries,
                    committed_rows,
                    batch_rows,
                ));
            }
            if let Some(reason) = batch_conflict {
                return Err(failed_after_rollback(
                    executor.as_mut(),
                    DataSyncError::conflict(reason),
                    boundaries,
                    committed_rows,
                    unknown_rows,
                    batch_rows,
                )
                .await);
            }
            // Cancellation may arrive while the final write is in flight.
            // Stop before committing that batch and report an unconfirmed
            // rollback as unknown instead of claiming the changes reverted.
            if cancelled || cancel.is_cancelled() {
                if executor.rollback().await.is_err() {
                    let _ = executor.discard().await;
                    return Err(ApplyFailure::unknown(
                        boundaries,
                        committed_rows,
                        batch_rows,
                    ));
                }
                return Err(ApplyFailure::cancelled(boundaries, committed_rows));
            }
            // commit
            match executor.commit().await {
                Ok(()) => {
                    committed_rows += batch_rows;
                    let now = host.now();
                    boundaries.push(CommitBoundary {
                        stage_id: StageId::new("apply"),
                        stable_target_fingerprint: artifact.digest.clone(),
                        committed_at: Timestamp::new(now.clone()),
                        operation_id: None,
                        batch_id: Some(batch.batch_id),
                        payload_digest: Some(batch.payload_digest),
                        evidence: vec![
                            "target-batch-record".into(),
                            format!("operation={}", op_name(operation)),
                            format!("affected={}", statements.len()),
                        ],
                        verified_at: Some(Timestamp::new(now)),
                    });
                }
                Err(e) if matches!(e, DataSyncError::OutcomeUnknown(_)) => {
                    let _ = executor.discard().await;
                    return Err(ApplyFailure::unknown(
                        boundaries,
                        committed_rows,
                        batch_rows,
                    ));
                }
                Err(e) if matches!(e, DataSyncError::Cancelled(_)) => {
                    return Err(cancelled_after_rollback(
                        executor.as_mut(),
                        boundaries,
                        committed_rows,
                        unknown_rows,
                        batch_rows,
                    )
                    .await);
                }
                Err(e) => {
                    return Err(failed_after_rollback(
                        executor.as_mut(),
                        e,
                        boundaries,
                        committed_rows,
                        unknown_rows,
                        batch_rows,
                    )
                    .await);
                }
            }
        }
        let progress = JobProgress {
            read: Counter::new(selected_rows),
            converted: Counter::new(statements_generated),
            attempted: Counter::new(attempted),
            committed: Counter::new(committed_rows),
            unknown: Counter::new(unknown_rows),
        };
        Ok((boundaries, progress))
    }
}

fn option_rows_equal(current: &Row, before: &Option<Row>) -> bool {
    match before {
        Some(b) => crate::migration::data_sync::model::rows_equal(current, b),
        None => false,
    }
}

fn e_log_warn(e: DataSyncError) {
    tracing::warn!(error = %e, "data-sync executor returned unknown outcome");
}

pub(super) struct ApplyFailure {
    terminal: StageTerminal,
    effect: EffectOutcome,
    code: Option<ExecutionErrorCode>,
    err: DataSyncError,
    boundaries: Vec<CommitBoundary>,
    progress: JobProgress,
}

impl ApplyFailure {
    fn rejected(err: DataSyncError) -> Self {
        Self {
            terminal: StageTerminal::Failed,
            effect: EffectOutcome::NotStarted,
            code: Some(ExecutionErrorCode::HostRejected),
            err,
            boundaries: Vec::new(),
            progress: JobProgress::default(),
        }
    }

    fn failed(
        err: DataSyncError,
        boundaries: Vec<CommitBoundary>,
        committed_rows: u64,
        unknown_rows: u64,
    ) -> Self {
        let effect = if boundaries.is_empty() {
            EffectOutcome::RolledBack
        } else {
            EffectOutcome::PartiallyApplied
        };
        Self {
            terminal: StageTerminal::Failed,
            effect,
            code: Some(ExecutionErrorCode::SqlError),
            err,
            boundaries,
            progress: JobProgress {
                committed: Counter::new(committed_rows),
                unknown: Counter::new(unknown_rows),
                ..JobProgress::default()
            },
        }
    }

    fn unknown(boundaries: Vec<CommitBoundary>, committed_rows: u64, unknown_rows: u64) -> Self {
        Self {
            terminal: StageTerminal::Unknown,
            effect: EffectOutcome::Unknown,
            code: Some(ExecutionErrorCode::ResourceLost),
            err: DataSyncError::outcome_unknown("commit outcome unknown"),
            boundaries,
            progress: JobProgress {
                committed: Counter::new(committed_rows),
                unknown: Counter::new(unknown_rows),
                ..JobProgress::default()
            },
        }
    }

    fn cancelled(boundaries: Vec<CommitBoundary>, committed_rows: u64) -> Self {
        let effect = if boundaries.is_empty() {
            EffectOutcome::RolledBack
        } else {
            EffectOutcome::PartiallyApplied
        };
        Self {
            terminal: StageTerminal::Cancelled,
            effect,
            code: Some(ExecutionErrorCode::Cancelled),
            err: DataSyncError::cancelled("cancelled"),
            boundaries,
            progress: JobProgress {
                committed: Counter::new(committed_rows),
                ..JobProgress::default()
            },
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn failed_after_rollback(
    executor: &mut dyn super::super::host::TargetExecutor,
    error: DataSyncError,
    boundaries: Vec<CommitBoundary>,
    committed_rows: u64,
    unknown_rows: u64,
    possibly_written_rows: u64,
) -> ApplyFailure {
    if executor.rollback().await.is_ok() {
        ApplyFailure::failed(error, boundaries, committed_rows, unknown_rows)
    } else {
        let _ = executor.discard().await;
        ApplyFailure::unknown(
            boundaries,
            committed_rows,
            unknown_rows.saturating_add(possibly_written_rows),
        )
    }
}

async fn cancelled_after_rollback(
    executor: &mut dyn super::super::host::TargetExecutor,
    boundaries: Vec<CommitBoundary>,
    committed_rows: u64,
    unknown_rows: u64,
    possibly_written_rows: u64,
) -> ApplyFailure {
    if executor.rollback().await.is_ok() {
        ApplyFailure::cancelled(boundaries, committed_rows)
    } else {
        let _ = executor.discard().await;
        ApplyFailure::unknown(
            boundaries,
            committed_rows,
            unknown_rows.saturating_add(possibly_written_rows),
        )
    }
}

#[cfg(test)]
mod tests;
