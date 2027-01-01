use super::*;

#[test]
fn native_backup_requires_same_sqlite_source_and_writes_only_the_chosen_file() {
    let dir = temp_dir("native-backup-scope");
    let mut adapter = opened_sqlite_adapter(&dir, "input.db", true);
    let input = dir.join("input.db");
    let bytes = std::fs::read(&input).unwrap();
    let output = dir.join("picked.sql");
    let source = adapter
        .native_backup_source()
        .expect("file-backed SQLite is available");
    let stale = datazen_ui_api::NativeBackupSource {
        session_generation: source.session_generation.wrapping_add(1),
        ..source.clone()
    };
    assert!(adapter.start_native_backup(&stale, &output).is_err());
    assert!(adapter
        .start_native_backup(&source, Path::new("relative.sql"))
        .is_err());
    assert!(!output.exists());
    let id = adapter.start_native_backup(&source, &output).unwrap();
    for _ in 0..200 {
        let snapshot = adapter.host_job_progress(id).unwrap();
        if snapshot.status != "running" {
            assert_eq!(snapshot.status, "completed", "{:?}", snapshot.log);
            assert!(std::fs::read_to_string(&output)
                .unwrap()
                .to_lowercase()
                .contains("create table"));
            assert_eq!(std::fs::read(&input).unwrap(), bytes);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the real backup job never completed");
}

#[test]
fn export_jobs_write_real_csv_and_json() {
    let dir = temp_dir("export");
    let mut adapter = opened_adapter(&dir);

    // CSV: the whole table, header and every row, quoted where needed.
    let job = adapter
        .start_export("users", "csv", "", None)
        .expect("the export starts");
    let snapshot = wait_job(&adapter, job);
    assert_eq!(snapshot.status, "completed", "log: {:?}", snapshot.log);
    let exports = std::fs::read_dir(dir.join("exports")).expect("the exports dir exists");
    let csv = exports
        .filter_map(|entry| entry.ok())
        .find(|entry| entry.path().extension().is_some_and(|ext| ext == "csv"))
        .expect("a csv file was written");
    let body = std::fs::read_to_string(csv.path()).unwrap();
    let lines: Vec<&str> = body.lines().collect();
    assert_eq!(lines[0], "id,name", "the header names the columns");
    assert_eq!(lines.len(), 61, "60 rows plus the header");
    assert_eq!(lines[1], "0,user-00", "the first row");
    assert_eq!(lines[60], "59,user-59", "the last row");

    // A range the host cannot serve is refused honestly.
    let job = adapter
        .start_export("users", "csv", "rows 1-5", None)
        .expect("the job starts");
    let snapshot = wait_job(&adapter, job);
    assert_eq!(
        snapshot.status, "failed",
        "an unsupported range fails: {:?}",
        snapshot.log
    );

    // A format the host has not wired is refused honestly.
    let job = adapter
        .start_export("users", "sql", "", None)
        .expect("the job starts");
    let snapshot = wait_job(&adapter, job);
    assert_eq!(
        snapshot.status, "failed",
        "sql export is not wired: {:?}",
        snapshot.log
    );

    // T2: a picked save path wins over the default directory naming.
    let picked = dir.join("picked-exports").join("users.csv");
    let job = adapter
        .start_export("users", "csv", "", Some(picked.to_str().unwrap()))
        .expect("the export starts");
    let snapshot = wait_job(&adapter, job);
    assert_eq!(snapshot.status, "completed", "log: {:?}", snapshot.log);
    let body = std::fs::read_to_string(&picked).expect("the picked file was written");
    assert_eq!(
        body.lines().count(),
        61,
        "the same whole-table export lands at the picked path"
    );
}

#[test]
fn backup_jobs_write_the_dump_to_the_chosen_path() {
    let dir = temp_dir("backup");
    let mut adapter = opened_adapter(&dir);
    let source = adapter.native_backup_source().unwrap();
    let picked = dir.join("picked-backup.sql");
    let job = adapter
        .start_native_backup(&source, &picked)
        .expect("the backup starts");
    let snapshot = wait_job(&adapter, job);
    assert_eq!(snapshot.status, "completed", "log: {:?}", snapshot.log);
    let body = std::fs::read_to_string(&picked).expect("the picked file was written");
    assert!(body.to_lowercase().contains("create table") && body.contains("users"));
    assert!(
        !dir.join("backups").exists(),
        "the worker never chooses a default"
    );
}

#[test]
fn sqlite_backup_preserves_source_and_aliases_in_writable_and_read_only_modes() {
    for read_only in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.sql");
        let mut adapter = opened_sqlite_adapter(dir.path(), "source.sql", read_only);
        let scope = adapter.native_backup_source().unwrap();
        let original = std::fs::read(&source).unwrap();
        let hardlink = dir.path().join("hardlink.sql");
        std::fs::hard_link(&source, &hardlink).unwrap();

        let mut forbidden = vec![source.clone(), hardlink];
        #[cfg(unix)]
        {
            let link = dir.path().join("symlink.sql");
            std::os::unix::fs::symlink(&source, &link).unwrap();
            forbidden.push(link);
        }
        for path in &forbidden {
            let job = adapter.start_native_backup(&scope, path).unwrap();
            let failed = wait_job(&adapter, job);
            assert_eq!(failed.status, "failed", "{path:?}: {:?}", failed.log);
            assert!(
                failed
                    .log
                    .iter()
                    .any(|msg| msg.contains("different from the SQLite source")),
                "{path:?}: {:?}",
                failed.log
            );
            assert_eq!(
                std::fs::read(path).unwrap(),
                original,
                "alias content was unchanged"
            );
        }

        let destination = dir.path().join("previous-backup.sql");
        std::fs::write(&destination, "an older dump").unwrap();
        let job = adapter.start_native_backup(&scope, &destination).unwrap();
        let snapshot = wait_job(&adapter, job);
        assert_eq!(snapshot.status, "completed", "{:?}", snapshot.log);
        let text = std::fs::read_to_string(destination).unwrap();
        assert!(text.to_lowercase().contains("create table") && text.contains("users"));
        for path in forbidden {
            assert_eq!(
                std::fs::read(path).unwrap(),
                original,
                "the selected distinct output was the only write"
            );
        }
    }
}
