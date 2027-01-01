//! Persisted run-history projections shared by the native migration tools.
use datazen::history::{HistoryService, MigrationRunFilter, MigrationRunRecord};
use datazen::migration::data_transfer::{
    history_outcome::{error_history_outcome, rollback_history_outcome},
    model::{TableExecutionOutcome, TransferExecutionResult},
};
use datazen_ui_api::native_transfer::{MigrationOperation, NativeMigrationHistoryRow};
use sha2::{Digest, Sha256};

pub(crate) const READ_ERROR: &str = "Could not read migration run history.";

async fn list_first_page(
    history: &HistoryService,
    operation: MigrationOperation,
) -> Result<Vec<MigrationRunRecord>, String> {
    let page = history
        .list_migration_runs(
            &MigrationRunFilter {
                operation: Some(operation.as_str().into()),
                ..Default::default()
            },
            0,
            25,
        )
        .await
        .map_err(|_| READ_ERROR.to_owned())?;
    Ok(page
        .items
        .into_iter()
        .filter(|run| run.operation == operation.as_str())
        .collect())
}

/// Immutable facts supplied by the host after a genuinely accepted run.
/// Counts in the resulting record describe selected/confirmed/failed tables,
/// not inserted rows; the existing Run UI owns its inserted-row count.
pub(crate) struct AcceptedTransferRun {
    pub id: String,
    pub source_connection_id: String,
    pub target_connection_id: String,
    pub started_at: chrono::DateTime<chrono::Utc>,
    pub finished_at: chrono::DateTime<chrono::Utc>,
}

pub(crate) enum TerminalTransfer<'a> {
    Observed(&'a TransferExecutionResult),
    WorkerError { write_started: bool },
}

/// Pure mapping for the one existing-table Native Transfer operation.
/// Keep unknown, rollback and cancellation separate. Worker errors never
/// expose raw provider text or imply that a target write was rolled back.
pub(crate) fn transfer_terminal_record(
    run: AcceptedTransferRun,
    terminal: TerminalTransfer<'_>,
) -> MigrationRunRecord {
    use TableExecutionOutcome::{Committed, NotStarted, PartiallyApplied, RolledBack, Unknown};
    let (status, outcome, rollback, committed, failed, cancelled, error) = match terminal {
        TerminalTransfer::WorkerError { write_started } => {
            if write_started {
                (
                    "failed",
                    "unknown",
                    error_history_outcome(true),
                    0,
                    0,
                    false,
                    Some(
                        "Transfer outcome could not be confirmed. Check the target before trying again.",
                    ),
                )
            } else {
                (
                    "failed",
                    "not_started",
                    error_history_outcome(false),
                    0,
                    1,
                    false,
                    Some("Transfer stopped before the write began."),
                )
            }
        }
        TerminalTransfer::Observed(result) => {
            let status = if result.cancelled {
                "cancelled"
            } else {
                "failed"
            };
            let rollback = rollback_history_outcome(result);
            match result.tables.as_slice() {
                [table] => match table.outcome {
                    Some(Committed) if !result.cancelled && !result.partial => {
                        ("completed", "success", rollback, 1, 0, false, None)
                    }
                    Some(Committed) => {
                        (status, "committed", rollback, 1, 0, result.cancelled, None)
                    }
                    Some(RolledBack) => (
                        status,
                        "rolled_back",
                        rollback,
                        0,
                        1,
                        result.cancelled,
                        None,
                    ),
                    Some(NotStarted) => (
                        status,
                        "not_started",
                        "notStarted",
                        0,
                        1,
                        result.cancelled,
                        None,
                    ),
                    Some(PartiallyApplied) => (
                        status,
                        "partially_applied",
                        rollback,
                        0,
                        1,
                        result.cancelled,
                        None,
                    ),
                    Some(Unknown) | None => (
                        status,
                        "unknown",
                        "unknown",
                        0,
                        0,
                        result.cancelled,
                        Some(
                            "Transfer outcome could not be confirmed. Check the target before trying again.",
                        ),
                    ),
                },
                _ => (
                    status,
                    "unknown",
                    "unknown",
                    0,
                    0,
                    result.cancelled,
                    Some(
                        "Transfer outcome could not be confirmed. Check the target before trying again.",
                    ),
                ),
            }
        }
    };
    MigrationRunRecord {
        id: run.id,
        operation: MigrationOperation::DataTransfer.as_str().into(),
        status: status.into(),
        outcome: outcome.into(),
        phase: "finished".into(),
        profile_id: None,
        profile_revision: None,
        source_connection_id: Some(run.source_connection_id),
        target_connection_id: Some(run.target_connection_id),
        started_at: run.started_at.to_rfc3339(),
        finished_at: Some(run.finished_at.to_rfc3339()),
        selected_count: 1,
        committed_count: committed,
        failed_count: failed,
        conflict_count: 0,
        cancelled,
        rollback_outcome: rollback.into(),
        error_summary: error.map(str::to_owned),
        confirmed_data_rows: Vec::new(),
        recovery_target_digest: None,
        transfer_recovery_scope: None,
    }
}

