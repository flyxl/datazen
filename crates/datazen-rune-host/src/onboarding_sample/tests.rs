use super::*;
use std::fs;

#[test]
fn ai_profile_is_encrypted_and_readable_only_after_generation_publish() {
    let fixture = tempfile::tempdir().unwrap();
    let base = fixture.path().canonicalize().unwrap();
    let parent = File::open(&base).unwrap();
    let root = base.join("profile");
    let profile = serde_json::from_value::<datazen_ui_api::AiModelProfile>(serde_json::json!({
        "id": "", "name": "Synthetic onboarding", "model": "fixture", "providerType": "open_ai",
        "apiKey": "fixture-only-value", "safetyGate": {
            "redactCredentials": true, "dataEgressLevel": "strict", "maxSampleRows": 0,
            "dbToolPolicy": "disabled", "mcpToolPolicy": "disabled", "requireSqlConfirm": true,
            "maxContextBytes": 1024, "maxToolRounds": 1, "maxToolTokens": 1024,
            "maxToolResultBytes": 1024, "maxToolDurationSecs": 30, "apiRetries": 0
        }
    }))
    .unwrap();
    let publish = |profile, fail| {
        sample_publish::publish_with(
            &parent,
            &root,
            1,
            false,
            |_, _| Ok(false),
            |stage| {
                stage_ai_with_store(
                    stage,
                    profile,
                    crate::ai_profiles::NativeAiProfileStore::with_file_key,
                )
            },
            || {
                assert!(!root.exists());
                if fail {
                    Err(io::Error::other("fixture refuses final promotion"))
                } else {
                    Ok(())
                }
            },
        )
    };
    assert!(publish(profile.clone(), true).is_err());
    assert_eq!(fs::read_dir(&base).unwrap().count(), 0);
    publish(profile, false).unwrap();
    let store = crate::ai_profiles::NativeAiProfileStore::with_file_key(&root);
    let active = store.profiles().unwrap();
    assert_eq!(active.profiles[0].name, "Synthetic onboarding");
    assert_eq!(active.active_profile_id, active.profiles[0].id);
    assert!(active.profiles[0].api_key.is_none());
    let ciphertext = fs::read_to_string(root.join("ai/profiles.enc")).unwrap();
    assert!(!ciphertext.contains("fixture-only-value"));
    assert!(root.join("settings.json").is_file());
}

#[test]
fn selecting_sample_seeds_once_before_open_and_cancelling_does_not_complete() {
    use std::os::unix::fs::MetadataExt;
    let fixture = tempfile::tempdir().unwrap();
    let base = fixture.path().canonicalize().unwrap();
    let parent = File::open(&base).unwrap();
    let root = base.join("profile");
    {
        let preview = PreparedSample::prepare(&parent, &root).unwrap();
        assert!(!preview.stage.path.join("settings.json").exists());
        assert!(preview.stage.path.join("connections.json").is_file());
    }
    assert_eq!(fs::read_dir(&base).unwrap().count(), 0);
    let preview = PreparedSample::prepare(&parent, &root).unwrap();
    let staged = preview.stage.path.join("sample/playground.db");
    let inode = fs::metadata(&staged).unwrap().ino();
    let db = rusqlite::Connection::open_with_flags(
        &staged,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM demo_sales", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        8
    );
    drop(db);
    assert!(!root.exists());
    let path = preview.database_path();
    preview.commit(&parent, &root, 1).unwrap();
    assert_eq!(fs::metadata(path).unwrap().ino(), inode);
    assert!(root.join("settings.json").is_file());
}

