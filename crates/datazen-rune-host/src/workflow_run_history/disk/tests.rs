use super::*;
use crate::workflow_run_history::FileWorkflowRunHistory;
use std::fs;

fn fixture_row(id: &str, stamp: &str) -> String {
    format!(
        r#"{{"id":"{id}","workflowId":"owned","workflowName":"Owned fixture","variables":{{}},"result":{{"success":true,"finalOutput":"","steps":[],"totalTimeMs":1}},"createdAt":"{stamp}","opaque":{{"integer":18446744073709551617,"fraction":0.12345678901234567890123456789}}}}"#
    )
}

#[test]
fn reviewed_workflow_cleanup_is_read_only_until_exact_confirm() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("workflow-run-history.json");
    let cutoff = DateTime::parse_from_rfc3339("2020-04-01T00:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let old = fixture_row("old", "2020-04-01T07:59:59+08:00");
    let equal = fixture_row("equal", "2020-04-01T08:00:00+08:00");
    let initial = format!("[{old},{equal}]");
    fs::write(&path, &initial).unwrap();
    let host = FileWorkflowRunHistory::open(&path);
    let reviewed = host.preview_retention(Some(cutoff)).unwrap();
    assert_eq!(reviewed.cutoff(), Some(cutoff));
    assert_eq!(reviewed.count(), 1);
    let before = crate::history_disk::revision(&fs::metadata(&path).unwrap());
    drop(reviewed);
    assert_eq!(fs::read_to_string(&path).unwrap(), initial);
    assert_eq!(
        crate::history_disk::revision(&fs::metadata(&path).unwrap()),
        before
    );
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);

    let review = host.preview_retention(Some(cutoff)).unwrap();
    let changed = format!("[{},{}]", old.replace("Owned fixture", "Peer edit"), equal);
    fs::write(&path, &changed).unwrap();
    assert_eq!(host.commit_retention(review).unwrap_err(), STALE);
    assert_eq!(fs::read_to_string(&path).unwrap(), changed);
    assert_eq!(
        host.get("old").unwrap().unwrap().workflow_name,
        "Owned fixture"
    );

    let review = host.preview_retention(Some(cutoff)).unwrap();
    let peer = FileWorkflowRunHistory::open(&path);
    let source: WorkflowRunRecord = serde_json::from_str(&equal).unwrap();
    let newer = peer
        .record(source.workflow_id, source.workflow_name, source.result)
        .unwrap();
    assert_eq!(host.commit_retention(review).unwrap(), 1);
    let result = fs::read_to_string(&path).unwrap();
    assert!(result.contains(&equal));
    assert!(!result.contains("Peer edit"));
    let reopened = FileWorkflowRunHistory::open(&path);
    let ids: Vec<_> = reopened
        .list()
        .unwrap()
        .into_iter()
        .map(|row| row.id)
        .collect();
    assert_eq!(ids, [newer, "equal".to_owned()]);
}

#[test]
fn reviewed_workflow_clear_rejects_replaced_root_before_creating_lock() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join("profile");
    fs::create_dir(&directory).unwrap();
    let path = directory.join("workflow-run-history.json");
    let source = format!("[{}]", fixture_row("old", "2020-04-01T00:00:00Z"));
    fs::write(&path, &source).unwrap();
    let review = preview(&path, None).unwrap();
    assert_eq!(review.count(), 1);
    assert_eq!(review.cutoff(), None);
    let old = root.path().join("previous");
    fs::rename(&directory, &old).unwrap();
    fs::create_dir(&directory).unwrap();
    fs::write(&path, &source).unwrap();
    assert_eq!(commit(&path, review).unwrap_err(), STALE);
    assert_eq!(fs::read_to_string(&path).unwrap(), source);
    assert_eq!(
        fs::read_to_string(old.join("workflow-run-history.json")).unwrap(),
        source
    );
    assert_eq!(fs::read_dir(directory).unwrap().count(), 1);
    assert_eq!(fs::read_dir(old).unwrap().count(), 1);
}

