use super::*;
use crate::live::tests::opened_sqlite_adapter;
use datazen_driver_api::{TableInfo, TableType};
use datazen_ui_api::ports::ExportPort;

fn work(adapter: &LiveAdapter, path: &Path) -> Work {
    let session = adapter.session.lock().unwrap();
    Work {
        owner: QueuedSqlAdmission::snapshot(&session).unwrap(),
        target: session.table_targets.resolve("users").unwrap(),
        table: "users".into(),
        path: path.to_owned(),
        range: "all".into(),
        format: "csv".into(),
    }
}

#[test]
fn late_publication_refuses_a_successor_session_or_ambiguous_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = opened_sqlite_adapter(dir.path(), "live.db", true);
    let output = dir.path().join("picked.csv");
    let (_, job) = adapter.host_jobs.begin_file_job("fixture".into());
    let export = work(&adapter, &output);
    assert!(export.current(&adapter.session).is_ok());

    adapter.session.lock().unwrap().generation += 1;
    let file = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
    let staged = file.path().to_owned();
    assert_eq!(
        export.publish(&adapter.session, &job, file),
        Err(STALE.into())
    );
    assert!(!output.exists() && !staged.exists());

    let export = work(&adapter, &output);
    let other = TableInfo {
        name: "users".into(),
        schema: Some("other".into()),
        table_type: TableType::Table,
        row_count: None,
    };
    adapter
        .session
        .lock()
        .unwrap()
        .table_targets
        .remember("other", &other);
    let file = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
    let staged = file.path().to_owned();
    assert_eq!(
        export.publish(&adapter.session, &job, file),
        Err(STALE.into())
    );
    assert!(!output.exists() && !staged.exists());
}

#[test]
fn real_sqlite_read_failure_never_publishes_partial_file_or_leaves_staging() {
    let dir = tempfile::tempdir().unwrap();
    let mut adapter = opened_sqlite_adapter(dir.path(), "live.db", true);
    let source = dir.path().join("live.db");
    rusqlite::Connection::open(&source)
        .unwrap()
        .execute_batch("DROP TABLE users")
        .unwrap();
    let before = std::fs::read(source).unwrap();
    let out = tempfile::tempdir().unwrap();
    let path = out.path().join("nothing.csv");
    let id = adapter
        .start_export("users", "csv", "all", path.to_str())
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let snapshot = adapter.host_jobs.progress(id).unwrap();
        if snapshot.status != "running" {
            assert_eq!(snapshot.status, "failed", "{:?}", snapshot.log);
            assert!(snapshot
                .log
                .iter()
                .any(|line| line == "Could not export the selected table."));
            break;
        }
        assert!(std::time::Instant::now() < deadline, "export still running");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(std::fs::read_dir(out.path()).unwrap().count(), 0);
    assert_eq!(std::fs::read(dir.path().join("live.db")).unwrap(), before);
}