#[test]
fn prepared_sample_refuses_sidecars_replacement_and_mutation_during_review() {
    let fixture = tempfile::tempdir().unwrap();
    let base = fixture.path().canonicalize().unwrap();
    let parent = File::open(&base).unwrap();
    let root = base.join("profile");
    for attack in 0..3 {
        let sample = PreparedSample::prepare(&parent, &root).unwrap();
        let db = sample.stage.path.join("sample/playground.db");
        match attack {
            0 => fs::write(db.with_file_name("playground.db-wal"), b"unexpected").unwrap(),
            1 => {
                let bytes = fs::read(&db).unwrap();
                fs::remove_file(&db).unwrap();
                fs::write(&db, bytes).unwrap();
            }
            _ => fs::write(sample.stage.path.join("connections.json"), b"{}").unwrap(),
        }
        assert!(sample.commit(&parent, &root, 1).is_err());
        assert!(!root.exists());
    }
}

#[test]
fn stages_manual_then_publishes_read_only_and_refuses_replaced_source() {
    let temp = tempfile::tempdir().unwrap();
    let fixture = temp.path().canonicalize().unwrap();
    let parent = File::open(&fixture).unwrap();
    let make = |path: &Path| {
        let db = rusqlite::Connection::open(path).unwrap();
        db.execute_batch(
            "CREATE TABLE check_only(value INTEGER); INSERT INTO check_only VALUES(1);",
        )
        .unwrap();
    };
    let source = fixture.join("source.sqlite");
    let replaced = fixture.join("replaced.sqlite");
    let profile = fixture.join("manual-profile");
    let rejected = fixture.join("rejected-profile");
    make(&source);
    assert!(ManualDatabaseFile::probe("bad", "relative.sqlite").is_err());
    let draft = ManualDatabaseFile::probe("Read-only data", source.to_str().unwrap()).unwrap();
    assert!(!profile.exists());
    let bytes = fs::read(&source).unwrap();
    let completed = draft.publish(&parent, &profile, 1).unwrap();
    let repo =
        crate::FileConnectionRepository::open(&profile.join("connections.json")).unwrap();
    let rows = futures_executor::block_on(repo.list(&crate::host_connection_scope())).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, completed.connection_id);
    assert_eq!(rows[0].database.as_deref(), source.to_str());
    assert!(rows[0].read_only);
    assert!(!profile.join("sample").exists());
    assert_eq!(fs::read(&source).unwrap(), bytes);
    fs::rename(&source, &replaced).unwrap();
    make(&source);
    assert!(draft.publish(&parent, &rejected, 1).is_err());
    assert!(!rejected.exists());
    assert_eq!(fs::read(&replaced).unwrap(), bytes);
}

#[test]
fn publishes_and_reopens_the_real_native_connection_repository() {
    let temp = tempfile::tempdir().unwrap();
    let fixture = temp.path().canonicalize().unwrap();
    let parent = File::open(&fixture).unwrap();
    let root = fixture.join("profile");
    let result = publish(&parent, &root, 1).unwrap();
    assert!(result.parent_synced);
    let path = root.join("connections.json");
    let original = fs::read(&path).unwrap();
    let store = crate::FileConnectionRepository::open(&path).unwrap();
    let rows = futures_executor::block_on(store.list(&crate::host_connection_scope())).unwrap();
    assert_eq!(rows.len(), 1);
    let sample = &rows[0];
    let db_path = root.join("sample/playground.db");
    assert_eq!(sample.id, result.connection_id);
    assert_eq!(sample.name, SAMPLE_CONNECTION_NAME);
    assert_eq!(sample.database_type.as_str(), "sqlite");
    assert_eq!(sample.database.as_deref(), db_path.to_str());
    assert!(sample.host.is_none() && sample.username.is_none() && sample.password.is_none());
    let db = rusqlite::Connection::open_with_flags(
        &db_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM demo_sales", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        8
    );
    let mut entries: Vec<_> = fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    entries.sort();
    assert_eq!(
        entries,
        [
            "connections.json",
            "connections.json.lock",
            "sample",
            "settings.json"
        ]
    );
    assert!(publish(&parent, &root, 1).is_err());
    assert_eq!(fs::read(path).unwrap(), original);
}
