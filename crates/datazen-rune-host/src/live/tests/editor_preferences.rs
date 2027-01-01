use super::*;

#[test]
fn native_select_limit_preserves_legacy_and_validates_explicit_overrides() {
    let cap = |settings| effective_native_select_limit(&settings).effective_rows;
    for (settings, expected) in [
        (serde_json::json!({}), None),
        (serde_json::json!({"queryResultLimit": 7}), None),
        (
            serde_json::json!({"limitSelectResults":"false","ui":{"queryMaxRows":21}}),
            Some(21),
        ),
        (
            serde_json::json!({"ui":{"queryMaxRows":13},"queryResultLimit":7}),
            Some(13),
        ),
        (
            serde_json::json!({"limitSelectResults":false,"ui":{"queryMaxRows":13},"queryResultLimit":7}),
            None,
        ),
        (
            serde_json::json!({"limitSelectResults":true,"ui":{"queryMaxRows":13},"queryResultLimit":7}),
            Some(13),
        ),
        (
            serde_json::json!({"limitSelectResults":true,"ui":{"queryMaxRows":0},"queryResultLimit":7}),
            Some(7),
        ),
        (
            serde_json::json!({"limitSelectResults":true,"queryResultLimit":10000}),
            Some(10000),
        ),
        (
            serde_json::json!({"limitSelectResults":true,"queryResultLimit":10001}),
            Some(5000),
        ),
        (
            serde_json::json!({"limitSelectResults":true,"queryResultLimit":50000}),
            Some(5000),
        ),
        (
            serde_json::json!({"limitSelectResults":true,"queryResultLimit":"7"}),
            Some(5000),
        ),
        (serde_json::json!({"limitSelectResults":true}), Some(5000)),
    ] {
        assert_eq!(cap(settings), expected);
    }
}

#[test]
fn native_select_limit_persists_top_level_and_refuses_corrupt_save() {
    let root = tempfile::tempdir().expect("isolated settings");
    let path = root.path().join("settings.json");
    let initial = serde_json::json!({
        "queryResultLimit": 7,
        "ui": {"queryMaxRows": 13, "language": "en"},
        "unrelated": ["keep"],
    });
    std::fs::write(&path, initial.to_string()).unwrap();
    let repo = Arc::new(
        FileConnectionRepository::open(&root.path().join("connections.json")).unwrap(),
    );
    let mut live = LiveAdapter::with_data_dir(repo.clone(), root.path());
    assert_eq!(
        live.read_native_select_limit().unwrap().effective_rows,
        Some(13)
    );
    live.write_native_select_limit(false).unwrap();
    assert_eq!(
        live.read_native_select_limit().unwrap().effective_rows,
        None
    );
    let mut expected = initial;
    expected["limitSelectResults"] = serde_json::json!(false);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap(),
        expected,
    );

    drop(live);
    let mut reopened = LiveAdapter::with_data_dir(repo, root.path());
    assert_eq!(
        reopened.read_native_select_limit().unwrap().explicit,
        Some(false)
    );
    let corrupt = b"{keep this invalid document";
    std::fs::write(&path, corrupt).unwrap();
    assert!(reopened.write_native_select_limit(true).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), corrupt);
    assert_eq!(
        reopened.read_native_select_limit().unwrap().effective_rows,
        None
    );
}

#[test]
fn editor_font_size_round_trips_the_app_preference_and_rejects_invalid_ranges() {
    use datazen_ui_api::Setting;

    let dir = temp_dir("editor-font-size");
    let path = dir.join("settings.json");
    std::fs::write(&path, r#"{"editorFontSize":17,"otherField":true}"#).unwrap();
    let repository =
        Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap());
    let mut adapter = LiveAdapter::with_data_dir(repository.clone(), &dir);
    assert_eq!(
        adapter.read_ui_settings().unwrap(),
        vec![Setting::EditorFontSize { points: 17 }]
    );

    for points in [10, 24, 20] {
        adapter
            .write_ui_setting(Setting::EditorFontSize { points })
            .unwrap();
    }
    let before = std::fs::read(&path).unwrap();
    for points in [0, 9, 25, u32::MAX] {
        assert!(adapter
            .write_ui_setting(Setting::EditorFontSize { points })
            .is_err());
    }
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let document: serde_json::Value = serde_json::from_slice(&before).unwrap();
    assert_eq!(document["editorFontSize"], serde_json::json!(20));
    assert_eq!(document["otherField"], serde_json::json!(true));
    assert!(
        document.get("ui").is_none(),
        "no shadow copy of the React preference"
    );
    drop(adapter);
    let reopened = LiveAdapter::with_data_dir(repository, &dir);
    assert_eq!(
        reopened.read_ui_settings().unwrap(),
        vec![Setting::EditorFontSize { points: 20 }]
    );
}

