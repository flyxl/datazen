use super::*;
use datazen::settings::application::SettingsService;

#[test]
fn native_log_path_uses_empty_for_default_and_reads_the_saved_directory() {
    let root = tempfile::tempdir().unwrap();
    let path = settings_path(root.path());
    assert_eq!(log_path(&serde_json::json!({})), "");
    std::fs::write(
        &path,
        br#"{"logLevel":"warn","logPath":"/tmp/private-log-test","other":true}"#,
    )
    .unwrap();
    let document = read_log_document(root.path()).unwrap();
    assert_eq!(log_path(&document), "/tmp/private-log-test");
    FileSettingsRepository::open(&path)
        .update_strict(|object| {
            object.insert("logPath".to_owned(), serde_json::json!("/tmp/selected"));
            Ok(())
        })
        .unwrap();
    let saved = read_log_document(root.path()).unwrap();
    assert_eq!(log_path(&saved), "/tmp/selected");
    assert_eq!(saved["logLevel"], "warn");
    assert_eq!(saved["other"], true);
}

#[test]
fn conditional_locale_edit_serializes_the_read_edit_write_with_an_independent_writer() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("settings.json");
    std::fs::write(&path, br#"{"ui":{"language":"en","keep":7},"other":true}"#).unwrap();
    let (entered, editing) = std::sync::mpsc::channel();
    let (unrelated_start, waiting) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        let path = &path;
        scope.spawn(move || {
            FileSettingsRepository::open(path)
                .update_strict_if_changed(|object| {
                    assert!(matches!(
                        APP_SETTINGS_WRITES.try_lock(),
                        Err(std::sync::TryLockError::WouldBlock)
                    ));
                    entered.send(()).unwrap();
                    waiting.recv().unwrap();
                    object.get_mut("ui").unwrap()["nativeCustomLanguage"] = "ja".into();
                    Ok(true)
                })
                .unwrap();
        });
        editing.recv().unwrap();
        unrelated_start.send(()).unwrap();
        FileSettingsRepository::open(path)
            .update_strict(|object| {
                object.get_mut("ui").unwrap()["tablePageSize"] = 50.into();
                Ok(())
            })
            .unwrap();
    });
    let repo = FileSettingsRepository::open(&path);
    assert_eq!(
        repo.strict_document().unwrap(),
        serde_json::json!({
            "ui": {"language": "en", "keep": 7, "nativeCustomLanguage": "ja", "tablePageSize": 50},
            "other": true,
        })
    );
    // Return the checked authoritative document without attempting a write.
    let original = std::fs::read(&path).unwrap();
    std::fs::create_dir(path.with_extension("json.tmp")).unwrap();
    assert!(repo.update_strict_if_changed(|_| Ok(false)).is_ok());
    assert_eq!(std::fs::read(&path).unwrap(), original);
}

