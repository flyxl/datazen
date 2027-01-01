use super::*;

fn seed(path: &Path, times: &[&str]) -> Vec<u8> {
    let rows: Vec<_> = times
        .iter()
        .enumerate()
        .map(|(i, time)| {
            serde_json::json!({
                "id": format!("fixture-{i}"),
                "workflowId": "retention-fixture",
                "workflowName": "Disposable retention fixture",
                "variables": {},
                "result": { "success": true, "finalOutput": "", "steps": [], "totalTimeMs": 1 },
                "createdAt": time,
            })
        })
        .collect();
    let bytes = serde_json::to_vec_pretty(&rows).unwrap();
    std::fs::write(path, &bytes).unwrap();
    bytes
}

const CUTOFF: &str = "2020-04-01T00:00:00Z";
const TIMES: &[&str] = &[
    "2020-04-01T07:59:59+08:00",
    "2020-04-01T08:00:00+08:00",
    "2020-04-01T08:00:01+08:00",
];

#[test]
fn one_day_finite_retention_is_allowed_but_less_than_one_day_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workflow-run-history.json");
    let original = seed(&path, TIMES);
    let store = FileWorkflowRunHistory::open(&path);
    let now = chrono::Utc::now();
    let one_day = now - chrono::Duration::days(1);
    let too_recent = now - chrono::Duration::hours(23);
    assert!(store.retain_before(&too_recent.to_rfc3339()).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert_eq!(
        store.retain_before(&one_day.to_rfc3339()).unwrap(),
        TIMES.len()
    );
}

#[cfg(target_os = "linux")]
#[test]
fn one_day_preview_is_read_only_and_less_than_one_day_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workflow-run-history.json");
    let original = seed(&path, TIMES);
    let store = FileWorkflowRunHistory::open(&path);
    let now = chrono::Utc::now();
    assert!(store
        .preview_retention(Some(now - chrono::Duration::hours(23)))
        .is_err());
    let reviewed = store
        .preview_retention(Some(now - chrono::Duration::days(1)))
        .unwrap();
    assert_eq!(reviewed.count(), TIMES.len());
    assert_eq!(std::fs::read(&path).unwrap(), original);
}

#[test]
fn finite_retention_keeps_the_exact_boundary_and_newer_runs_after_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workflow-run-history.json");
    seed(&path, TIMES);
    let store = FileWorkflowRunHistory::open(&path);
    assert_eq!(store.retain_before(CUTOFF).unwrap(), 1);
    for read in [store, FileWorkflowRunHistory::open(&path)] {
        let ids: Vec<_> = read.list().unwrap().into_iter().map(|row| row.id).collect();
        assert_eq!(ids, ["fixture-2", "fixture-1"]);
    }
}

#[test]
fn finite_retention_does_not_publish_failed_or_invalid_work() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workflow-run-history.json");
    let corrupt = seed(&path, &[TIMES[0], "bad timestamp"]);
    let store = FileWorkflowRunHistory::open(&path);
    assert!(store.retain_before(CUTOFF).is_err());
    assert!(store.retain_before("2100-01-01T00:00:00Z").is_err());
    assert_eq!(std::fs::read(&path).unwrap(), corrupt);

    let original = seed(&path, TIMES);
    let store = FileWorkflowRunHistory::open(&path);
    let old = dir.path().join("unchanged-history.json");
    std::fs::rename(&path, &old).unwrap();
    // A directory at the publication path makes persist fail independent
    // of process permissions. Both the old disk bytes and cache survive.
    std::fs::create_dir(&path).unwrap();
    assert!(store.retain_before(CUTOFF).is_err());
    assert_eq!(std::fs::read(&old).unwrap(), original);
    assert_eq!(store.list().unwrap().len(), 3);
    std::fs::remove_dir(&path).unwrap();
    std::fs::rename(&old, &path).unwrap();
    assert_eq!(store.retain_before(CUTOFF).unwrap(), 1);
}
