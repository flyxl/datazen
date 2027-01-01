//! Dedicated execute path: transaction + parameterized SQL. Not `execute_query`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use datazen_driver_api::Value;
use serde::{Deserialize, Serialize};

use super::error::DataSyncError;
use super::model::{ChangeOperation, ConflictPolicy};
use super::sql::{IdentityInsertTarget, SqlStatement};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncConflict {
    pub table: String,
    pub operation: ChangeOperation,
    pub row_key: Vec<Value>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionResult {
    pub applied: usize,
    pub rolled_back: bool,
    /// Explains a confirmed rollback. A missing reason means execution
    /// committed successfully or returned an error with an unknown outcome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rollback_reason: Option<String>,
    /// Total rows reported by the database for successful statements.
    /// Defaults during deserialization so older persisted responses remain valid.
    #[serde(default)]
    pub affected_rows: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub skipped: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<SyncConflict>,
}

fn is_zero(value: &usize) -> bool {
    *value == 0
}

/// What the Data Sync executor can prove about this run. Unknown means that
/// the transaction may have committed, but the application did not receive a
/// confirmed commit or rollback response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionOutcome {
    NotStarted,
    Committed,
    PartiallyApplied,
    RolledBack,
    Unknown,
}

/// IPC response that keeps the legacy result fields flat while adding an
/// explicit, evidence-based outcome. Preflight errors are returned as
/// `not_started` so callers do not incorrectly fence a run as unknown.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSyncExecutionResponse {
    #[serde(flatten)]
    pub result: ExecutionResult,
    pub outcome: ExecutionOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl DataSyncExecutionResponse {
    pub fn from_result(result: ExecutionResult) -> Self {
        let outcome = if result.rolled_back {
            ExecutionOutcome::RolledBack
        } else {
            ExecutionOutcome::Committed
        };
        Self {
            result,
            outcome,
            error: None,
        }
    }

    pub fn partially_applied(committed: u64) -> Self {
        Self {
            result: ExecutionResult {
                applied: committed as usize,
                affected_rows: committed,
                rolled_back: false,
                rollback_reason: None,
                skipped: 0,
                conflicts: Vec::new(),
            },
            outcome: ExecutionOutcome::PartiallyApplied,
            error: Some("Some batches committed before execution stopped. Compare current data before continuing.".into()),
        }
    }

    pub fn failed_before_start(_error: impl Into<String>) -> Self {
        Self {
            result: ExecutionResult {
                applied: 0,
                rolled_back: false,
                rollback_reason: None,
                affected_rows: 0,
                skipped: 0,
                conflicts: Vec::new(),
            },
            outcome: ExecutionOutcome::NotStarted,
            // Raw driver errors can include connection URIs, filesystem paths,
            // SQL fragments, and filter values. This field crosses IPC inside
            // an Ok payload, so keep it intentionally generic.
            error: Some(
                "Execution did not start. Check the plan and endpoint context, then compare again."
                    .into(),
            ),
        }
    }

    pub fn unknown(_error: impl Into<String>) -> Self {
        Self {
            result: ExecutionResult {
                applied: 0,
                rolled_back: false,
                rollback_reason: None,
                affected_rows: 0,
                skipped: 0,
                conflicts: Vec::new(),
            },
            outcome: ExecutionOutcome::Unknown,
            error: Some("Commit or rollback could not be confirmed. Compare current data before continuing.".into()),
        }
    }
}

#[async_trait]
pub trait StatementExecutor: Send {
    fn is_read_only(&self) -> bool;
    async fn begin(&mut self) -> Result<(), DataSyncError>;
    async fn execute(&mut self, sql: &str, params: &[Value]) -> Result<u64, DataSyncError>;
    async fn set_identity_insert(
        &mut self,
        _target: &IdentityInsertTarget,
        _enabled: bool,
    ) -> Result<(), DataSyncError> {
        Err(DataSyncError::validation(
            "executor does not support session-scoped identity insertion",
        ))
    }
    async fn discard_connection(&mut self) -> Result<(), DataSyncError> {
        Err(DataSyncError::validation(
            "executor cannot discard a connection after identity cleanup failed",
        ))
    }
    async fn commit(&mut self) -> Result<(), DataSyncError>;
    async fn rollback(&mut self) -> Result<(), DataSyncError>;
}

