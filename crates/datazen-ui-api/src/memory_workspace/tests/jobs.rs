use crate::{MemoryWorkspace, WorkspaceApi};

#[test]
fn an_export_needs_a_range_to_get_a_job() {
    let mut workspace = MemoryWorkspace::new();
    assert!(
        workspace.start_export("csv", "").is_err(),
        "no range, no job"
    );
    assert!(workspace.start_export("csv", "   ").is_err());
    assert!(
        workspace.start_export("exe", "customers").is_err(),
        "unknown format"
    );
    let job = workspace.start_export("csv", "customers").unwrap();
    assert_eq!(job, 1, "job ids count from one");
    let second = workspace.start_export("json", "orders").unwrap();
    assert_eq!(second, 2);
}

#[test]
fn a_progress_snapshot_advances_and_failures_show_their_error_line() {
    let mut workspace = MemoryWorkspace::new();
    let job = workspace.start_export("csv", "customers").unwrap();
    let first = workspace.job_progress(job).unwrap();
    assert_eq!(first.status, "running");
    assert_eq!(first.percent, 0);
    assert_eq!(first.log.len(), 2);
    let second = workspace.job_progress(job).unwrap();
    assert_eq!(second.percent, 50);
    let third = workspace.job_progress(job).unwrap();
    assert_eq!(third.status, "completed");
    assert_eq!(third.percent, 100);
    assert!(third.log.last() == Some(&"done".to_owned()));
    let settled = workspace.job_progress(job).unwrap();
    assert_eq!(settled, third, "a finished job stays settled");

    let broken = workspace.start_export("broken", "customers").unwrap();
    workspace.job_progress(broken).unwrap();
    workspace.job_progress(broken).unwrap();
    let failed = workspace.job_progress(broken).unwrap();
    assert_eq!(failed.status, "failed");
    assert!(
        failed.log.last() == Some(&"the port cannot write broken files".to_owned()),
        "the failure's error line is in the snapshot"
    );

    let missing = workspace.start_export("csv", "no-such-table").unwrap();
    workspace.job_progress(missing).unwrap();
    workspace.job_progress(missing).unwrap();
    let failed = workspace.job_progress(missing).unwrap();
    assert_eq!(failed.status, "failed");
    assert!(failed.log.last() == Some(&"no such table no-such-table".to_owned()));
    assert!(
        workspace.job_progress(999).is_none(),
        "an unknown job has no snapshot"
    );
}