#[test]
fn editor_font_family_uses_the_same_app_field_and_preserves_unknown_until_chosen() {
    use datazen_ui_api::{EditorFontFamily, Setting};

    let dir = temp_dir("editor-font-family");
    let path = dir.join("settings.json");
    let old =
        br#"{"editorFontFamily":"Example Custom, monospace","editorFontSize":17,"keep":true}"#;
    std::fs::write(&path, old).unwrap();
    let repo = Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap());
    let mut app = LiveAdapter::with_data_dir(repo.clone(), &dir);
    assert_eq!(
        app.read_ui_settings().unwrap(),
        vec![Setting::EditorFontSize { points: 17 }]
    );
    assert_eq!(std::fs::read(&path).unwrap(), old);

    for family in [EditorFontFamily::System, EditorFontFamily::Bundled] {
        let preference = Setting::EditorFontFamily { family };
        app.write_ui_setting(preference.clone()).unwrap();
        let doc: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            doc,
            serde_json::json!({
                "editorFontFamily": family.css_family(), "editorFontSize": 17, "keep": true,
            })
        );
        drop(app);
        app = LiveAdapter::with_data_dir(repo.clone(), &dir);
        assert!(app.read_ui_settings().unwrap().contains(&preference));
    }
}

#[test]
fn editor_soft_wrap_pref_defaults_on_and_persists_off_after_strict_peer_safe_write() {
    let profile = tempfile::tempdir().unwrap();
    let path = profile.path().join("settings.json");
    let repo = Arc::new(
        FileConnectionRepository::open(&profile.path().join("connections.json")).unwrap(),
    );
    {
        let live = LiveAdapter::with_data_dir(repo.clone(), profile.path());
        assert_eq!(live.read_native_editor_soft_wrap().unwrap(), Some(true));
        assert!(!path.exists(), "a fresh read must not seed settings");
    }

    let old = br#"{"editorSoftWrap":"invalid","ui":{"language":"en","tablePageSize":50}}"#;
    std::fs::write(&path, old).unwrap();
    let mut live = LiveAdapter::with_data_dir(repo.clone(), profile.path());
    assert_eq!(live.read_native_editor_soft_wrap().unwrap(), Some(true));
    assert_eq!(std::fs::read(&path).unwrap(), old);

    let peer = br#"{"editorSoftWrap":"invalid","ui":{"language":"en","tablePageSize":100},"peer":{"keep":7}}"#;
    std::fs::write(&path, peer).unwrap();
    let temp = path.with_extension("json.tmp");
    std::fs::create_dir(&temp).unwrap();
    assert!(live.write_native_editor_soft_wrap(false).is_err());
    assert_eq!(live.read_native_editor_soft_wrap().unwrap(), Some(true));
    assert_eq!(std::fs::read(&path).unwrap(), peer);
    std::fs::remove_dir(&temp).unwrap();

    live.write_native_editor_soft_wrap(false).unwrap();
    assert_eq!(live.read_native_editor_soft_wrap().unwrap(), Some(false));
    let saved = std::fs::read(&path).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&saved).unwrap(),
        serde_json::json!({"editorSoftWrap":false,"ui":{"language":"en","tablePageSize":100},"peer":{"keep":7}})
    );
    drop(live);
    let restarted = LiveAdapter::with_data_dir(repo, profile.path());
    assert_eq!(
        restarted.read_native_editor_soft_wrap().unwrap(),
        Some(false)
    );
    assert_eq!(std::fs::read(&path).unwrap(), saved);
}