#[test]
fn actual_writers_share_latest_workflow_history_without_reencoding_survivors() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("workflow-run-history.json");
    let definitions = root.path().join("workflows.json");
    let query = root.path().join("query-history.json");
    let settings = root.path().join("settings.json");
    for sibling in [&definitions, &query, &settings] {
        fs::write(sibling, b"protected").unwrap();
    }
    let old = fixture_row("old", "2020-04-01T07:59:59+08:00");
    let equal = fixture_row("equal", "2020-04-01T08:00:00+08:00");
    fs::write(&path, format!("[{old},{equal}]")).unwrap();
    let first = FileWorkflowRunHistory::open(&path);
    let peer = FileWorkflowRunHistory::open(&path);
    let source: WorkflowRunRecord = serde_json::from_str(&equal).unwrap();
    let next = peer
        .record(source.workflow_id, source.workflow_name, source.result)
        .unwrap();
    let after_peer = fs::read_to_string(&path).unwrap();
    assert!(after_peer.contains(&equal));
    assert!(after_peer.contains(&old));
    let dir = DISK.directory(&path).unwrap().unwrap();
    let sidecar = lock(&dir, DISK.named(&path).unwrap()).unwrap();
    assert_eq!(first.clear().unwrap_err(), BUSY);
    assert_eq!(
        first.retain_before("2020-04-01T00:00:00Z").unwrap_err(),
        BUSY
    );
    assert_eq!(first.list().unwrap().len(), 2);
    drop(sidecar);
    assert_eq!(fs::read_to_string(&path).unwrap(), after_peer);
    assert!(transaction_with(
        &path,
        |rows| {
            rows.clear();
            Ok(((), true))
        },
        || Err(err(IO))
    )
    .is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), after_peer);
    assert!(!fs::read_dir(root.path()).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".workflow-history-stage-")
    }));
    assert_eq!(first.retain_before("2020-04-01T00:00:00Z").unwrap(), 1);
    let after = fs::read_to_string(&path).unwrap();
    assert!(!after.contains(&old));
    assert!(after.contains(&equal));
    let restart = FileWorkflowRunHistory::open(&path);
    let ids: Vec<_> = restart
        .list()
        .unwrap()
        .into_iter()
        .map(|row| row.id)
        .collect();
    assert_eq!(ids, [next, "equal".to_owned()]);

    // The previously stale peer clear observes and clears the latest file.
    peer.clear().unwrap();
    let empty = crate::history_disk::revision(&fs::metadata(&path).unwrap());
    peer.clear().unwrap();
    assert_eq!(
        crate::history_disk::revision(&fs::metadata(&path).unwrap()),
        empty
    );
    assert!(FileWorkflowRunHistory::open(&path)
        .list()
        .unwrap()
        .is_empty());
    for sibling in [definitions, query, settings] {
        assert_eq!(fs::read(sibling).unwrap(), b"protected");
    }
}

#[test]
fn local_clear_after_peer_clear_adopts_latest_without_replacing_file() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("workflow-run-history.json");
    let row = fixture_row("old", "2020-04-01T00:00:00Z");
    fs::write(&path, format!("[{row}]")).unwrap();
    let local = FileWorkflowRunHistory::open(&path);
    let peer = FileWorkflowRunHistory::open(&path);
    peer.clear().unwrap();
    let committed = crate::history_disk::revision(&fs::metadata(&path).unwrap());
    let bytes = fs::read(&path).unwrap();
    assert_eq!(local.list().unwrap().len(), 1);
    assert!(local.get("old").unwrap().is_some());
    local.clear().unwrap();
    assert!(local.list().unwrap().is_empty());
    assert!(local.get("old").unwrap().is_none());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(
        crate::history_disk::revision(&fs::metadata(&path).unwrap()),
        committed
    );
}

#[test]
fn oversized_workflow_history_opens_unavailable_and_refuses_all_writes() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("workflow-run-history.json");
    let file = fs::File::create(&path).unwrap();
    file.set_len(MAX_BYTES + 1).unwrap();
    let before = crate::history_disk::revision(&file.metadata().unwrap());
    let store = FileWorkflowRunHistory::open(&path);
    assert_eq!(store.list().unwrap_err(), LARGE);
    assert_eq!(store.clear().unwrap_err(), LARGE);
    assert_eq!(
        crate::history_disk::revision(&file.metadata().unwrap()),
        before
    );
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
}

#[test]
fn workflow_history_rejects_blank_input_invalid_dates_and_duplicate_ids() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("workflow-run-history.json");
    let entry = fixture_row("duplicate", "2020-04-01T00:00:00Z");
    for contents in [
        String::from(" \r\n\t"),
        format!("[{}]", fixture_row("invalid", "not-a-date")),
        format!("[{entry},{entry}]"),
    ] {
        fs::write(&path, &contents).unwrap();
        assert_eq!(read(&path).unwrap_err(), INVALID);
        assert_eq!(fs::read_to_string(&path).unwrap(), contents);
    }
}
