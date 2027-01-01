use super::*;

fn temp_path(tag: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("datazen-rune-history-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("query-history.json")
}

fn entry(id: &str, sql: &str, connection: &str) -> QueryHistoryEntry {
    QueryHistoryEntry {
        id: id.into(),
        connection_id: connection.into(),
        database: "main".into(),
        schema: None,
        sql: sql.into(),
        executed_at: chrono::Utc::now(),
        execution_time_ms: 12,
        rows_affected: Some(1),
        success: true,
        error_message: None,
    }
}

#[cfg(unix)]
#[test]
fn rejected_startup_history_never_reads_as_empty_or_writes_until_restart() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("query-history.json");
    // A valid empty legacy document with JSON whitespace beyond the cap.
    let oversized = [b"[]".as_slice(), &vec![b' '; 32 * 1024 * 1024]].concat();
    for original in [oversized.as_slice(), b"[{broken".as_slice()] {
        std::fs::write(&path, original).unwrap();
        let history = FileQueryHistory::open_for_native_startup(&path);
        futures_executor::block_on(async {
            assert!(history.recent(10, None, None, None).await.is_err());
            assert!(history.page(&QueryHistoryFilter::default()).await.is_err());
            assert!(history
                .add(entry("lost", "SELECT 1", "live"))
                .await
                .is_err());
            assert!(history.delete("lost").await.is_err());
            assert!(history.purge(HistoryScope::Query, None).await.is_err());
            assert_eq!(std::fs::read(&path).unwrap(), original);
            assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);

            // A separately repaired fixture cannot silently enable stale
            // process state. Only a fresh startup may open and use it.
            std::fs::write(&path, b"[]").unwrap();
            assert!(history
                .add(entry("still-lost", "SELECT 2", "live"))
                .await
                .is_err());
            assert_eq!(std::fs::read(&path).unwrap(), b"[]");
            let reopened = FileQueryHistory::open_for_native_startup(&path);
            assert!(reopened
                .page(&QueryHistoryFilter::default())
                .await
                .unwrap()
                .entries
                .is_empty());
        });
    }
}

#[test]
fn add_then_recent_reads_the_same_entry_back() {
    let path = temp_path("round-trip");
    let history = FileQueryHistory::open(&path).unwrap();
    futures_executor::block_on(async {
        history.add(entry("q1", "SELECT 1", "live")).await.unwrap();
    });

    // Through a fresh store over the same file: persistence, and the
    // narrow read answers the same entry.
    let history = FileQueryHistory::open(&path).unwrap();
    let recent =
        futures_executor::block_on(history.recent(10, Some("live"), Some("main"), None))
            .unwrap();
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].id, "q1");
    assert_eq!(recent[0].sql, "SELECT 1");

    // The filter is a filter: another connection sees nothing.
    let other =
        futures_executor::block_on(history.recent(10, Some("other"), None, None)).unwrap();
    assert!(other.is_empty(), "the connection filter narrows");
}

#[test]
fn retention_keeps_the_newest_entries() {
    let path = temp_path("retention");
    let history = FileQueryHistory::open(&path).unwrap();
    for index in 0..(KEEP + 10) {
        let mut tail = entry("", &format!("SELECT {index}"), "live");
        tail.id = format!("q{index:05}");
        futures_executor::block_on(history.add(tail)).unwrap();
    }
    let runs = std::fs::read_to_string(&path).unwrap();
    let entries: Vec<QueryHistoryEntry> = serde_json::from_str(&runs).unwrap();
    assert_eq!(entries.len(), KEEP, "the store keeps exactly KEEP entries");
    assert_eq!(
        entries.first().unwrap().id,
        "q00010",
        "the oldest beyond KEEP dropped"
    );
    assert_eq!(
        entries.last().unwrap().id,
        format!("q{:05}", KEEP + 9),
        "the newest kept"
    );
}