#[derive(Default)]
struct IdentityInsertState {
    /// A toggle may be on after an ON attempt, even when the driver returned
    /// an error. Keep this until OFF succeeds or the connection is discarded.
    active: Option<IdentityInsertTarget>,
    cleanup_error: Option<String>,
}

impl IdentityInsertState {
    async fn set_for_statement(
        &mut self,
        executor: &mut dyn StatementExecutor,
        target: Option<&IdentityInsertTarget>,
    ) -> Result<(), DataSyncError> {
        if self.active.as_ref() == target {
            return Ok(());
        }
        if let Some(current) = self.active.clone() {
            match executor.set_identity_insert(&current, false).await {
                Ok(()) => self.active = None,
                Err(error) => {
                    self.cleanup_error = Some(error.to_string());
                    return Err(error);
                }
            }
        }
        if let Some(target) = target {
            // ON may have taken effect even if its reply is lost. Record the
            // target before awaiting so every failure path attempts OFF.
            self.active = Some(target.clone());
            executor.set_identity_insert(target, true).await?;
        }
        Ok(())
    }

    async fn rollback(
        &mut self,
        executor: &mut dyn StatementExecutor,
        reason: &str,
    ) -> Result<String, DataSyncError> {
        if self.active.is_some() && self.cleanup_error.is_none() {
            if let Some(target) = self.active.clone() {
                if let Err(error) = executor.set_identity_insert(&target, false).await {
                    self.cleanup_error = Some(error.to_string());
                } else {
                    self.active = None;
                }
            }
        }

        let rollback_result = executor.rollback().await;
        let discard_result = if self.cleanup_error.is_some() {
            Some(executor.discard_connection().await)
        } else {
            None
        };

        if let Err(error) = rollback_result {
            let cleanup = self
                .cleanup_error
                .as_deref()
                .map(|message| format!("; identity insert cleanup failed: {message}"))
                .unwrap_or_default();
            let discard = discard_result
                .as_ref()
                .and_then(|result| result.as_ref().err())
                .map(|error| format!("; connection discard failed: {error}"))
                .unwrap_or_default();
            return Err(DataSyncError::outcome_unknown(format!(
                "{reason}{cleanup}; rollback failed, outcome UNKNOWN: {error}{discard}"
            )));
        }

        if let Some(Err(error)) = discard_result {
            return Err(DataSyncError::outcome_unknown(format!(
                "{reason}; identity insert cleanup failed: {}; connection discard failed, session state UNKNOWN: {error}",
                self.cleanup_error.as_deref().unwrap_or("unknown error")
            )));
        }

        Ok(match self.cleanup_error.as_deref() {
            Some(error) => format!(
                "{reason}; identity insert cleanup failed: {error}; target connection discarded after rollback"
            ),
            None => reason.to_string(),
        })
    }
}

/// Produces one bounded group of statements at a time for large sync plans.
/// A source error after execution has started is handled like a statement
/// failure: the active target transaction is rolled back.
#[async_trait]
pub trait StatementBatchSource: Send {
    async fn next_batch(&mut self) -> Result<Option<Vec<SqlStatement>>, DataSyncError>;
}

pub async fn execute_statements(
    statements: &[SqlStatement],
    executor: &mut dyn StatementExecutor,
    cancelled: Option<Arc<AtomicBool>>,
) -> Result<ExecutionResult, DataSyncError> {
    execute_statements_with_policy(statements, executor, cancelled, ConflictPolicy::Abort).await
}