#[test]
fn editor_completion_quote_policy_round_trips_without_rewriting_legacy_values() {
    use datazen_ui_api::{NativeEditorCompletionQuotePolicy as Policy, Setting};

    let dir = temp_dir("editor-completion-quote-policy");
    let path = dir.join("settings.json");
    let repo = Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap());
    for old in [
        br#"{"editorFontSize":17,"keep":true}"#.as_slice(),
        br#"{"editorCompletionQuotePolicy":"future-unknown","editorFontSize":17,"keep":true}"#
            .as_slice(),
    ] {
        std::fs::write(&path, old).unwrap();
        let app = LiveAdapter::with_data_dir(repo.clone(), &dir);
        assert_eq!(
            app.read_ui_settings().unwrap(),
            vec![Setting::EditorFontSize { points: 17 }]
        );
        assert_eq!(std::fs::read(&path).unwrap(), old);
    }
    assert_eq!(Policy::default(), Policy::Unquoted);
    assert_eq!(Policy::from_wire("ALWAYS"), None);
    let mut app = LiveAdapter::with_data_dir(repo.clone(), &dir);
    for (policy, wire) in [
        (Policy::Always, "always"),
        (Policy::Both, "both"),
        (Policy::Unquoted, "unquoted"),
    ] {
        let preference = Setting::EditorCompletionQuotePolicy { policy };
        app.write_ui_setting(preference.clone()).unwrap();
        let doc: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            doc,
            serde_json::json!({
                "editorCompletionQuotePolicy": wire, "editorFontSize": 17, "keep": true,
            })
        );
        drop(app);
        app = LiveAdapter::with_data_dir(repo.clone(), &dir);
        assert!(app.read_ui_settings().unwrap().contains(&preference));
    }
}

#[test]
fn editor_completion_table_prefix_round_trips_and_keeps_unknown_values_untouched() {
    use datazen_ui_api::Setting;

    let dir = temp_dir("editor-completion-table-prefix");
    let path = dir.join("settings.json");
    let repo = Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap());
    let old = br#"{"editorCompletionIncludeTablePrefix":"future","ui":{"language":"en"},"keep":true}"#;
    std::fs::write(&path, old).unwrap();
    let mut app = LiveAdapter::with_data_dir(repo.clone(), &dir);
    assert_eq!(
        app.read_ui_settings().unwrap(),
        vec![Setting::BuiltinLanguage {
            locale: datazen_ui_api::BuiltinLanguage::English,
        }]
    );
    assert_eq!(std::fs::read(&path).unwrap(), old);

    for enabled in [false, true] {
        let preference = Setting::EditorCompletionIncludeTablePrefix { enabled };
        app.write_ui_setting(preference.clone()).unwrap();
        let document: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(document["editorCompletionIncludeTablePrefix"], enabled);
        assert_eq!(document["keep"], true);
        drop(app);
        app = LiveAdapter::with_data_dir(repo.clone(), &dir);
        assert!(app.read_ui_settings().unwrap().contains(&preference));
    }
}

#[test]
fn sql_syntax_theme_uses_the_flat_compatible_slot_and_recovers_from_unknown() {
    use datazen_ui_api::{Setting, SqlSyntaxTheme};

    let dir = temp_dir("editor-syntax-theme");
    let path = dir.join("settings.json");
    let old = br#"{"sqlSyntaxTheme":"future-unknown","editorFontSize":17,"keep":true}"#;
    std::fs::write(&path, old).unwrap();
    let repository =
        Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap());
    let mut app = LiveAdapter::with_data_dir(repository.clone(), &dir);
    assert_eq!(
        app.read_ui_settings().unwrap(),
        vec![Setting::EditorFontSize { points: 17 }]
    );
    assert_eq!(std::fs::read(&path).unwrap(), old);

    let theme = SqlSyntaxTheme::from_id("dracula").unwrap();
    app.write_ui_setting(Setting::SqlSyntaxTheme { theme })
        .unwrap();
    let json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "sqlSyntaxTheme": "dracula", "editorFontSize": 17, "keep": true,
        })
    );
    drop(app);

    let mut app = LiveAdapter::with_data_dir(repository.clone(), &dir);
    assert!(app
        .read_ui_settings()
        .unwrap()
        .contains(&Setting::SqlSyntaxTheme { theme }));
    app.write_ui_setting(Setting::SqlSyntaxTheme {
        theme: SqlSyntaxTheme::DEFAULT,
    })
    .unwrap();
    drop(app);
    let app = LiveAdapter::with_data_dir(repository, &dir);
    assert!(app
        .read_ui_settings()
        .unwrap()
        .contains(&Setting::SqlSyntaxTheme {
            theme: SqlSyntaxTheme::DEFAULT,
        }));
}
