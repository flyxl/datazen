use super::*;
use crate::history::FileQueryHistory;
use datazen::history::QueryHistoryRepository;
use std::fs;

fn row(id: &str, sql: &str, connection: &str, at: i64) -> QueryHistoryEntry {
    QueryHistoryEntry {
        id: id.into(),
        connection_id: connection.into(),
        database: "main".into(),
        schema: None,
        sql: sql.into(),
        executed_at: DateTime::from_timestamp(at, 0).unwrap(),
        execution_time_ms: 12,
        rows_affected: Some(1),
        success: true,
        error_message: None,
    }
}

#[test]
fn retention_preview_cancel_and_zero_never_create_a_sidecar() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("query-history.json");
    let unrelated = root.path().join("other");
    fs::write(&unrelated, b"unchanged").unwrap();
    let cutoff = DateTime::from_timestamp(2, 0).unwrap();
    let empty = preview_retention(&path, Some(cutoff)).unwrap();
    assert_eq!(empty.count(), 0);
    assert_eq!(commit_retention(&path, empty).unwrap().0, 0);
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);

    let bytes = serde_json::to_vec(&[row("old", "SELECT 1", "scope", 1)]).unwrap();
    fs::write(&path, &bytes).unwrap();
    let before = crate::history_disk::revision(&fs::metadata(&path).unwrap());
    let canceled = preview_retention(&path, Some(cutoff)).unwrap();
    assert_eq!(canceled.count(), 1);
    drop(canceled);
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
    assert!(!path.with_added_extension("lock").exists());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(
        crate::history_disk::revision(&fs::metadata(&path).unwrap()),
        before
    );
    assert_eq!(fs::read(unrelated).unwrap(), b"unchanged");
}

#[test]
fn reviewed_retention_rejects_changed_old_candidates_without_publishing() {
    for (id, sql, at) in [("old", "SELECT 1", 0), ("added-old", "SELECT 2", 1)] {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("query-history.json");
        let host = FileQueryHistory::open(&path).unwrap();
        let peer = FileQueryHistory::open(&path).unwrap();
        let cutoff = DateTime::from_timestamp(2, 0).unwrap();
        futures_executor::block_on(async {
            host.add(row("old", "SELECT 1", "scope", 1)).await.unwrap();
            let review = host.preview_query_retention(Some(cutoff)).unwrap();
            assert_eq!(review.cutoff(), Some(cutoff));
            assert_eq!(review.count(), 1);

            // Same SQL in the same scope edits the existing row and keeps
            // its ID; a different SQL adds another strictly old candidate.
            peer.add(row(id, sql, "scope", at)).await.unwrap();
            let before = fs::read(&path).unwrap();
            let exact_before = crate::history_disk::revision(&fs::metadata(&path).unwrap());
            let HistoryError { message } = host.commit_query_retention(review).unwrap_err();
            assert_eq!(message, STALE);
            assert_eq!(fs::read(&path).unwrap(), before);
            assert_eq!(
                crate::history_disk::revision(&fs::metadata(&path).unwrap()),
                exact_before
            );
            let cached = host.recent(10, None, None, None).await.unwrap();
            assert_eq!(cached.len(), 1);
            assert_eq!(
                cached[0].executed_at,
                DateTime::from_timestamp(1, 0).unwrap()
            );
            assert_eq!(read(&path).unwrap().last().unwrap().id, id);
        });
    }
}

#[test]
fn reviewed_retention_cancel_and_busy_preserve_then_fresh_review_merges_newer_only() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("query-history.json");
    let host = FileQueryHistory::open(&path).unwrap();
    let peer = FileQueryHistory::open(&path).unwrap();
    let cutoff = DateTime::from_timestamp(2, 0).unwrap();
    futures_executor::block_on(async {
        host.add(row("old", "SELECT 1", "scope", 1)).await.unwrap();
        let original = fs::read(&path).unwrap();
        let initial = crate::history_disk::revision(&fs::metadata(&path).unwrap());
        drop(host.preview_query_retention(Some(cutoff)).unwrap());
        let busy = host.preview_query_retention(Some(cutoff)).unwrap();
        let dir = DISK.directory(&path).unwrap().unwrap();
        let held = lock(&dir, DISK.named(&path).unwrap()).unwrap();
        let HistoryError { message } = host.commit_query_retention(busy).unwrap_err();
        assert_eq!(message, BUSY);
        drop(held);
        assert_eq!(fs::read(&path).unwrap(), original);
        assert_eq!(
            crate::history_disk::revision(&fs::metadata(&path).unwrap()),
            initial
        );
        let accepted = host.preview_query_retention(Some(cutoff)).unwrap();
        peer.add(row("equal", "SELECT 2", "scope", 2))
            .await
            .unwrap();
        peer.add(row("newer", "SELECT 3", "scope", 3))
            .await
            .unwrap();
        assert_eq!(host.commit_query_retention(accepted).unwrap(), 1);
        let reopened = FileQueryHistory::open(&path).unwrap();
        for history in [&host, &reopened] {
            let ids: Vec<_> = history
                .recent(10, None, None, None)
                .await
                .unwrap()
                .into_iter()
                .map(|row| row.id)
                .collect();
            assert_eq!(ids, ["equal", "newer"]);
        }
    });
}