/// Expose the fields used by the history dialog. Endpoint IDs and raw provider
/// messages stay in the repository, out of the frame-side delivery.
pub(crate) async fn read_native_migration_history(
    history: &HistoryService,
    operation: MigrationOperation,
) -> Result<Vec<NativeMigrationHistoryRow>, String> {
    list_first_page(history, operation)
        .await?
        .into_iter()
        .map(to_history_row)
        .collect()
}

fn is_history_id(value: &str) -> bool {
    uuid::Uuid::parse_str(value).is_ok_and(|id| id.to_string() == value)
}

fn is_history_timestamp(value: &str) -> bool {
    chrono::DateTime::parse_from_rfc3339(value).is_ok()
}

pub(crate) fn to_history_row(run: MigrationRunRecord) -> Result<NativeMigrationHistoryRow, String> {
    if !is_history_id(&run.id)
        || !is_history_timestamp(&run.started_at)
        || !matches!(run.phase.as_str(), "execute" | "finished" | "interrupted")
        || !matches!(
            run.status.as_str(),
            "running" | "completed" | "failed" | "cancelled" | "interrupted"
        )
        || !matches!(
            run.outcome.as_str(),
            "pending"
                | "success"
                | "failed"
                | "cancelled"
                | "unknown"
                | "not_started"
                | "committed"
                | "rolled_back"
                | "partially_applied"
        )
        || !matches!(
            run.rollback_outcome.as_str(),
            "notRequired"
                | "notStarted"
                | "rolledBack"
                | "unknown"
                | "partiallyApplied"
                | "completed"
                | "partial"
        )
    {
        return Err(READ_ERROR.to_owned());
    }

    let recovery_revision =
        if run.operation == MigrationOperation::DataSync.as_str() && run.outcome == "unknown" {
            let encoded = serde_json::to_vec(&run).map_err(|_| READ_ERROR.to_owned())?;
            Some(Sha256::digest(encoded).into())
        } else {
            None
        };
    let error_summary = run.error_summary.filter(|summary| matches!(summary.as_str(),
        "Transfer outcome could not be confirmed. Check the target before trying again."
            | "Transfer stopped before the write began."
            | "Execution failed; details are available in the application log"
            | "Some batches committed before execution stopped. Compare current data before continuing."
            | "Execution did not start. Review the endpoint context and run a fresh comparison."
            | "Execution did not commit; rollback was confirmed."
            | "Commit or rollback could not be confirmed. Compare current data before continuing."
    ));
    let profile_id = run.profile_id.filter(|id| is_history_id(id));
    let profile_revision = run
        .profile_revision
        .filter(|revision| profile_id.is_some() && is_history_timestamp(revision));
    let confirmed_data_rows = if run.operation == MigrationOperation::DataTransfer.as_str()
        && run.confirmed_data_rows.len() as u64 == run.selected_count
    {
        run.confirmed_data_rows
    } else {
        Vec::new()
    };
    Ok(NativeMigrationHistoryRow {
        id: run.id,
        status: run.status,
        outcome: run.outcome,
        phase: run.phase,
        profile_id,
        profile_revision,
        started_at: run.started_at,
        selected_count: run.selected_count,
        committed_count: run.committed_count,
        failed_count: run.failed_count,
        conflict_count: run.conflict_count,
        rollback_outcome: run.rollback_outcome,
        error_summary,
        confirmed_data_rows,
        recovery_revision,
    })
}

#[cfg(test)]
mod tests;
