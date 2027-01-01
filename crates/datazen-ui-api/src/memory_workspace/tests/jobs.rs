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

#[test]
fn a_backup_stops_and_reports_stopped() {
    let mut workspace = MemoryWorkspace::new();
    assert!(workspace.start_backup().is_err(), "no session, no backup");
    workspace.connect("local").unwrap();
    let job = workspace.start_backup().unwrap();
    let first = workspace.job_progress(job).unwrap();
    assert_eq!(first.status, "running");
    assert_eq!(first.log[1], "backing up the database");

    workspace.job_progress(job).unwrap();
    workspace.stop_job(job).unwrap();
    let stopped = workspace.job_progress(job).unwrap();
    assert_eq!(stopped.status, "stopped", "a stopped job reports stopped");
    assert!(stopped.log.last() == Some(&"stopped by the user".to_owned()));
    let settled = workspace.job_progress(job).unwrap();
    assert_eq!(settled, stopped, "stopped stays settled");

    assert!(
        workspace.stop_job(job).is_err(),
        "stopping twice is refused"
    );
    assert!(workspace.stop_job(999).is_err());
}

#[test]
fn sync_endpoints_refuse_the_same_connection_twice() {
    let mut workspace = MemoryWorkspace::new();
    assert!(
        workspace.sync_endpoints("local", "local").is_err(),
        "the same end twice"
    );
    assert!(workspace.sync_endpoints("local", "missing").is_err());
    assert!(workspace.sync_endpoints("missing", "local").is_err());
    workspace.sync_endpoints("local", "replica").unwrap();

    // The replica connection sees no analytics tables.
    workspace.connect("replica").unwrap();
    let session = workspace.session().unwrap();
    assert!(session.tables.contains(&"customers".to_owned()));
    assert!(
        !session.tables.contains(&"catalog".to_owned()),
        "the replica lacks analytics"
    );
}

#[test]
fn a_sync_preview_is_a_read_only_page() {
    let mut workspace = MemoryWorkspace::new();
    let page = workspace.sync_preview("local", "customers").unwrap();
    assert_eq!(page.table, "sync preview: customers");
    assert_eq!(page.rows.len(), 40);
    assert_eq!(page.read_only.as_deref(), Some("sync preview"));
    assert!(
        workspace.sync_preview("replica", "catalog").is_err(),
        "the replica cannot preview analytics"
    );
    assert!(workspace.sync_preview("local", "missing").is_err());
}

#[test]
fn a_sync_without_selected_tables_gets_no_job() {
    let mut workspace = MemoryWorkspace::new();
    assert!(
        workspace.run_sync("local", "replica", &[]).is_err(),
        "no selection, no job"
    );
    assert!(workspace
        .run_sync("local", "local", &["customers".to_owned()])
        .is_err());
    let tables = vec!["customers".to_owned(), "orders".to_owned()];
    let job = workspace.run_sync("local", "replica", &tables).unwrap();
    let first = workspace.job_progress(job).unwrap();
    assert_eq!(first.status, "running");
    assert_eq!(first.log[1], "syncing local into replica");
    workspace.job_progress(job).unwrap();
    let done = workspace.job_progress(job).unwrap();
    assert_eq!(
        done.status, "completed",
        "a sync job finishes like the others"
    );
}

#[test]
fn the_same_object_name_is_marked_on_both_ends() {
    let workspace = MemoryWorkspace::new();
    let objects = workspace.compare_objects("local", "replica").unwrap();
    let find = |name: &str| objects.iter().find(|object| object.name == name).unwrap();
    assert!(
        find("customers").present_on_target,
        "the same name is marked present"
    );
    assert!(find("orders").present_on_target);
    assert!(
        !find("catalog").present_on_target,
        "the replica lacks analytics"
    );
    assert_eq!(objects.len(), 3);
    assert!(workspace.compare_objects("local", "missing").is_err());
    // A connection against itself: every name matches.
    let same = workspace.compare_objects("local", "local").unwrap();
    assert!(same.iter().all(|object| object.present_on_target));
}

#[test]
fn a_compare_plan_lists_missing_objects_and_can_be_empty() {
    let workspace = MemoryWorkspace::new();
    let plan = workspace.compare_plan("local", "replica").unwrap();
    assert!(
        plan.contains("CREATE TABLE catalog"),
        "the plan names the object the target lacks: {plan}"
    );
    assert!(plan.contains("-- missing on replica"));
    assert_eq!(
        workspace.compare_plan("local", "local").unwrap(),
        "",
        "the same endpoint twice: no differences, an empty plan"
    );
    assert!(workspace.compare_plan("local", "missing").is_err());
}

#[test]
fn a_failed_plan_apply_keeps_the_plan() {
    let mut workspace = MemoryWorkspace::new();
    assert!(
        workspace.run_compare_plan("").is_err(),
        "an empty plan has nothing to apply"
    );
    assert!(workspace.run_compare_plan("   ").is_err());

    let plan = workspace.compare_plan("local", "replica").unwrap();
    let job = workspace.run_compare_plan(&plan).unwrap();
    workspace.job_progress(job).unwrap();
    workspace.job_progress(job).unwrap();
    let failed = workspace.job_progress(job).unwrap();
    assert_eq!(failed.status, "failed");
    assert!(
        failed.log.last() == Some(&"the replica cannot create analytics tables".to_owned()),
        "the failure says why"
    );
    // The difference is still there: the plan survives the failure.
    assert_eq!(workspace.compare_plan("local", "replica").unwrap(), plan);

    // A plan the port can apply finishes.
    let job = workspace
        .run_compare_plan("CREATE TABLE other (...);")
        .unwrap();
    workspace.job_progress(job).unwrap();
    workspace.job_progress(job).unwrap();
    let done = workspace.job_progress(job).unwrap();
    assert_eq!(done.status, "completed");
}

#[test]
fn a_transfer_without_pairs_gets_no_job() {
    let mut workspace = MemoryWorkspace::new();
    assert!(workspace.run_transfer(&[]).is_err(), "no pairs, no job");
    let pairs = vec![("id".to_owned(), "id".to_owned())];
    let job = workspace.run_transfer(&pairs).unwrap();
    let first = workspace.job_progress(job).unwrap();
    assert_eq!(first.status, "running");
    assert_eq!(first.log[1], "transferring 1 column pairs");
    workspace.job_progress(job).unwrap();
    assert_eq!(workspace.job_progress(job).unwrap().status, "completed");
}
