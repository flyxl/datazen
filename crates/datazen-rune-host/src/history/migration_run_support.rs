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
mod tests {
    use super::*;
    use crate::history::{FileMigrationRuns, FileQueryHistory};
    use datazen::history::MigrationRunRepository;
    use datazen::migration::data_transfer::model::TableExecutionResult;
    use futures_executor::block_on;
    use std::sync::Arc;

    fn accepted(id: &str) -> AcceptedTransferRun {
        let at = chrono::DateTime::parse_from_rfc3339("2026-11-29T10:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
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
            (
                Committed,
                false,
                "completed",
                "success",
                "notRequired",
                1,
                0,
            ),
            (
                Committed,
                true,
                "cancelled",
                "committed",
                "notRequired",
                1,
                0,
            ),
            (
                RolledBack,
                true,
                "cancelled",
                "rolled_back",
                "rolledBack",
                0,
                1,
            ),
            (
                NotStarted,
                false,
                "failed",
                "not_started",
                "notStarted",
                0,
                1,
            ),
            (
                PartiallyApplied,
                false,
                "failed",
                "partially_applied",
                "partiallyApplied",
                0,
                1,
            ),
            (Unknown, true, "cancelled", "unknown", "unknown", 0, 0),
        ] {
            let result = TransferExecutionResult {
                tables: vec![TableExecutionResult::database(
                    "fixture-source",
                    "fixture-target",
                    (typed == Committed).then_some(19),
                    typed,
                    Some("raw provider text must not be persisted".into()),
                )],
                rows_inserted: 19,
                cancelled,
                partial: typed != Committed,
                ..Default::default()
            };
            let row = transfer_terminal_record(
                accepted("owned-run"),
                TerminalTransfer::Observed(&result),
            );
            assert_eq!(row.id, "owned-run");
            assert_eq!(row.operation, MigrationOperation::DataTransfer.as_str());
            assert_eq!(row.status, status);
            assert_eq!(row.outcome, outcome);
            assert_eq!(row.rollback_outcome, rollback);
            assert_eq!(
                (row.selected_count, row.committed_count, row.failed_count),
                (1, committed, failed)
            );
            assert_eq!(row.cancelled, cancelled);
            assert!(row.profile_id.is_none() && row.profile_revision.is_none());
            assert!(!serde_json::to_string(&row)
                .unwrap()
                .contains("raw provider text"));
        }
        for (write_started, outcome, rollback) in [
            (false, "not_started", "notStarted"),
            (true, "unknown", "unknown"),
        ] {
            let row = transfer_terminal_record(
                accepted("worker-error"),
                TerminalTransfer::WorkerError { write_started },
            );
            assert_eq!(
                (row.outcome.as_str(), row.rollback_outcome.as_str()),
                (outcome, rollback)
            );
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
            Arc::new(FileQueryHistory::open(&query_path).unwrap()),
            store.clone(),
        );
        block_on(async {
            for i in 0..27 {
                let mut row = transfer_terminal_record(
                    accepted(&format!("transfer-{i:02}")),
                    TerminalTransfer::WorkerError {
                        write_started: false,
                    },
                );
                row.started_at = format!("2026-11-29T10:{i:02}:00Z");
                store.save(&row).await.unwrap();
            }
            let mut decoy = transfer_terminal_record(
                accepted("sync"),
                TerminalTransfer::WorkerError {
                    write_started: false,
                },
            );
            decoy.operation = MigrationOperation::DataSync.as_str().into();
            decoy.started_at = "2026-11-29T23:00:00+00:00".into();
            store.save(&decoy).await.unwrap();
            let before = std::fs::read(&run_path).unwrap();
            let transfer = list_first_page(&service, MigrationOperation::DataTransfer)
                .await
                .unwrap();
            assert_eq!(transfer.len(), 25);
            assert_eq!(transfer.first().unwrap().id, "transfer-26");
            assert_eq!(transfer.last().unwrap().id, "transfer-02");
            assert_eq!(
                list_first_page(&service, MigrationOperation::DataSync)
                    .await
                    .unwrap(),
                [decoy]
            );
            assert!(list_first_page(&service, MigrationOperation::SchemaDiff)
                .await
                .unwrap()
                .is_empty());
            assert_eq!(std::fs::read(&run_path).unwrap(), before);
            assert!(!query_path.exists());
        });
    }

    #[test]
    fn native_history_reads_three_persisted_operations_and_does_not_expose_provider_errors() {
        let dir = tempfile::tempdir().unwrap();
        let query_path = dir.path().join("query-history.json");
        let run_path = dir.path().join("migration-runs.json");
        let store = Arc::new(FileMigrationRuns::new(&run_path));
        let service = HistoryService::new(
            Arc::new(FileQueryHistory::open(&query_path).unwrap()),
            store.clone(),
        );
        block_on(async {
            use MigrationOperation::{DataSync, DataTransfer, SchemaDiff};
            let cases = [
                (
                    DataTransfer,
                    "failed",
                    "not_started",
                    "finished",
                    "notStarted",
                ),
                (SchemaDiff, "running", "pending", "execute", "notRequired"),
                (DataSync, "interrupted", "unknown", "interrupted", "unknown"),
            ];
            assert!(read_native_migration_history(&service, DataSync)
                .await
                .unwrap()
                .is_empty());
            assert!(!run_path.exists());
            let profile_id = uuid::Uuid::new_v4().to_string();
            let mut runs = Vec::new();
            for (operation, status, outcome, phase, rollback) in cases {
                let mut run = transfer_terminal_record(
                    accepted(&uuid::Uuid::new_v4().to_string()),
                    TerminalTransfer::WorkerError {
                        write_started: false,
                    },
                );
                run.operation = operation.as_str().into();
                run.status = status.into();
                run.outcome = outcome.into();
                run.phase = phase.into();
                run.rollback_outcome = rollback.into();
                run.profile_id = Some(profile_id.clone());
                run.profile_revision = Some(run.started_at.clone());
                run.error_summary = Some("Provider included full database path".into());
                store.save(&run).await.unwrap();
                runs.push((operation, run));
            }
            let before = std::fs::read(&run_path).unwrap();
            for (operation, run) in runs {
                let rows = read_native_migration_history(&service, operation)
                    .await
                    .unwrap();
                assert_eq!(rows.len(), 1);
                let row = &rows[0];
                assert_eq!(row.id, run.id);
                assert_eq!(row.status, run.status);
                assert_eq!(row.outcome, run.outcome);
                assert_eq!(row.phase, run.phase);
                assert_eq!(row.profile_id, run.profile_id);
                assert_eq!(row.profile_revision, run.profile_revision);
                assert_eq!(row.rollback_outcome, run.rollback_outcome);
                assert_eq!(row.error_summary, None);
            }
            assert_eq!(std::fs::read(&run_path).unwrap(), before);

            let corrupt = b"invalid historical file";
            std::fs::write(&run_path, corrupt).unwrap();
            assert_eq!(
                read_native_migration_history(&service, SchemaDiff).await,
                Err(READ_ERROR.into())
            );
            assert_eq!(std::fs::read(&run_path).unwrap(), corrupt);
            assert!(!query_path.exists());
        });
    }
}