pub async fn execute_statements_with_policy(
    statements: &[SqlStatement],
    executor: &mut dyn StatementExecutor,
    cancelled: Option<Arc<AtomicBool>>,
    conflict_policy: ConflictPolicy,
) -> Result<ExecutionResult, DataSyncError> {
    if statements.is_empty() {
        return Err(DataSyncError::validation(
            "change set is empty; nothing to execute",
        ));
    }
    if executor.is_read_only() {
        return Err(DataSyncError::validation(
            "target connection is read-only; Data Synchronization cannot execute",
        ));
    }
    if cancelled.as_ref().is_some_and(|c| c.load(Ordering::SeqCst)) {
        return Err(DataSyncError::not_started(
            "execute cancelled before any changes were applied",
        ));
    }

    if let Err(error) = executor.begin().await {
        return Err(DataSyncError::not_started(format!(
            "transaction could not start; no changes were applied: {error}"
        )));
    }
    let mut applied = 0usize;
    let mut affected_rows = 0u64;
    let mut skipped = 0usize;
    let mut conflicts = Vec::new();
    let mut identity_insert = IdentityInsertState::default();
    for stmt in statements {
        if cancelled.as_ref().is_some_and(|c| c.load(Ordering::SeqCst)) {
            let reason = identity_insert
                .rollback(executor, "execute cancelled; all changes were rolled back")
                .await?;
            return Ok(ExecutionResult {
                applied,
                rolled_back: true,
                rollback_reason: Some(reason),
                affected_rows,
                skipped: 0,
                conflicts: Vec::new(),
            });
        }
        if let Err(error) = identity_insert
            .set_for_statement(executor, stmt.identity_insert.as_ref())
            .await
        {
            let reason = identity_insert
                .rollback(executor, &format!("identity insert setup failed: {error}"))
                .await?;
            return Ok(ExecutionResult {
                applied,
                rolled_back: true,
                rollback_reason: Some(reason),
                affected_rows,
                skipped: 0,
                conflicts: Vec::new(),
            });
        }
        let operation = stmt.operation;
        match executor.execute(&stmt.sql, &stmt.parameters).await {
            Ok(affected) => {
                if matches!(operation, ChangeOperation::Update | ChangeOperation::Delete)
                    && affected == 0
                {
                    let message = format!(
                        "optimistic sync conflict: {} for table '{}' affected zero rows",
                        match operation {
                            ChangeOperation::Update => "UPDATE",
                            ChangeOperation::Delete => "DELETE",
                            _ => "write",
                        },
                        stmt.table
                    );
                    if conflict_policy == ConflictPolicy::Skip {
                        skipped += 1;
                        conflicts.push(SyncConflict {
                            table: stmt.table.clone(),
                            operation,
                            row_key: stmt.row_key.clone(),
                            message,
                        });
                        continue;
                    }
                    let reason = identity_insert.rollback(executor, &message).await?;
                    return Ok(ExecutionResult {
                        applied,
                        rolled_back: true,
                        rollback_reason: Some(reason),
                        affected_rows,
                        skipped: 0,
                        conflicts: vec![SyncConflict {
                            table: stmt.table.clone(),
                            operation,
                            row_key: stmt.row_key.clone(),
                            message,
                        }],
                    });
                }
                applied += 1;
                affected_rows += affected;
            }
            Err(err) => {
                let reason = format!("execution failed after {applied} statements: {err}");
                let reason = identity_insert.rollback(executor, &reason).await?;
                return Ok(ExecutionResult {
                    applied,
                    rolled_back: true,
                    rollback_reason: Some(reason),
                    affected_rows,
                    skipped: 0,
                    conflicts: Vec::new(),
                });
            }
        }
    }
    if cancelled.as_ref().is_some_and(|c| c.load(Ordering::SeqCst)) {
        let reason = identity_insert
            .rollback(executor, "execute cancelled; all changes were rolled back")
            .await?;
        return Ok(ExecutionResult {
            applied,
            rolled_back: true,
            rollback_reason: Some(reason),
            affected_rows,
            skipped: 0,
            conflicts: Vec::new(),
        });
    }
    if let Err(error) = identity_insert.set_for_statement(executor, None).await {
        let reason = identity_insert
            .rollback(
                executor,
                &format!("cannot disable identity insert before commit: {error}"),
            )
            .await?;
        return Ok(ExecutionResult {
            applied,
            rolled_back: true,
            rollback_reason: Some(reason),
            affected_rows,
            skipped: 0,
            conflicts: Vec::new(),
        });
    }
    executor.commit().await.map_err(|error| {
        DataSyncError::outcome_unknown(format!(
            "commit result could not be confirmed; outcome UNKNOWN: {error}"
        ))
    })?;
    Ok(ExecutionResult {
        applied,
        rolled_back: false,
        rollback_reason: None,
        affected_rows,
        skipped,
        conflicts,
    })
}