#[test]
fn migration_runs_save_get_and_list() {
    let dir =
        std::env::temp_dir().join(format!("datazen-rune-history-runs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // A record in the sync domain's full wire shape — the store only
    // moves it, so the test builds it through serde.
    let run: MigrationRunRecord = serde_json::from_value(serde_json::json!({
        "id": "run-1", "operation": "data_sync", "status": "succeeded",
        "outcome": "applied", "phase": "done", "profileId": null,
        "profileRevision": null, "sourceConnectionId": "src", "targetConnectionId": "dst",
        "startedAt": "2026-01-01T00:00:00Z", "finishedAt": null,
        "selectedCount": 1, "committedCount": 1, "failedCount": 0,
        "conflictCount": 0, "cancelled": false, "rollbackOutcome": "none",
        "errorSummary": null
    }))
    .expect("the record deserializes from the wire shape");
    let store = FileMigrationRuns::open(&dir.join("runs.json")).unwrap();
    futures_executor::block_on(async {
        store.save(&run).await.unwrap();
    });
    let got = futures_executor::block_on(store.get("run-1"))
        .unwrap()
        .expect("the run is there");
    assert_eq!(got.operation, "data_sync");
    let listed =
        futures_executor::block_on(store.list(&MigrationRunFilter::default(), 0, 10)).unwrap();
    assert_eq!(listed.total, 1);
    // The connection filter narrows by either side of the run.
    let by_connection = futures_executor::block_on(store.list(
        &MigrationRunFilter {
            connection_id: Some("dst".into()),
            ..MigrationRunFilter::default()
        },
        0,
        10,
    ))
    .unwrap();
    assert_eq!(by_connection.total, 1, "the target side matches");
    let by_other = futures_executor::block_on(store.list(
        &MigrationRunFilter {
            connection_id: Some("other".into()),
            ..MigrationRunFilter::default()
        },
        0,
        10,
    ))
    .unwrap();
    assert_eq!(by_other.total, 0, "an unrelated connection matches nothing");
}

fn synthetic_migration_run(id: &str) -> MigrationRunRecord {
    let at = chrono::DateTime::parse_from_rfc3339("2026-11-29T12:00:00Z")
        .unwrap()
        .with_timezone(&chrono::Utc);
    crate::history::migration_run_support::transfer_terminal_record(
        crate::history::migration_run_support::AcceptedTransferRun {
            id: id.into(),
            source_connection_id: "owned-src".into(),
            target_connection_id: "owned-dst".into(),
            started_at: at,
            finished_at: at + chrono::Duration::seconds(1),
        },
        crate::history::migration_run_support::TerminalTransfer::WorkerError {
            write_started: false,
        },
    )
}

#[test]
fn migration_history_failed_replace_keeps_both_disk_and_reader_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("migration-runs.json");
    let store = FileMigrationRuns::open(&path).unwrap();
    let saved = synthetic_migration_run("saved");
    let uncommitted = synthetic_migration_run("must-not-appear");
    futures_executor::block_on(store.save(&saved)).unwrap();
    let before = std::fs::read(&path).unwrap();

    let err = store.replace_snapshot(&uncommitted, |staged, target| {
        assert_eq!(target, path.as_path());
        let proposed: Vec<MigrationRunRecord> =
            serde_json::from_reader(std::fs::File::open(staged.path()).unwrap()).unwrap();
        assert!(proposed.contains(&uncommitted));
        Err(std::io::ErrorKind::PermissionDenied.into())
    });
    assert!(err.is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    futures_executor::block_on(async {
        assert!(store.get(&uncommitted.id).await.unwrap().is_none());
        let reopened = FileMigrationRuns::open(&path).unwrap();
        assert_eq!(reopened.get(&saved.id).await.unwrap(), Some(saved));
    });
}

#[test]
fn database_transfer_admission_is_atomic_across_independent_openers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("migration-runs.json");
    let ready = std::sync::Barrier::new(2);
    let pending = |id: &str, connection: &str, digest: &str| {
        let mut run = synthetic_migration_run(id);
        run.status = "running".into();
        run.outcome = "pending".into();
        run.recovery_target_digest = Some(digest.into());
        run.target_connection_id = Some(connection.into());
        run.transfer_recovery_scope =
            Some(datazen::history::migration_run::TransferRecoveryScope {
                database: "app".into(),
                schema: None,
                unknown_tables: vec![(1, "records".into())],
                insert_plan: None,
                recovery_of: None,
                receipts: Vec::new(),
                not_started: Vec::new(),
                journals_all_commits: false,
                writer_epoch: None,
            });
        run
    };
    let first = pending("first", "connection-a", "same-target");
    let second = pending("second", "connection-b", "same-target");
    let save = |run: &MigrationRunRecord| {
        let store = FileMigrationRuns::open(&path).unwrap();
        ready.wait();
        futures_executor::block_on(store.save(run))
    };
    let results = std::thread::scope(|scope| {
        let child = scope.spawn(|| save(&first));
        let second_result = save(&second);
        (child.join().unwrap(), second_result)
    });
    let (winner, loser, error) = match results {
        (Ok(()), Err(error)) => (first, second, error),
        (Err(error), Ok(())) => (second, first, error),
        other => panic!("expected one admission: {other:?}"),
    };
    assert_eq!(error.message, UNCONFIRMED_TRANSFER_TARGET);
    let reopened = FileMigrationRuns::open(&path).unwrap();
    futures_executor::block_on(async {
        assert!(reopened.get(&loser.id).await.unwrap().is_none());
        let independent = pending("independent", "connection-a", "other-target");
        reopened.save(&independent).await.unwrap();
        let mut settled = winner;
        settled
            .transfer_recovery_scope
            .as_mut()
            .unwrap()
            .receipts
            .push((1, Some("receipt".into())));
        reopened.save(&settled).await.unwrap();
        assert!(
            reopened.save(&settled).await.is_err(),
            "a pending update must append evidence"
        );
        settled.outcome = "success".into();
        settled.status = "completed".into();
        reopened.save(&settled).await.unwrap();
        let mut unresolved = loser;
        unresolved
            .transfer_recovery_scope
            .as_mut()
            .unwrap()
            .writer_epoch = Some("original".into());
        reopened.save(&unresolved).await.unwrap();

        let mut retry = pending("retry", "connection-b", "same-target");
        retry.transfer_recovery_scope.as_mut().unwrap().recovery_of =
            Some(unresolved.id.clone());
        assert!(reopened.save(&retry).await.is_err());
        retry.transfer_recovery_scope.as_mut().unwrap().writer_epoch = Some("original".into());
        assert!(reopened.save(&retry).await.is_err());
        retry.transfer_recovery_scope.as_mut().unwrap().writer_epoch =
            Some("replacement".into());
        let mut competing = retry.clone();
        competing.id = "duplicate-retry".into();
        reopened.save(&retry).await.unwrap();
        let second_opener = FileMigrationRuns::open(&path).unwrap();
        assert!(second_opener.save(&competing).await.is_err());
        retry
            .transfer_recovery_scope
            .as_mut()
            .unwrap()
            .receipts
            .push((1, Some("retry-receipt".into())));
        reopened.save(&retry).await.unwrap();
        retry.outcome = "success".into();
        reopened.save(&retry).await.unwrap();
        assert!(second_opener.save(&competing).await.is_err());
        assert_eq!(
            second_opener.get(&unresolved.id).await.unwrap(),
            Some(unresolved)
        );
        second_opener
            .save(&pending("fresh", "connection-b", "same-target"))
            .await
            .unwrap();
    });
}

#[test]
fn migration_history_independent_openers_do_not_drop_rows_or_duplicate_an_id() {
    use std::sync::{Arc, Barrier};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("migration-runs.json");
    let first = FileMigrationRuns::open(&path).unwrap();
    let second = FileMigrationRuns::open(&path).unwrap();
    assert!(!path.exists());
    assert!(
        !path.with_added_extension("lock").exists(),
        "read-only open creates nothing"
    );
    let start = Arc::new(Barrier::new(2));
    let child_start = start.clone();
    std::thread::scope(|scope| {
        let one = scope.spawn(move || {
            child_start.wait();
            futures_executor::block_on(first.save(&synthetic_migration_run("first"))).unwrap();
        });
        let two = scope.spawn(move || {
            start.wait();
            futures_executor::block_on(second.save(&synthetic_migration_run("second")))
                .unwrap();
        });
        one.join().unwrap();
        two.join().unwrap();
    });
    let reopened = FileMigrationRuns::open(&path).unwrap();
    let mut update = synthetic_migration_run("first");
    update.error_summary = None;
    futures_executor::block_on(async {
        reopened.save(&update).await.unwrap();
        assert_eq!(reopened.get("first").await.unwrap(), Some(update));
        assert!(reopened.get("second").await.unwrap().is_some());
        assert_eq!(
            reopened
                .list(&MigrationRunFilter::default(), 0, 25)
                .await
                .unwrap()
                .total,
            2
        );
    });
}

#[test]
fn migration_history_bad_existing_json_is_an_error_not_an_empty_store() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("migration-runs.json");
    let store = FileMigrationRuns::open(&path).unwrap();
    let corrupt = b"[{broken";
    std::fs::write(&path, corrupt).unwrap();
    assert!(FileMigrationRuns::open(&path).is_err());
    futures_executor::block_on(async {
        assert!(store
            .list(&MigrationRunFilter::default(), 0, 25)
            .await
            .is_err());
        assert!(store
            .save(&synthetic_migration_run("refused"))
            .await
            .is_err());
    });
    assert_eq!(std::fs::read(&path).unwrap(), corrupt);
}
