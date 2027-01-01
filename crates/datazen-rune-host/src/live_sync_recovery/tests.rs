use super::*;
use crate::history::{FileMigrationRuns, FileQueryHistory};
use datazen::history::MigrationRunRepository;
use futures_executor::block_on;
use std::sync::Arc;

#[test]
fn native_sync_recovery_refuses_a_changed_run_with_the_same_visible_fields() {
    let root = tempfile::tempdir().unwrap();
    let store = Arc::new(FileMigrationRuns::new(
        &root.path().join("migration-runs.json"),
    ));
    let history = HistoryService::new(
        Arc::new(FileQueryHistory::open(&root.path().join("query-history.json")).unwrap()),
        store.clone(),
    );
    let mut run = MigrationRunRecord {
        id: "d186c27d-4e8b-4691-a245-f94dcb96b076".into(),
        operation: MigrationOperation::DataSync.as_str().into(),
        status: "interrupted".into(),
        outcome: "unknown".into(),
        phase: "interrupted".into(),
        profile_id: None,
        profile_revision: None,
        source_connection_id: Some("original-source".into()),
        target_connection_id: Some("original-target".into()),
        started_at: "2026-11-29T10:00:00Z".into(),
        finished_at: None,
        selected_count: 1,
        committed_count: 0,
        failed_count: 0,
        conflict_count: 0,
        cancelled: false,
        rollback_outcome: "unknown".into(),
        error_summary: None,
        confirmed_data_rows: Vec::new(),
        recovery_target_digest: None,
        transfer_recovery_scope: None,
    };
    block_on(async {
        store.save(&run).await.unwrap();
        let selected = to_history_row(run.clone()).unwrap();
        assert_eq!(read_selected_run(&history, &selected).await.unwrap(), run);
        run.target_connection_id = Some("replacement-target".into());
        store.save(&run).await.unwrap();
        let replacement = to_history_row(run.clone()).unwrap();
        assert_ne!(replacement.recovery_revision, selected.recovery_revision);
        assert_eq!(
            replacement,
            NativeMigrationHistoryRow {
                confirmed_data_rows: Vec::new(),
                recovery_revision: replacement.recovery_revision,
                ..selected.clone()
            }
        );
        assert_eq!(
            read_selected_run(&history, &selected).await,
            Err(Error::ChangedRun)
        );
    });
}