#[test]
fn confirm_preference_requires_an_explicit_top_level_boolean() {
    assert_eq!(
        decode_confirm_dangerous_execution(r#"{"confirmDangerousExecution":false}"#),
        Some(false)
    );
    assert_eq!(
        decode_confirm_dangerous_execution(r#"{"confirmDangerousExecution":true,"ui":{}}"#),
        Some(true)
    );
    for invalid in [
        "",
        "{",
        "{}",
        "[false]",
        "null",
        r#"{"ui":{"confirmDangerousExecution":false}}"#,
        r#"{"confirmDangerousExecution":null}"#,
        r#"{"confirmDangerousExecution":"false"}"#,
        r#"{"confirmDangerousExecution":0}"#,
        r#"{"confirmDangerousExecution":true,"confirmDangerousExecution":false}"#,
    ] {
        assert_eq!(decode_confirm_dangerous_execution(invalid), None);
    }
}

use std::sync::Arc;

fn temp_path(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "datazen-rune-settings-{tag}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("settings.json")
}

#[test]
fn a_missing_file_reads_empty_and_the_first_write_lands() {
    let path = temp_path("fresh");
    let service = SettingsService::new(Arc::new(FileSettingsRepository::open(&path)));
    let document = futures_executor::block_on(service.read_app_settings()).unwrap();
    assert!(
        document.get("ui").is_none(),
        "a fresh install has no ui settings"
    );

    futures_executor::block_on(service.save_app_settings(serde_json::json!({
            "ui": { "theme": "dark", "tablePageSize": 50 }
    })))
    .unwrap();
    assert!(path.exists(), "the write landed on disk");

    // A fresh repository over the same file sees it: persistence, not a
    // session cache.
    let service = SettingsService::new(Arc::new(FileSettingsRepository::open(&path)));
    let document = futures_executor::block_on(service.read_app_settings()).unwrap();
    assert_eq!(document["ui"]["tablePageSize"], 50);
}

#[test]
fn strict_updates_merge_unrelated_fields_across_native_handles() {
    let path = temp_path("strict-merge");
    std::fs::write(&path, r#"{"unrelated":{"keep":true}}"#).unwrap();
    let ready = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        for (key, value) in [("editorFontSize", 14), ("logLevelFixture", 1)] {
            let path = &path;
            let ready = &ready;
            scope.spawn(move || {
                ready.wait();
                FileSettingsRepository::open(path)
                    .update_strict(|root| {
                        root.insert(key.into(), serde_json::json!(value));
                        Ok(())
                    })
                    .unwrap();
            });
        }
    });
    assert_eq!(
        FileSettingsRepository::open(&path)
            .strict_document()
            .unwrap(),
        serde_json::json!({"unrelated":{"keep":true},"editorFontSize":14,"logLevelFixture":1})
    );
}

#[test]
fn strict_updates_preserve_bytes_on_invalid_documents_and_write_failure() {
    let path = temp_path("strict-failure");
    let repository = FileSettingsRepository::open(&path);
    for input in [" ", "[]", "{ invalid", r#"{"keep":true}"#] {
        std::fs::write(&path, input).unwrap();
        // The temp destination is a directory so writing a valid edit
        // fails before replacing the authoritative file.
        let blocker = path.with_extension("json.tmp");
        std::fs::create_dir(&blocker).unwrap();
        assert!(repository
            .update_strict(|root| {
                root.insert("editorFontSize".into(), serde_json::json!(14));
                Ok(())
            })
            .is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), input);
        std::fs::remove_dir(blocker).unwrap();
    }
}

#[test]
fn a_corrupt_file_refuses_to_read() {
    let path = temp_path("corrupt");
    std::fs::write(&path, "{ not json").unwrap();
    let service = SettingsService::new(Arc::new(FileSettingsRepository::open(&path)));
    let error = futures_executor::block_on(service.read_app_settings()).unwrap_err();
    assert!(
        !error.to_string().is_empty(),
        "the failure carries a sentence"
    );
}