/// Execute a pre-generated first page and then request further statement
/// pages while keeping one transaction open for the entire plan.
///
/// The caller generates the first non-empty page before claiming the plan or
/// opening a transaction. Later page-generation failures roll back prior
/// writes from this run.
pub async fn execute_statement_batches_with_policy(
    first_batch: Vec<SqlStatement>,
    source: &mut dyn StatementBatchSource,
    executor: &mut dyn StatementExecutor,
    cancelled: Option<Arc<AtomicBool>>,
    conflict_policy: ConflictPolicy,
) -> Result<ExecutionResult, DataSyncError> {
    if first_batch.is_empty() {
        return Err(DataSyncError::validation(
            "change set is empty; nothing to execute",
        ));
    }
    if executor.is_read_only() {
        return Err(DataSyncError::validation(
            "target connection is read-only; Data Synchronization cannot execute",
        ));
    }
    if cancelled.as_ref().is_some_and(|c| c.load(Ordering::SeqCst)) {
        return Err(DataSyncError::not_started(
            "execute cancelled before any changes were applied",
        ));
    }

    if let Err(error) = executor.begin().await {
        return Err(DataSyncError::not_started(format!(
            "transaction could not start; no changes were applied: {error}"
        )));
    }

    let mut applied = 0usize;
    let mut affected_rows = 0u64;
    let mut skipped = 0usize;
    let mut conflicts = Vec::new();
    let mut identity_insert = IdentityInsertState::default();
    let mut batch = Some(first_batch);
    loop {
        let statements = match batch.take() {
            Some(statements) => statements,
            None => match source.next_batch().await {
                Ok(Some(statements)) if !statements.is_empty() => statements,
                Ok(Some(_)) => continue,
                Ok(None) => break,
                Err(error) => {
                    let reason =
                        format!("statement generation failed after {applied} statements: {error}");
                    let reason = identity_insert.rollback(executor, &reason).await?;
                    return Ok(ExecutionResult {
                        applied,
                        rolled_back: true,
                        rollback_reason: Some(reason),
                        affected_rows,
                        skipped: 0,
                        conflicts: Vec::new(),
                    });
                }
            },
        };

        for stmt in statements {
            if cancelled.as_ref().is_some_and(|c| c.load(Ordering::SeqCst)) {
                let reason = identity_insert
                    .rollback(executor, "execute cancelled; all changes were rolled back")
                    .await?;
                return Ok(ExecutionResult {
                    applied,
                    rolled_back: true,
                    rollback_reason: Some(reason),
                    affected_rows,
                    skipped: 0,
                    conflicts: Vec::new(),
                });
            }
            if let Err(error) = identity_insert
                .set_for_statement(executor, stmt.identity_insert.as_ref())
                .await
            {
                let reason = identity_insert
                    .rollback(executor, &format!("identity insert setup failed: {error}"))
                    .await?;
                return Ok(ExecutionResult {
                    applied,
                    rolled_back: true,
                    rollback_reason: Some(reason),
                    affected_rows,
                    skipped: 0,
                    conflicts: Vec::new(),
                });
            }
            let operation = stmt.operation;
            match executor.execute(&stmt.sql, &stmt.parameters).await {
                Ok(affected) => {
                    if matches!(operation, ChangeOperation::Update | ChangeOperation::Delete)
                        && affected == 0
                    {
                        let message = format!(
                            "optimistic sync conflict: {} for table '{}' affected zero rows",
                            match operation {
                                ChangeOperation::Update => "UPDATE",
                                ChangeOperation::Delete => "DELETE",
                                _ => "write",
                            },
                            stmt.table
                        );
                        if conflict_policy == ConflictPolicy::Skip {
                            skipped += 1;
                            conflicts.push(SyncConflict {
                                table: stmt.table,
                                operation,
                                row_key: stmt.row_key,
                                message,
                            });
                            continue;
                        }
                        let reason = identity_insert.rollback(executor, &message).await?;
                        return Ok(ExecutionResult {
                            applied,
                            rolled_back: true,
                            rollback_reason: Some(reason),
                            affected_rows,
                            skipped: 0,
                            conflicts: vec![SyncConflict {
                                table: stmt.table,
                                operation,
                                row_key: stmt.row_key,
                                message,
                            }],
                        });
                    }
                    applied += 1;
                    affected_rows += affected;
                }
                Err(error) => {
                    let reason = format!("execution failed after {applied} statements: {error}");
                    let reason = identity_insert.rollback(executor, &reason).await?;
                    return Ok(ExecutionResult {
                        applied,
                        rolled_back: true,
                        rollback_reason: Some(reason),
                        affected_rows,
                        skipped: 0,
                        conflicts: Vec::new(),
                    });
                }
            }
        }
    }

    if let Err(error) = identity_insert.set_for_statement(executor, None).await {
        let reason = identity_insert
            .rollback(
                executor,
                &format!("cannot disable identity insert before commit: {error}"),
            )
            .await?;
        return Ok(ExecutionResult {
            applied,
            rolled_back: true,
            rollback_reason: Some(reason),
            affected_rows,
            skipped: 0,
            conflicts: Vec::new(),
        });
    }

    if cancelled.as_ref().is_some_and(|c| c.load(Ordering::SeqCst)) {
        let reason = identity_insert
            .rollback(executor, "execute cancelled; all changes were rolled back")
            .await?;
        return Ok(ExecutionResult {
            applied,
            rolled_back: true,
            rollback_reason: Some(reason),
            affected_rows,
            skipped: 0,
            conflicts: Vec::new(),
        });
    }

    executor.commit().await.map_err(|error| {
        DataSyncError::outcome_unknown(format!(
            "commit result could not be confirmed; outcome UNKNOWN: {error}"
        ))
    })?;
    Ok(ExecutionResult {
        applied,
        rolled_back: false,
        rollback_reason: None,
        affected_rows,
        skipped,
        conflicts,
    })
}

