use super::*;

fn running() -> FileJob {
    FileJob(
        Mutex::new(ProgressSnapshot {
            job: 1,
            status: "running".into(),
            percent: 70,
            log: vec!["read".into()],
            backup_progress: None,
        }),
        CancelToken::new(),
    )
}

fn export_stage(dir: &Path, body: &str) -> NamedTempFile {
    let mut staged = NamedTempFile::new_in(dir).unwrap();
    staged.write_all(body.as_bytes()).unwrap();
    staged
}

#[cfg(unix)]
#[test]
fn overwriting_a_picked_link_respects_its_destination_and_permissions() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source");
    std::fs::write(&source, "source identity fixture").unwrap();
    let backup_source = datazen_driver_bundle::file::identity(&source).unwrap();
    let target = dir.path().join("target");
    let link = dir.path().join("picked");
    std::fs::write(&target, "original").unwrap();
    symlink(&target, &link).unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o400)).unwrap();
    let backup = || stage_backup(&link, "saved", Some(&backup_source), false);
    assert!(backup().is_err());
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "original");

    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o640)).unwrap();
    running()
        .publish(backup().unwrap(), Some(&backup_source))
        .unwrap();
    assert!(link.is_symlink());
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "saved");
    assert_eq!(
        target.metadata().unwrap().permissions().mode() & 0o777,
        0o640
    );
}

#[test]
fn new_sqlite_backup_never_overwrites_an_entry_that_appears_before_publish() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("live.db");
    let chosen = dir.path().join("new.sql");
    std::fs::write(&source, "source file identity fixture").unwrap();
    let identity = datazen_driver_bundle::file::identity(&source).unwrap();
    let staged = stage_backup(&chosen, "dump", Some(&identity), false).unwrap();
    std::fs::write(&chosen, "an intervening file").unwrap();

    assert!(running().publish(staged, Some(&identity)).is_err());
    assert_eq!(
        std::fs::read_to_string(&chosen).unwrap(),
        "an intervening file"
    );
}

#[test]
fn existing_sqlite_backup_rechecks_aliases_before_publish() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("live.db");
    let chosen = dir.path().join("old.sql");
    std::fs::write(&source, "source file identity fixture").unwrap();
    std::fs::write(&chosen, "a previous dump").unwrap();
    let identity = datazen_driver_bundle::file::identity(&source).unwrap();
    let staged = stage_backup(&chosen, "dump", Some(&identity), false).unwrap();
    std::fs::remove_file(&chosen).unwrap();
    std::fs::hard_link(&source, &chosen).unwrap();

    let error = running().publish(staged, Some(&identity)).unwrap_err();
    assert!(error.contains("different from the SQLite source"));
    assert_eq!(
        std::fs::read_to_string(&source).unwrap(),
        "source file identity fixture"
    );
    assert_eq!(
        std::fs::read_to_string(&chosen).unwrap(),
        "source file identity fixture"
    );
}

#[test]
fn stopping_before_or_after_publication_preserves_the_winning_result() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("chosen.csv");
    std::fs::write(&file, "original").unwrap();

    let stopped = running();
    let staged = export_stage(dir.path(), "discarded");
    stopped.stop();
    stopped.publish_export(&file, staged).unwrap();
    stopped.fail("late failure".into());
    assert_eq!(stopped.snapshot().status, "stopped");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "original");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);

    let completed = running();
    let new_output = dir.path().join("new.csv");
    completed
        .publish_export(&new_output, export_stage(dir.path(), "published"))
        .unwrap();
    completed.stop();
    assert_eq!(completed.snapshot().status, "completed");
    assert_eq!(std::fs::read_to_string(new_output).unwrap(), "published");
}

#[test]
fn settings_export_never_replaces_or_leaks_staging_after_a_late_collision() {
    let dir = tempfile::tempdir().unwrap();
    let chosen = dir.path().join("picked.csv");
    let staged = export_stage(dir.path(), "the new content");
    std::fs::write(&chosen, "the existing content").unwrap();

    assert_eq!(
        running().publish_export(&chosen, staged),
        Err(DESTINATION_EXISTS.into())
    );
    assert_eq!(
        std::fs::read_to_string(chosen).unwrap(),
        "the existing content"
    );
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn host_job_stop_is_idempotent_and_keeps_its_real_terminal_snapshot() {
    let jobs = HostJobs::new();
    assert!(jobs.progress(999).is_none());
    assert_eq!(jobs.stop(999), Err("no job 999".into()));

    let (id, job) = jobs.begin_file_job("backing up the fixture".into());
    let initial = jobs.progress(id).unwrap();
    assert_eq!(initial.status, "running");
    assert!(initial
        .log
        .iter()
        .any(|line| line == "backing up the fixture"));
    job.progress(50, "backup fixture progress".into()).unwrap();
    jobs.stop(id).unwrap();
    let stopped = jobs.progress(id).unwrap();
    assert_eq!(stopped.status, "stopped");
    assert_eq!(stopped.log.last().map(String::as_str), Some("stopped"));
    assert!(job.progress(90, "late progress".into()).is_err());
    // Real HostJobs deliberately treats a second stop as idempotent,
    // unlike the deleted memory-only backup simulation.
    jobs.stop(id).unwrap();
    assert_eq!(jobs.progress(id), Some(stopped));
}