#[test]
fn startup_document_preserves_the_former_strict_and_ordinary_read_boundaries() {
    use serde_json::Value;

    fn previous(path: &Path, allow_blank: bool) -> Result<Value, String> {
        let read = match std::fs::read_to_string(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(serde_json::json!({})),
            Err(error) => SettingsRepositoryError::BackendUnavailable(error.to_string()),
            Ok(text) if allow_blank && text.trim().is_empty() => return Ok(serde_json::json!({})),
            Ok(text) => return serde_json::from_str(&text)
                .map_err(|error| SettingsRepositoryError::BackendUnavailable(format!("parse {}: {error}", path.display())).to_string()),
        };
        Err(read.to_string())
    }

    fn equivalent(path: &Path) {
        let repo = FileSettingsRepository::open(path);
        let prior_normal = previous(path, true);
        let prior_strict = previous(path, false);
        let current = repo.startup_document().map_err(|error| error.to_string());
        assert_eq!(repo.document().map_err(|error| error.to_string()), prior_normal);
        assert_eq!(repo.strict_document().map_err(|error| error.to_string()), prior_strict);
        match (current, prior_normal) {
            (Ok((document, strict)), Ok(expected)) => {
                assert_eq!(document, expected);
                assert_eq!(strict, prior_strict.is_ok());
            }
            (Err(actual), Err(expected)) => assert_eq!(actual, expected),
            other => panic!("the startup snapshot changes file admission: {other:?}"),
        }
    }

    let fixture = tempfile::tempdir().unwrap();
    let path = fixture.path().join("settings.json");
    equivalent(&path); // Absent means default settings for both use cases.
    for bytes in [
        &b""[..],
        b"  \r\n\t",
        "\u{2003}".as_bytes(),
        b"null",
        b"[1, 2]",
        b"{",
        b"{\"enableFkPrediction\":\"true\"}",
        b"{\"enableFkPrediction\":true,\"unknown\":{\"n\":9007199254740993,\"empty\":[]}}",
        b"{\"future\":2, \"future\":3}",
        &[0xff, 0xfe],
    ] {
        std::fs::write(&path, bytes).unwrap();
        equivalent(&path);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(&path, b"{}").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
        equivalent(&path); // Actual denial unprivileged, equivalent read as root.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    equivalent(&path); // Deterministic non-NotFound I/O error, even as root.
}

#[test]
fn migration_limitations_read_and_write_only_the_exact_real_file_markers() {
    use datazen_ui_api::{
        native_transfer::MigrationOperation, SCHEMA_DIFF_LIMITATIONS_DISMISSED_KEY as DIFF,
        TRANSFER_LIMITATIONS_DISMISSED_KEY as TRANSFER,
    };
    let root = tempfile::tempdir().unwrap();
    let path = settings_path(root.path());
    assert!(!migration_limitations_dismissed(
        root.path(),
        MigrationOperation::DataTransfer
    ));
    assert!(!migration_limitations_dismissed(
        root.path(),
        MigrationOperation::SchemaDiff
    ));
    assert!(!path.exists());
    for value in [
        serde_json::json!("1 "),
        serde_json::json!("true"),
        serde_json::json!("0"),
        serde_json::json!(""),
        serde_json::json!("yes"),
        serde_json::json!(1),
        serde_json::json!(true),
        serde_json::Value::Null,
    ] {
        let document = serde_json::json!({(DIFF):value, (TRANSFER):value, "other":{"keep":true}});
        let bytes = serde_json::to_vec(&document).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        assert!(!migration_limitations_dismissed(
            root.path(),
            MigrationOperation::DataTransfer
        ));
        assert!(!migration_limitations_dismissed(
            root.path(),
            MigrationOperation::SchemaDiff
        ));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        dismiss_migration_limitations(root.path(), MigrationOperation::DataTransfer);
        assert!(migration_limitations_dismissed(
            root.path(),
            MigrationOperation::DataTransfer
        ));
        assert!(!migration_limitations_dismissed(
            root.path(),
            MigrationOperation::SchemaDiff
        ));
        let after_transfer = read_log_document(root.path()).unwrap();
        assert_eq!(after_transfer[TRANSFER], "1");
        assert_eq!(after_transfer[DIFF], value);
        assert_eq!(after_transfer["other"], document["other"]);
        dismiss_migration_limitations(root.path(), MigrationOperation::SchemaDiff);
        assert!(migration_limitations_dismissed(
            root.path(),
            MigrationOperation::SchemaDiff
        ));
        let closed = std::fs::read(&path).unwrap();
        dismiss_migration_limitations(root.path(), MigrationOperation::DataSync);
        assert!(!migration_limitations_dismissed(
            root.path(),
            MigrationOperation::DataSync
        ));
        assert_eq!(std::fs::read(&path).unwrap(), closed);
    }
}

#[test]
fn migration_limitations_fail_closed_without_overwriting_a_malformed_document() {
    use datazen_ui_api::native_transfer::MigrationOperation;
    let root = tempfile::tempdir().unwrap();
    let path = settings_path(root.path());
    let bytes = b"malformed-settings-fixture";
    std::fs::write(&path, bytes).unwrap();
    for tool in [
        MigrationOperation::DataTransfer,
        MigrationOperation::SchemaDiff,
    ] {
        assert!(!migration_limitations_dismissed(root.path(), tool));
        dismiss_migration_limitations(root.path(), tool);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
}