#[derive(Default)]
pub struct RecordingExecutor {
    pub read_only: bool,
    pub fail_at: Option<usize>,
    pub zero_at: Option<usize>,
    pub fail_identity_toggle: Option<(String, bool)>,
    pub fail_discard: bool,
    pub cancel_after_execute: Option<Arc<AtomicBool>>,
    pub calls: Vec<String>,
    pub begun: bool,
}

#[async_trait]
impl StatementExecutor for RecordingExecutor {
    fn is_read_only(&self) -> bool {
        self.read_only
    }

    async fn begin(&mut self) -> Result<(), DataSyncError> {
        self.calls.push("begin".into());
        self.begun = true;
        Ok(())
    }

    async fn execute(&mut self, sql: &str, params: &[Value]) -> Result<u64, DataSyncError> {
        self.calls.push(format!("execute:{}:{}", params.len(), sql));
        let execute_index = self
            .calls
            .iter()
            .filter(|call| call.starts_with("execute:"))
            .count()
            - 1;
        if self.fail_at == Some(execute_index) {
            return Err(DataSyncError::validation("injected failure"));
        }
        if let Some(cancelled) = &self.cancel_after_execute {
            cancelled.store(true, Ordering::SeqCst);
        }
        Ok(if self.zero_at == Some(execute_index) {
            0
        } else {
            1
        })
    }

    async fn set_identity_insert(
        &mut self,
        target: &IdentityInsertTarget,
        enabled: bool,
    ) -> Result<(), DataSyncError> {
        self.calls.push(format!(
            "identity:{}:{}:{}:{}",
            if enabled { "on" } else { "off" },
            target.database,
            target.schema.as_deref().unwrap_or_default(),
            target.table
        ));
        if self
            .fail_identity_toggle
            .as_ref()
            .is_some_and(|(table, toggle)| table == &target.table && *toggle == enabled)
        {
            return Err(DataSyncError::validation(
                "injected identity toggle failure",
            ));
        }
        Ok(())
    }

    async fn discard_connection(&mut self) -> Result<(), DataSyncError> {
        self.calls.push("discard".into());
        if self.fail_discard {
            return Err(DataSyncError::validation("injected discard failure"));
        }
        Ok(())
    }

    async fn commit(&mut self) -> Result<(), DataSyncError> {
        self.calls.push("commit".into());
        self.begun = false;
        Ok(())
    }

    async fn rollback(&mut self) -> Result<(), DataSyncError> {
        self.calls.push("rollback".into());
        self.begun = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
