use super::*;
use std::io::Write;
use zip::{write::SimpleFileOptions, ZipWriter};

fn roots() -> (tempfile::TempDir, tempfile::TempDir, tempfile::TempDir) {
    let source = tempfile::tempdir().unwrap();
    let target = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(
        source.path().join("settings.json"),
        r#"{"ui":{"language":"en"}}"#,
    )
    .unwrap();
    fs::write(
        target.path().join("settings.json"),
        r#"{"ui":{"language":"zh-CN"}}"#,
    )
    .unwrap();
    (source, target, outside)
}

#[test]
fn export_and_deferred_restore_preserve_external_database_and_keys() {
    let (source, target, outside) = roots();
    fs::write(source.path().join(".key"), b"source-secret-key").unwrap();
    fs::write(source.path().join("personal.sqlite"), b"external database").unwrap();
    fs::write(target.path().join("personal.sqlite"), b"local database").unwrap();
    fs::write(target.path().join(".key"), b"local-secret-key").unwrap();
    fs::write(
        source.path().join("migration-runs.json"),
        br#"
            [{"id":"transfer","outcome":"pending","transferRecoveryScope":{
                "writerEpoch":"original","journalsAllCommits":true,
                "insertPlan":{"fingerprint":"plan"},"receipts":[[1,"observed"]]
            }}]
        "#,
    )
    .unwrap();
    let archive = outside.path().join("profile.zip");
    format::export(source.path(), &archive).unwrap();
    let mut zip = zip::ZipArchive::new(File::open(&archive).unwrap()).unwrap();
    assert!(zip.by_name(".key").is_err());
    assert!(zip.by_name("personal.sqlite").is_err());

    queue(target.path(), &archive).unwrap();
    assert_eq!(
        fs::read_to_string(target.path().join("settings.json")).unwrap(),
        r#"{"ui":{"language":"zh-CN"}}"#
    );
    assert_eq!(pending(target.path()).unwrap(), Some(Ok(())));
    assert_eq!(pending(target.path()).unwrap(), None);
    let history: serde_json::Value =
        serde_json::from_slice(&fs::read(target.path().join("migration-runs.json")).unwrap())
            .unwrap();
    assert_eq!(
        history,
        serde_json::json!([
            {"id":"transfer","outcome":"pending","transferRecoveryScope":{"receipts":[[1,"observed"]]}}
        ])
    );
    assert_eq!(
        fs::read_to_string(target.path().join("settings.json")).unwrap(),
        r#"{"ui":{"language":"en"}}"#
    );
    assert_eq!(
        fs::read(target.path().join("personal.sqlite")).unwrap(),
        b"local database"
    );
    assert_eq!(
        fs::read(target.path().join(".key")).unwrap(),
        b"local-secret-key"
    );
}

#[test]
fn interrupted_install_is_rolled_back_before_opening_the_profile() {
    let (source, target, outside) = roots();
    let archive = outside.path().join("profile.zip");
    format::export(source.path(), &archive).unwrap();
    queue(target.path(), &archive).unwrap();

    let journal = target.path().join(PENDING);
    marker(&journal, INSTALLING).unwrap();
    let path = target.path().join("settings.json");
    move_entry(&path, &journal.join(OLD).join("settings.json")).unwrap();
    move_entry(&journal.join(NEW).join("settings.json"), &path).unwrap();

    assert_eq!(
        pending(target.path()).unwrap(),
        Some(Err(Failure::Unavailable))
    );
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        r#"{"ui":{"language":"zh-CN"}}"#
    );
    assert_eq!(pending(target.path()).unwrap(), None);
}

#[test]
fn unsafe_and_unrecognized_archives_leave_no_pending_restore() {
    let (_, target, outside) = roots();
    for name in ["../escape", ".key", "unexpected.txt"] {
        let file = outside.path().join("invalid.zip");
        let mut zip = ZipWriter::new(File::create(&file).unwrap());
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(b"fixture").unwrap();
        zip.finish().unwrap();
        assert_eq!(queue(target.path(), &file), Err(Failure::InvalidArchive));
        assert!(!target.path().join(PENDING).exists());
    }
    let path = target.path().join("backup.zip");
    assert_eq!(
        format::export(target.path(), &path),
        Err(Failure::PathInsideProfile)
    );
    assert!(!path.exists());
}
