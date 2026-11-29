//! Host-only durable migration history projections. Nothing here starts a
//! job, writes history automatically, or is wired to the mounted Tools UI.
use datazen::history::{HistoryService, MigrationRunFilter, MigrationRunRecord};
use datazen::migration::data_transfer::{
    history_outcome::{error_history_outcome, rollback_history_outcome},
    model::{TableExecutionOutcome, TransferExecutionResult},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// Shared with the future scoped history worker, not exposed to callers yet.
#[allow(dead_code)]
pub(crate) enum Operation {
    Transfer,
    Sync,
    SchemaDiff,
}

impl Operation {
    fn key(self) -> &'static str {
        match self {
            Self::Transfer => "dataTransfer",
            Self::Sync => "dataSync",
            Self::SchemaDiff => "schemaDiff",
        }
    }
}

/// Read-only internal projection: exactly one operation and no write or job.
/// A future adapter must still project/sanitize the fields that reach the UI.
#[allow(dead_code)] // No live history trigger in this slice.
pub(crate) async fn list_first_page(
    history: &HistoryService, operation: Operation,
) -> Result<Vec<MigrationRunRecord>, String> {
    let page = history.list_migration_runs(&MigrationRunFilter {
        operation: Some(operation.key().into()),
        ..Default::default()
    }, 0, 25).await.map_err(|_| "Could not read migration run history.".to_owned())?;
    Ok(page.items.into_iter().filter(|run| run.operation == operation.key()).collect())
}

/// Immutable facts supplied by the host after a genuinely accepted run.
/// Counts in the resulting record describe selected/confirmed/failed tables,
/// not inserted rows; the existing Run UI owns its inserted-row count.
#[allow(dead_code)] // The Transfer worker will supply these later.
pub(crate) struct AcceptedTransferRun {
    pub id: String,
    pub source_connection_id: String,
    pub target_connection_id: String,
    pub started_at: chrono::DateTime<chrono::Utc>,
    pub finished_at: chrono::DateTime<chrono::Utc>,
}

#[allow(dead_code)]
pub(crate) enum TerminalTransfer<'a> {
    Observed(&'a TransferExecutionResult),
    WorkerError { write_started: bool },
}

/// Pure mapping for the one existing-table Native Transfer operation.
/// Keep unknown, rollback and cancellation separate. Worker errors never
/// expose raw provider text or imply that a target write was rolled back.
#[allow(dead_code)] // Intentionally disconnected from existing Run.
pub(crate) fn transfer_terminal_record(
    run: AcceptedTransferRun, terminal: TerminalTransfer<'_>,
) -> MigrationRunRecord {
    use TableExecutionOutcome::{Committed, NotStarted, PartiallyApplied, RolledBack, Unknown};
    let (status, outcome, rollback, committed, failed, cancelled, error) = match terminal {
        TerminalTransfer::WorkerError { write_started } => {
            if write_started {
                ("failed", "unknown", error_history_outcome(true), 0, 0, false,
                    Some("Transfer outcome could not be confirmed. Check the target before trying again."))
            } else {
                ("failed", "not_started", error_history_outcome(false), 0, 1, false,
                    Some("Transfer stopped before the write began."))
            }
        }
        TerminalTransfer::Observed(result) => {
            let status = if result.cancelled { "cancelled" } else { "failed" };
            let rollback = rollback_history_outcome(result);
            match result.tables.as_slice() {
                [table] => match table.outcome {
                    Some(Committed) if !result.cancelled && !result.partial =>
                        ("completed", "success", rollback, 1, 0, false, None),
                    Some(Committed) =>
                        (status, "committed", rollback, 1, 0, result.cancelled, None),
                    Some(RolledBack) =>
                        (status, "rolled_back", rollback, 0, 1, result.cancelled, None),
                    Some(NotStarted) =>
                        (status, "not_started", "notStarted", 0, 1, result.cancelled, None),
                    Some(PartiallyApplied) =>
                        (status, "partially_applied", rollback, 0, 1, result.cancelled, None),
                    Some(Unknown) | None =>
                        (status, "unknown", "unknown", 0, 0, result.cancelled,
                            Some("Transfer outcome could not be confirmed. Check the target before trying again.")),
                },
                _ => (status, "unknown", "unknown", 0, 0, result.cancelled,
                    Some("Transfer outcome could not be confirmed. Check the target before trying again.")),
            }
        }
    };
    MigrationRunRecord {
        id: run.id,
        operation: Operation::Transfer.key().into(),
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
    }
}

