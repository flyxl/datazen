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