#[test]
fn reviewed_retention_rejects_replaced_profile_even_for_identical_history_bytes() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("profile");
    fs::create_dir(&profile).unwrap();
    let path = profile.join("query-history.json");
    add(&path, row("old", "SELECT 1", "scope", 1)).unwrap();
    let before = fs::read(&path).unwrap();
    let review =
        preview_retention(&path, Some(DateTime::from_timestamp(2, 0).unwrap())).unwrap();
    let old_profile = root.path().join("old-profile");
    fs::rename(&profile, &old_profile).unwrap();
    fs::create_dir(&profile).unwrap();
    fs::write(&path, &before).unwrap();
    let sibling = profile.join("keep");
    fs::write(&sibling, b"untouched").unwrap();
    let result = commit_retention(&path, review);
    let HistoryError { message } = result.unwrap_err();
    assert_eq!(message, STALE);
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(
        fs::read(old_profile.join("query-history.json")).unwrap(),
        before
    );
    assert_eq!(fs::read(sibling).unwrap(), b"untouched");
    assert!(!path.with_added_extension("lock").exists());
    assert_eq!(fs::read_dir(profile).unwrap().count(), 2);
}

#[test]
fn exact_cutoff_preserves_equal_and_peer_order_and_opaque_bytes() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("query-history.json");
    let equal = br#"{"id":"equal","connectionId":"scope","database":"main","sql":"SELECT 1","executedAt":"1970-01-01T00:00:02Z","executionTimeMs":8,"success":true,"extension":{"amount":18446744073709551617,"raw":[0.12345678901234567890123456789]}}"#;
    let mut seed = b"[".to_vec();
    seed.extend(serde_json::to_vec(&row("old", "SELECT 0", "scope", 1)).unwrap());
    seed.extend(b",");
    seed.extend(equal);
    seed.extend(b"]");
    fs::write(&path, seed).unwrap();
    add(&path, row("peer", "SELECT 2", "other", 3)).unwrap();
    let cutoff = DateTime::from_timestamp(2, 0).unwrap();
    let (removed, kept) = purge(&path, Some(cutoff)).unwrap();
    assert_eq!(removed, 1);
    let ids: Vec<_> = kept.unwrap().into_iter().map(|e| e.id).collect();
    assert_eq!(ids, ["equal", "peer"]);
    let saved = fs::read(&path).unwrap();
    assert!(saved.windows(equal.len()).any(|bytes| bytes == equal));
    let previous = crate::history_disk::revision(&fs::metadata(&path).unwrap());
    assert_eq!(purge(&path, Some(cutoff)).unwrap().0, 0);
    assert_eq!(
        crate::history_disk::revision(&fs::metadata(&path).unwrap()),
        previous
    );
    assert_eq!(fs::read(&path).unwrap(), saved);

    let mut repeated = row("unused", " SELECT 1 ", "scope", 4);
    repeated.execution_time_ms = 20;
    add(&path, repeated).unwrap();
    let updated = fs::read_to_string(&path).unwrap();
    assert!(updated.contains(
        r#""extension":{"amount":18446744073709551617,"raw":[0.12345678901234567890123456789]}"#
    ));
    let rows = read(&path).unwrap();
    assert_eq!(rows[0].id, "peer");
    assert_eq!(rows[1].id, "equal");
    assert_eq!(rows[1].sql, "SELECT 1");
    assert_eq!(rows[1].execution_time_ms, 20);
}

#[test]
fn cooperative_writers_merge_and_busy_or_failed_commit_does_not_publish() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("query-history.json");
    let first = FileQueryHistory::open(&path).unwrap();
    let peer = FileQueryHistory::open(&path).unwrap();
    futures_executor::block_on(async {
        first
            .add(row("first", "SELECT 1", "scope", 1))
            .await
            .unwrap();
        peer.add(row("peer", "SELECT 2", "scope", 2)).await.unwrap();
        let accepted = fs::read(&path).unwrap();
        let dir = DISK.directory(&path).unwrap().unwrap();
        let held = lock(&dir, DISK.named(&path).unwrap()).unwrap();
        let HistoryError { message } = first.delete("first").await.unwrap_err();
        assert_eq!(message, BUSY);
        assert_eq!(
            first.recent(10, None, None, None).await.unwrap()[0].id,
            "first"
        );
        assert_eq!(fs::read(&path).unwrap(), accepted);
        drop(held);
        assert!(transaction_with(
            &path,
            |rows| {
                rows.clear();
                Ok(((), true))
            },
            || Err(err(IO))
        )
        .is_err());
        assert_eq!(fs::read(&path).unwrap(), accepted);
        assert!(!fs::read_dir(root.path()).unwrap().any(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".query-history-stage-")
        }));

        assert_eq!(first.delete("first").await.unwrap(), 1);
        assert_eq!(
            first.recent(10, None, None, None).await.unwrap()[0].id,
            "peer"
        );
        let restarted = FileQueryHistory::open(&path).unwrap();
        assert_eq!(
            restarted.recent(10, None, None, None).await.unwrap()[0].id,
            "peer"
        );
        let malformed = b"invalid JSON";
        fs::write(&path, malformed).unwrap();
        assert!(first.add(row("bad", "SELECT 3", "scope", 3)).await.is_err());
        assert_eq!(fs::read(&path).unwrap(), malformed);
        assert_eq!(
            first.recent(10, None, None, None).await.unwrap()[0].id,
            "peer"
        );
    });
}

#[test]
fn blank_query_history_is_empty_but_duplicate_ids_and_oversized_files_are_invalid() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("query-history.json");
    fs::write(&path, b" \r\n\t").unwrap();
    assert!(read(&path).unwrap().is_empty());

    let entry = row("same", "SELECT 1", "scope", 1);
    let raw = serde_json::to_vec(&[&entry, &entry]).unwrap();
    fs::write(&path, &raw).unwrap();
    assert_eq!(read(&path).unwrap_err().message, INVALID);
    assert_eq!(fs::read(&path).unwrap(), raw);

    File::create(&path)
        .unwrap()
        .set_len(LIMIT as u64 + 1)
        .unwrap();
    assert_eq!(read(&path).unwrap_err().message, LARGE);
}