/// Narrow persisted projection for the shipped terminal Transfer writer.
/// Never return saved endpoint IDs, path-like identifiers, raw errors, or
/// another tool's rows to the frame-side adapter.
pub(crate) async fn read_native_transfer_history(
    history: &HistoryService,
) -> Result<Vec<datazen_ui_api::native_transfer::NativeTransferHistoryRow>, String> {
    use datazen_ui_api::native_transfer::NativeTransferHistoryRow;
    const INVALID: &str = "Could not read migration run history.";
    list_first_page(history, Operation::Transfer).await?.into_iter().map(|run| {
        if !uuid::Uuid::parse_str(&run.id).is_ok_and(|id| id.to_string() == run.id)
            || chrono::DateTime::parse_from_rfc3339(&run.started_at).is_err()
            || run.phase != "finished"
            || !matches!(run.status.as_str(), "completed" | "failed" | "cancelled")
            || !matches!(run.outcome.as_str(),
                "success" | "unknown" | "not_started" | "committed" | "rolled_back" | "partially_applied")
            || !matches!(run.rollback_outcome.as_str(),
                "notRequired" | "notStarted" | "rolledBack" | "unknown" | "partiallyApplied")
        {
            return Err(INVALID.to_owned());
        }
        let summary = run.error_summary.filter(|summary| matches!(summary.as_str(),
            "Transfer outcome could not be confirmed. Check the target before trying again."
                | "Transfer stopped before the write began."));
        Ok(NativeTransferHistoryRow {
            id: run.id, status: run.status, outcome: run.outcome, phase: run.phase,
            started_at: run.started_at, selected_count: run.selected_count,
            committed_count: run.committed_count, failed_count: run.failed_count,
            conflict_count: run.conflict_count, rollback_outcome: run.rollback_outcome,
            error_summary: summary,
        })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{FileMigrationRuns, FileQueryHistory};
    use datazen::history::MigrationRunRepository;
    use datazen::migration::data_transfer::model::TableExecutionResult;
    use futures_executor::block_on;
    use std::sync::Arc;

    fn accepted(id: &str) -> AcceptedTransferRun {
        let at = chrono::DateTime::parse_from_rfc3339("2026-11-29T10:00:00Z")
            .unwrap().with_timezone(&chrono::Utc);
        AcceptedTransferRun {
            id: id.into(),
            source_connection_id: "owned-source".into(),
            target_connection_id: "owned-target".into(),
            started_at: at,
            finished_at: at + chrono::Duration::seconds(1),
        }
    }

    #[test]
    fn terminal_transfer_history_preserves_confirmed_outcome_not_inferred_rollback() {
        use TableExecutionOutcome::*;
        for (typed, cancelled, status, outcome, rollback, committed, failed) in [
            (Committed, false, "completed", "success", "notRequired", 1, 0),
            (Committed, true, "cancelled", "committed", "notRequired", 1, 0),
            (RolledBack, true, "cancelled", "rolled_back", "rolledBack", 0, 1),
            (NotStarted, false, "failed", "not_started", "notStarted", 0, 1),
            (PartiallyApplied, false, "failed", "partially_applied", "partiallyApplied", 0, 1),
            (Unknown, true, "cancelled", "unknown", "unknown", 0, 0),
        ] {
            let result = TransferExecutionResult {
                tables: vec![TableExecutionResult::database(
                    "fixture-source", "fixture-target", (typed == Committed).then_some(19),
                    typed, Some("raw provider text must not be persisted".into()),
                )],
                rows_inserted: 19,
                cancelled,
                partial: typed != Committed,
                ..Default::default()
            };
            let row = transfer_terminal_record(accepted("owned-run"), TerminalTransfer::Observed(&result));
            assert_eq!(row.id, "owned-run");
            assert_eq!(row.operation, Operation::Transfer.key());
            assert_eq!(row.status, status);
            assert_eq!(row.outcome, outcome);
            assert_eq!(row.rollback_outcome, rollback);
            assert_eq!((row.selected_count, row.committed_count, row.failed_count), (1, committed, failed));
            assert_eq!(row.cancelled, cancelled);
            assert!(row.profile_id.is_none() && row.profile_revision.is_none());
            assert!(!serde_json::to_string(&row).unwrap().contains("raw provider text"));
        }
        for (write_started, outcome, rollback) in [
            (false, "not_started", "notStarted"), (true, "unknown", "unknown"),
        ] {
            let row = transfer_terminal_record(accepted("worker-error"), TerminalTransfer::WorkerError { write_started });
            assert_eq!((row.outcome.as_str(), row.rollback_outcome.as_str()), (outcome, rollback));
            assert_eq!(row.status, "failed");
            assert!(!row.cancelled);
        }
    }

    #[test]
    fn migration_history_projection_filters_one_operation_before_newest_page() {
        let dir = tempfile::tempdir().unwrap();
        let query_path = dir.path().join("query-history.json");
        let run_path = dir.path().join("migration-runs.json");
        let store = Arc::new(FileMigrationRuns::open(&run_path).unwrap());
        let service = HistoryService::new(
            Arc::new(FileQueryHistory::open(&query_path).unwrap()), store.clone(),
        );
        block_on(async {
            for i in 0..27 {
                let mut row = transfer_terminal_record(
                    accepted(&format!("transfer-{i:02}")),
                    TerminalTransfer::WorkerError { write_started: false },
                );
                row.started_at = format!("2026-11-29T10:{i:02}:00Z");
                store.save(&row).await.unwrap();
            }
            let mut decoy = transfer_terminal_record(
                accepted("sync"), TerminalTransfer::WorkerError { write_started: false },
            );
            decoy.operation = Operation::Sync.key().into();
            decoy.started_at = "2026-11-29T23:00:00+00:00".into();
            store.save(&decoy).await.unwrap();
            let before = std::fs::read(&run_path).unwrap();
            let transfer = list_first_page(&service, Operation::Transfer).await.unwrap();
            assert_eq!(transfer.len(), 25);
            assert_eq!(transfer.first().unwrap().id, "transfer-26");
            assert_eq!(transfer.last().unwrap().id, "transfer-02");
            assert_eq!(list_first_page(&service, Operation::Sync).await.unwrap(), [decoy]);
            assert!(list_first_page(&service, Operation::SchemaDiff).await.unwrap().is_empty());
            assert_eq!(std::fs::read(&run_path).unwrap(), before);
            assert!(!query_path.exists());
        });
    }
}
