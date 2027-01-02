use super::*;

const FEATURE: NativeEditorFeature = NativeEditorFeature::PasteAsIn;

#[test]
fn real_settings_file_distinguishes_missing_legacy_canonical_conflict_and_invalid() {
    let tmp = tempfile::tempdir().unwrap();
    let path = settings_path(tmp.path());
    assert_eq!(read(tmp.path(), FEATURE), Ok(Preference::Missing));
    for (raw, expected) in [
        (r#"{}"#, Preference::Missing),
        (
            r#"{"driverSettings":{"sql-editor-enhanced":{"pasteAsIn":false}}}"#,
            Preference::Value(false),
        ),
        (
            r#"{"driverSettings":{"sql-editor-pro":{"pasteAsIn":true}}}"#,
            Preference::Value(true),
        ),
        (
            r#"{"driverSettings":{"sql-editor-pro":{"pasteAsIn":false},"sql-editor-enhanced":{"pasteAsIn":false}}}"#,
            Preference::Value(false),
        ),
        (
            r#"{"driverSettings":{"sql-editor-pro":{"pasteAsIn":true},"sql-editor-enhanced":{"pasteAsIn":false}}}"#,
            Preference::Conflict,
        ),
        (
            r#"{"driverSettings":{"sql-editor-pro":{"pasteAsIn":false},"sql-editor-enhanced":{"other":true}}}"#,
            Preference::Value(false),
        ),
    ] {
        std::fs::write(&path, raw).unwrap();
        assert_eq!(read(tmp.path(), FEATURE), Ok(expected), "{raw}");
    }
    let cache = Arc::new(Mutex::new(serde_json::json!({})));
    for raw in [
        "",
        "{",
        "null",
        r#"{"driverSettings":false}"#,
        r#"{"driverSettings":{"sql-editor-pro":null}}"#,
        r#"{"driverSettings":{"sql-editor-enhanced":{"pasteAsIn":"false"}}}"#,
        r#"{"plugin_settings":{"sql-editor-pro":{"pasteAsIn":false}}}"#,
    ] {
        std::fs::write(&path, raw).unwrap();
        assert!(read(tmp.path(), FEATURE).is_err(), "{raw}");
        assert!(write(tmp.path(), &cache, FEATURE, true).is_err(), "{raw}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), raw);
        assert_eq!(*cache.lock().unwrap(), serde_json::json!({}));
    }
}

#[test]
fn explicit_conflict_resolution_preserves_all_other_actual_disk_values() {
    let tmp = tempfile::tempdir().unwrap();
    let path = settings_path(tmp.path());
    let old = serde_json::json!({
        "driverSettings": {
            "redis": {"allowFlush": false},
            "sql-editor-pro": {"pasteAsIn": false, "tableHover":true},
            "sql-editor-enhanced": {"pasteAsIn":true,"other":"keep"}
        }, "editorSoftWrap":false,"wappSettings":{"unrelated":3}
    });
    std::fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
    let cache = Arc::new(Mutex::new(serde_json::json!({"notTheDisk":true})));
    assert_eq!(read(tmp.path(), FEATURE), Ok(Preference::Conflict));
    write(tmp.path(), &cache, FEATURE, false).unwrap();
    let mut expected = old;
    expected["driverSettings"]["sql-editor-enhanced"]["pasteAsIn"] = Value::Bool(false);
    assert_eq!(*cache.lock().unwrap(), expected);
    assert_eq!(
        serde_json::from_slice::<Value>(&std::fs::read(&path).unwrap()).unwrap(),
        expected
    );
    assert_eq!(read(tmp.path(), FEATURE), Ok(Preference::Value(false)));
    write(tmp.path(), &cache, FEATURE, true).unwrap();
    expected["driverSettings"]["sql-editor-pro"]["pasteAsIn"] = Value::Bool(true);
    expected["driverSettings"]["sql-editor-enhanced"]["pasteAsIn"] = Value::Bool(true);
    assert_eq!(
        serde_json::from_slice::<Value>(&std::fs::read(&path).unwrap()).unwrap(),
        expected
    );
    assert_eq!(read(tmp.path(), FEATURE), Ok(Preference::Value(true)));
}

#[test]
fn fresh_actual_write_creates_only_canonical_and_existing_legacy_bag_is_synced() {
    let tmp = tempfile::tempdir().unwrap();
    let path = settings_path(tmp.path());
    let cache = Arc::new(Mutex::new(serde_json::json!({})));
    write(tmp.path(), &cache, FEATURE, false).unwrap();
    let saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        saved,
        serde_json::json!({"driverSettings":{"sql-editor-pro":{"pasteAsIn":false}}})
    );
    std::fs::write(
        &path,
        r#"{"driverSettings":{"sql-editor-enhanced":{"other":"keep"}}}"#,
    )
    .unwrap();
    write(tmp.path(), &cache, FEATURE, true).unwrap();
    let saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        saved,
        serde_json::json!({"driverSettings":{"sql-editor-pro":{"pasteAsIn":true},"sql-editor-enhanced":{"other":"keep","pasteAsIn":true}}})
    );
}
