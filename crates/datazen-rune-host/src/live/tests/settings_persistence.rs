use super::*;

#[test]
fn shell_appearance_projects_current_cache_without_writing_or_replacing_defaults() {
    use datazen_ui_api::{
        ports::ShellAppearance, types::ThemePreferenceMode, BuiltinLanguage, Setting,
    };
    use serde_json::json;

    let profile = tempfile::tempdir().unwrap();
    let path = profile.path().join("settings.json");
    let initial = br#"{"ui":{"language":"en","themeMode":"light","themeDark":true,"layout":{"sidebar":240}},"unrelated":7}"#;
    std::fs::write(&path, initial).unwrap();
    let repository = Arc::new(
        FileConnectionRepository::open(&profile.path().join("connections.json")).unwrap(),
    );
    let mut live = LiveAdapter::with_data_dir(repository.clone(), profile.path());
    let expected = |language, theme| Some(ShellAppearance { language, theme });
    assert_eq!(
        live.read_ui_shell_appearance(),
        expected(BuiltinLanguage::English, ThemePreferenceMode::Light),
    );
    assert!(live.read_ui_settings().unwrap().contains(&Setting::Layout {
        key: "sidebar".into(),
        value: 240,
    }));
    assert_eq!(std::fs::read(&path).unwrap(), initial);

    // Read the committed value from the same cache on the very next call.
    live.write_ui_setting(Setting::BuiltinLanguage {
        locale: BuiltinLanguage::SimplifiedChinese,
    })
    .unwrap();
    live.write_ui_setting(Setting::ThemeMode {
        mode: "system".into(),
    })
    .unwrap();
    let saved = std::fs::read(&path).unwrap();
    let stored: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    assert_eq!(stored["unrelated"], 7);
    assert_eq!(stored["ui"]["layout"]["sidebar"], 240);
    let new = expected(
        BuiltinLanguage::SimplifiedChinese,
        ThemePreferenceMode::System,
    );
    assert_eq!(live.read_ui_shell_appearance(), new);
    assert_eq!(
        LiveAdapter::with_data_dir(repository, profile.path()).read_ui_shell_appearance(),
        new,
    );

    for (document, projection) in [
        (json!({}), None),
        (json!({"ui": false}), None),
        (json!({"ui": {}}), new),
        (
            json!({"ui": {"language": "unsupported", "themeMode": "unknown", "themeDark": true}}),
            expected(BuiltinLanguage::SimplifiedChinese, ThemePreferenceMode::Dark),
        ),
        (
            json!({"ui": {"language": "en", "themeMode": 7, "themeDark": false}}),
            expected(BuiltinLanguage::English, ThemePreferenceMode::Light),
        ),
    ] {
        *live.settings_document.lock().unwrap() = document;
        assert_eq!(live.read_ui_shell_appearance(), projection);
    }
    assert_eq!(std::fs::read(&path).unwrap(), saved);
}

#[test]
fn editor_preferences_project_same_entries_and_never_write() {
    use datazen_ui_api::{
        ports::EditorPreferences, EditorFontFamily as Family,
        NativeEditorCompletionQuotePolicy as Policy, Setting, SqlSyntaxTheme,
    };
    use serde_json::json;

    let profile = tempfile::tempdir().unwrap();
    let path = profile.path().join("settings.json");
    let initial =
        br#"{"ui":{"layout":{"sidebar":240}},"contextDir":"private-fixture","unrelated":7}"#;
    std::fs::write(&path, initial).unwrap();
    let repository =
        Arc::new(FileConnectionRepository::open(&profile.path().join("connections.json")).unwrap());
    let mut live = LiveAdapter::with_data_dir(repository.clone(), profile.path());
    let defaults = EditorPreferences::default();
    let theme = SqlSyntaxTheme::from_id(datazen_ui_api::SQL_SYNTAX_PRESETS[1].id).unwrap();
    let configured = EditorPreferences {
        font_size: 21,
        font_family: Family::System,
        syntax_theme: theme,
        quote_policy: Policy::Both,
        include_table_prefix: false,
    };
    assert_eq!(live.read_ui_editor_preferences(), Some(defaults));
    for setting in [
        Setting::EditorFontSize { points: 21 },
        Setting::EditorFontFamily {
            family: Family::System,
        },
        Setting::SqlSyntaxTheme { theme },
        Setting::EditorCompletionQuotePolicy {
            policy: Policy::Both,
        },
        Setting::EditorCompletionIncludeTablePrefix { enabled: false },
    ] {
        live.write_ui_setting(setting).unwrap();
    }
    assert_eq!(live.read_ui_editor_preferences(), Some(configured));
    let saved = std::fs::read(&path).unwrap();
    let stored: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    assert_eq!(stored["unrelated"], 7);
    assert_eq!(stored["ui"]["layout"]["sidebar"], 240);
    assert_eq!(
        LiveAdapter::with_data_dir(repository, profile.path()).read_ui_editor_preferences(),
        Some(configured)
    );

    let invalid = json!({
        "editorFontSize": 0, "editorFontFamily": "arbitrary CSS",
        "editorCompletionQuotePolicy": "future", "editorCompletionIncludeTablePrefix": "false",
        "sqlSyntaxTheme": "future"
    });
    for (document, expected) in [
        (json!({}), None),
        (json!({"ui": false}), None),
        (json!({"ui": {}}), Some(defaults)),
        (json!({"contextDir": "", "ui": 7}), Some(defaults)),
        (invalid.clone(), None),
        (json!({"editorFontSize": 4294967296u64}), None),
        (json!({"editorFontSize": 20.0}), None),
        (
            json!({"editorFontSize": 24}),
            Some(EditorPreferences {
                font_size: 24,
                ..defaults
            }),
        ),
        (
            json!({"editorFontFamily": " monospace "}),
            Some(EditorPreferences {
                font_family: Family::System,
                ..defaults
            }),
        ),
        (
            json!({"ui": {}, "editorFontSize": 0, "editorFontFamily": "future", "editorCompletionQuotePolicy": 4, "sqlSyntaxTheme": null}),
            Some(defaults),
        ),
        (
            json!({"editorFontSize": 21, "editorFontFamily": "monospace",
            "editorCompletionQuotePolicy": "both", "editorCompletionIncludeTablePrefix": false,
            "sqlSyntaxTheme": theme.id()}),
            Some(configured),
        ),
    ] {
        *live.settings_document.lock().unwrap() = document;
        assert_eq!(live.read_ui_editor_preferences(), expected);
        assert_eq!(
            live.read_ui_settings()
                .ok()
                .map(|settings| EditorPreferences::from_settings(&settings)),
            expected,
        );
    }
    assert_eq!(std::fs::read(&path).unwrap(), saved);
}

#[test]
fn layout_key_projection_matches_legacy_authority_and_exact_stored_points() {
    use datazen_ui_api::Setting;
    use serde_json::json;

    let profile = tempfile::tempdir().unwrap();
    let path = profile.path().join("settings.json");
    let initial = br#"{"ui":{"layout":{"sidebar":240,"navigator-width":280,"editor-height":312,"old":4294967297}},"unrelated":7}"#;
    std::fs::write(&path, initial).unwrap();
    let repository =
        Arc::new(FileConnectionRepository::open(&profile.path().join("connections.json")).unwrap());
    let mut live = LiveAdapter::with_data_dir(repository.clone(), profile.path());
    assert_eq!(live.read_ui_layout_size("sidebar"), Some(Some(240)));
    assert_eq!(live.read_ui_layout_size("old"), Some(Some(1)));
    assert_eq!(live.read_ui_layout_size("absent"), Some(None));
    assert_eq!(std::fs::read(&path).unwrap(), initial);
    live.write_ui_setting(Setting::Layout {
        key: "navigator-width".into(),
        value: 320,
    })
    .unwrap();
    let saved = std::fs::read(&path).unwrap();
    assert_eq!(live.read_ui_layout_size("navigator-width"), Some(Some(320)));
    let restored = LiveAdapter::with_data_dir(repository, profile.path());
    assert_eq!(
        restored.read_ui_layout_size("navigator-width"),
        Some(Some(320))
    );
    assert_eq!(
        restored.read_ui_layout_size("editor-height"),
        Some(Some(312))
    );
    let stored: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    assert_eq!(stored["unrelated"], 7);
    assert_eq!(stored["ui"]["layout"]["old"], 4294967297u64);

    for (document, expected) in [
        (json!({}), None),
        (json!({"ui": 12}), None),
        (json!({"editorFontSize": 0}), None),
        (json!({"editorFontSize": 24}), Some(None)),
        (json!({"contextDir": "", "ui": false}), Some(None)),
        (json!({"ui": {}}), Some(None)),
        (json!({"ui": {"layout":7}}), Some(None)),
        (json!({"ui": {"layout":{"sidebar":"240"}}}), Some(None)),
        (json!({"ui": {"layout":{"sidebar":240.0}}}), Some(None)),
        (json!({"ui": {"layout":{"sidebar":-1}}}), Some(None)),
        (json!({"ui": {"layout":{"sidebar":0}}}), Some(Some(0))),
        (
            json!({"ui": {"layout":{"sidebar":4294967297u64}}}),
            Some(Some(1)),
        ),
        (json!({"ui": {"layout":{"sidebar":240}}}), Some(Some(240))),
    ] {
        *live.settings_document.lock().unwrap() = document;
        assert_eq!(live.read_ui_layout_size("sidebar"), expected);
        assert_eq!(
            live.read_ui_settings().ok().map(|entries| {
                entries.into_iter().find_map(|entry| match entry {
                    Setting::Layout { key, value } if key == "sidebar" => Some(value),
                    _ => None,
                })
            }),
            expected,
        );
    }
    assert_eq!(std::fs::read(&path).unwrap(), saved);
}

#[test]
fn unavailable_preferences_cache_refuses_reads_without_writing() {
    let profile = tempfile::tempdir().unwrap();
    let path = profile.path().join("settings.json");
    let initial = br#"{"ui":{"layout":{"sidebar":240}},"editorFontSize":20}"#;
    std::fs::write(&path, initial).unwrap();
    let repository =
        Arc::new(FileConnectionRepository::open(&profile.path().join("connections.json")).unwrap());
    let live = LiveAdapter::with_data_dir(repository, profile.path());
    let cache = Arc::clone(&live.settings_document);
    // Intentionally poison only this test's isolated cache, not the actual
    // file. Narrow projections decline and the old path returns an error.
    assert!(std::thread::spawn(move || {
        let _guard = cache.lock().unwrap();
        panic!("isolated fixture poisons settings cache");
    })
    .join()
    .is_err());
    assert_eq!(live.read_ui_editor_preferences(), None);
    assert_eq!(live.read_ui_layout_size("sidebar"), None);
    assert_eq!(
        live.read_ui_settings().unwrap_err(),
        "The settings cache is unavailable."
    );
    assert_eq!(std::fs::read(&path).unwrap(), initial);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn native_custom_locale_restores_verified_install_without_replacing_builtin() {
    use std::io::Write;
    let profile = tempfile::tempdir().unwrap();
    let input = tempfile::tempdir().unwrap();
    let path = input.path().join("language.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let opts = zip::write::SimpleFileOptions::default();
    zip.start_file("manifest.json", opts).unwrap();
    zip.write_all(br#"{"packVersion":1,"code":"ja","label":"Japanese","version":"1.0.0"}"#)
        .unwrap();
    zip.start_file("core.json", opts).unwrap();
    zip.write_all(r#"{"common.cancel":"キャンセル"}"#.as_bytes())
        .unwrap();
    zip.finish().unwrap();
    let settings = profile.path().join("settings.json");
    let start = br#"{"ui":{"language":"en","keep":7},"other":{"keep":true}}"#;
    std::fs::write(&settings, start).unwrap();
    let repo = Arc::new(
        FileConnectionRepository::open(&profile.path().join("connections.json")).unwrap(),
    );
    let mut live = LiveAdapter::with_data_dir(repo.clone(), profile.path());
    let review = live.review_native_language_pack_install(&path).unwrap();
    std::fs::write(&path, b"replacement after review").unwrap();
    live.confirm_native_language_pack_install(&review.token)
        .unwrap();
    assert!(
        live.native_active_custom_language().is_none(),
        "install did not select"
    );
    assert_eq!(std::fs::read(&settings).unwrap(), start);
    // An independent writer updates the profile after this host loaded it.
    // The explicit locale transaction must preserve that edit, and only
    // publish the active snapshot after an authoritative successful write.
    let displaced =
        br#"{"ui":{"language":"en","keep":7},"other":{"keep":true},"concurrent":17}"#;
    std::fs::write(&settings, displaced).unwrap();
    let temp = settings.with_extension("json.tmp");
    std::fs::create_dir(&temp).unwrap();
    assert!(live.select_native_custom_language(Some("ja")).is_err());
    assert!(live.native_active_custom_language().is_none());
    assert_eq!(std::fs::read(&settings).unwrap(), displaced);
    std::fs::remove_dir(&temp).unwrap();
    for broken in [
        b" ".as_slice(),
        br#"{"ui":false}"#.as_slice(),
        b"[]".as_slice(),
    ] {
        std::fs::write(&settings, broken).unwrap();
        assert!(live.select_native_custom_language(Some("ja")).is_err());
        assert!(live.select_native_custom_language(None).is_err());
        assert!(live.native_active_custom_language().is_none());
        assert_eq!(std::fs::read(&settings).unwrap(), broken);
    }
    std::fs::write(&settings, displaced).unwrap();
    live.select_native_custom_language(None).unwrap();
    assert_eq!(
        std::fs::read(&settings).unwrap(),
        displaced,
        "empty clear does not rewrite"
    );
    live.select_native_custom_language(Some("ja")).unwrap();
    let stored = std::fs::read(&settings).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&stored).unwrap(),
        serde_json::json!({"ui":{"language":"en","keep":7,"nativeCustomLanguage":"ja"},"other":{"keep":true},"concurrent":17})
    );
    assert!(live.select_native_custom_language(Some("en")).is_err());
    assert!(live.select_native_custom_language(Some("JA")).is_err());
    assert_eq!(std::fs::read(&settings).unwrap(), stored);
    drop(live);

    let mut restored = LiveAdapter::with_data_dir(repo.clone(), profile.path());
    let active = restored.native_active_custom_language().unwrap();
    assert_eq!(active.code, "ja");
    assert_eq!(
        active.messages.get("common.cancel").map(String::as_str),
        Some("キャンセル")
    );

    // An explicit built-in choice retires the custom preference and its
    // effective cache in the same success path, not on invalid or failed
    // writes. The installed language itself is never removed.
    use datazen_ui_api::{BuiltinLanguage, Setting};
    let choose = Setting::BuiltinLanguage {
        locale: BuiltinLanguage::SimplifiedChinese,
    };
    let pack = profile.path().join("language-packs/ja");
    let pack_snapshot = [pack.join("manifest.json"), pack.join("core.json")]
        .map(|file| std::fs::read(file).unwrap());
    let assert_still_active = |host: &LiveAdapter| {
        assert!(Arc::ptr_eq(
            &host.native_active_custom_language().unwrap(),
            &active
        ));
        assert!(host
            .read_ui_settings()
            .unwrap()
            .contains(&Setting::BuiltinLanguage {
                locale: BuiltinLanguage::English
            },));
    };
    for broken in [b" ".as_slice(), br#"{"ui":false}"#.as_slice()] {
        std::fs::write(&settings, broken).unwrap();
        assert!(restored.write_ui_setting(choose.clone()).is_err());
        assert_eq!(std::fs::read(&settings).unwrap(), broken);
        assert_still_active(&restored);
    }
    let mut latest = serde_json::from_slice::<serde_json::Value>(&stored).unwrap();
    latest["addedAfterAdapterLoaded"] = serde_json::json!(17);
    let latest_bytes = serde_json::to_vec(&latest).unwrap();
    std::fs::write(&settings, &latest_bytes).unwrap();
    let temporary = settings.with_extension("json.tmp");
    std::fs::create_dir(&temporary).unwrap();
    assert!(restored.write_ui_setting(choose.clone()).is_err());
    assert_eq!(std::fs::read(&settings).unwrap(), latest_bytes);
    assert_still_active(&restored);
    std::fs::remove_dir(&temporary).unwrap();

    restored.write_ui_setting(choose.clone()).unwrap();
    latest["ui"]["language"] = serde_json::json!("zh-CN");
    latest["ui"]
        .as_object_mut()
        .unwrap()
        .remove("nativeCustomLanguage");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&settings).unwrap())
            .unwrap(),
        latest
    );
    assert!(restored.native_active_custom_language().is_none());
    assert!(restored.read_ui_settings().unwrap().contains(&choose));
    assert_eq!(
        [pack.join("manifest.json"), pack.join("core.json")]
            .map(|file| std::fs::read(file).unwrap()),
        pack_snapshot
    );
    drop(restored);
    let chosen_after_restart = LiveAdapter::with_data_dir(repo.clone(), profile.path());
    assert!(chosen_after_restart
        .native_active_custom_language()
        .is_none());
    assert!(chosen_after_restart
        .read_ui_settings()
        .unwrap()
        .contains(&choose));
    drop(chosen_after_restart);

    // Continue the original missing-pack fallback case with its exact
    // synthetic preimage and without altering the installed pack.
    std::fs::write(&settings, &stored).unwrap();
    std::fs::rename(pack, profile.path().join("held-pack")).unwrap();
    let mut fresh = LiveAdapter::with_data_dir(repo, profile.path());
    assert!(fresh.native_active_custom_language().is_none());
    assert_eq!(
        std::fs::read(&settings).unwrap(),
        stored,
        "fallback does not erase preference"
    );
    assert!(fresh.read_ui_settings().unwrap().contains(
        &datazen_ui_api::Setting::BuiltinLanguage {
            locale: datazen_ui_api::BuiltinLanguage::English,
        }
    ));
    fresh.select_native_custom_language(None).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(settings).unwrap()).unwrap(),
        serde_json::from_slice::<serde_json::Value>(displaced).unwrap()
    );
}

#[cfg(target_os = "linux")]
#[test]
fn native_custom_locale_and_nonactive_removal_share_the_same_checked_catalog() {
    use datazen_ui_api::NativeLanguagePackRemovalError;
    use std::time::Duration;

    let profile = tempfile::tempdir().unwrap();
    let dir = profile.path();
    let settings = dir.join("settings.json");
    let initial = br#"{"ui":{"language":"en","keep":7},"other":true}"#;
    std::fs::write(&settings, initial).unwrap();
    let seed_pack = || {
        let pack = dir.join("language-packs/ja");
        std::fs::create_dir_all(&pack).unwrap();
        std::fs::write(
            pack.join("manifest.json"),
            br#"{"packVersion":1,"code":"ja","label":"Japanese","version":"1.0.0"}"#,
        )
        .unwrap();
        std::fs::write(pack.join("core.json"), br#"{"common.ok":"QA OK"}"#).unwrap();
    };
    seed_pack();
    let open = || {
        let repo =
            Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap());
        LiveAdapter::with_data_dir(repo, dir)
    };
    let mut selector = open();
    let mut remover = open();
    let reviewed = remover
        .read_native_installed_language_packs()
        .unwrap()
        .remove(0);

    // The actual native removal helper is paused after it has checked
    // that this pack is inactive, but before unlink. The catalog guard
    // must still prevent selection in the independent adapter.
    let (entered, holding) = std::sync::mpsc::channel();
    let (allow_remove, resume) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        let reviewed = &reviewed;
        let worker = scope.spawn(move || {
            crate::installed_language_packs::remove(dir, reviewed, || {
                assert_eq!(
                    crate::installed_language_packs::prepare_removal_settings(
                        dir, "ja", false
                    )?,
                    None
                );
                entered.send(()).unwrap();
                resume.recv_timeout(Duration::from_secs(5)).unwrap();
                Ok(())
            })
        });
        holding.recv_timeout(Duration::from_secs(5)).unwrap();
        let result = selector.select_native_custom_language(Some("ja"));
        let before_release = std::fs::read(&settings).unwrap();
        let active_before_release = selector.native_active_custom_language();
        allow_remove.send(()).unwrap();
        worker.join().unwrap().unwrap();
        assert_eq!(result, Err("The language pack catalog is busy.".to_owned()));
        assert_eq!(before_release, initial);
        assert!(active_before_release.is_none());
    });
    assert_eq!(std::fs::read(&settings).unwrap(), initial);
    assert!(open().native_active_custom_language().is_none());
    assert!(remover
        .read_native_installed_language_packs()
        .unwrap()
        .is_empty());

    // Reverse ordering: an independent adapter has an inactive review.
    // Once guarded selection commits, the same row is still installed,
    // but that prior removal decision must fail its active-status check.
    seed_pack();
    let reviewed = remover
        .read_native_installed_language_packs()
        .unwrap()
        .remove(0);
    selector.select_native_custom_language(Some("ja")).unwrap();
    let chosen = std::fs::read(&settings).unwrap();
    assert_eq!(
        remover.remove_native_language_pack(&reviewed, false),
        Err(NativeLanguagePackRemovalError::StaleReview)
    );
    assert_eq!(std::fs::read(&settings).unwrap(), chosen);
    assert_eq!(
        remover.read_native_installed_language_packs().unwrap(),
        vec![reviewed]
    );
    assert_eq!(open().native_active_custom_language().unwrap().code, "ja");
}

#[test]
fn native_keymap_snapshot_and_writers_preserve_unknown_settings_and_survive_restart() {
    let root = tempfile::tempdir().expect("isolated keymap settings");
    let path = root.path().join("settings.json");
    let initial = serde_json::json!({
        "keymapPreset": "navicat",
        "customKeymap": {"saveQuery": "Alt-s", "futureAction": ["keep"]},
        "ui": {"language": "zh-CN"}
    });
    std::fs::write(&path, serde_json::to_vec(&initial).unwrap()).unwrap();
    let repo = Arc::new(
        FileConnectionRepository::open(&root.path().join("connections.json")).unwrap(),
    );
    let mut live = LiveAdapter::with_data_dir(repo.clone(), root.path());
    let snapshot = live.native_keymap_settings().unwrap();
    assert_eq!(snapshot.preset, KeymapPreset::Navicat);
    assert_eq!(snapshot.binding(KeymapAction::Execute), "Mod-r");
    assert_eq!(snapshot.binding(KeymapAction::SaveQuery), "Alt-s");
    assert_eq!(
        std::fs::read(&path).unwrap(),
        serde_json::to_vec(&initial).unwrap()
    );

    live.write_native_keymap_preset(KeymapPreset::Dbeaver)
        .unwrap();
    live.write_native_keymap_override(KeymapAction::CloseTab, Some("Alt-w"))
        .unwrap();
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["keymapPreset"], "dbeaver");
    assert_eq!(saved["customKeymap"]["saveQuery"], "Alt-s");
    assert_eq!(saved["customKeymap"]["closeTab"], "Alt-w");
    assert_eq!(saved["customKeymap"]["futureAction"][0], "keep");
    assert_eq!(saved["ui"]["language"], "zh-CN");

    let reopened = LiveAdapter::with_data_dir(repo.clone(), root.path());
    let snapshot = reopened.native_keymap_settings().unwrap();
    assert_eq!(snapshot.preset, KeymapPreset::Dbeaver);
    assert_eq!(snapshot.binding(KeymapAction::ExecuteAll), "Alt-x");
    assert_eq!(snapshot.binding(KeymapAction::CloseTab), "Alt-w");

    let saved_bytes = std::fs::read(&path).unwrap();
    assert!(live
        .write_native_keymap_override(KeymapAction::CloseTab, Some("\n"))
        .is_err());
    assert_eq!(std::fs::read(&path).unwrap(), saved_bytes);
    live.write_native_keymap_override(KeymapAction::CloseTab, None)
        .unwrap();
    assert_eq!(
        LiveAdapter::with_data_dir(repo, root.path())
            .native_keymap_settings()
            .unwrap()
            .binding(KeymapAction::CloseTab),
        "Mod-w"
    );
}

#[test]
fn native_execute_shortcut_preserves_other_keys_and_only_publishes_atomic_write() {
    use datazen_ui_api::NativeExecuteShortcut::{ModEnter, ModR};
    let root = tempfile::tempdir().expect("disposable settings");
    let path = root.path().join("settings.json");
    let mut fixture = serde_json::json!({
        "keymapPreset": "custom-unsupported",
        "ui": {"language": "en"},
        "customKeymap": {"execute": "Alt-x", "saveQuery": "Mod-s", "futureBinding": ["keep"]},
    });
    let before = fixture.to_string();
    std::fs::write(&path, &before).unwrap();
    let repo = Arc::new(
        FileConnectionRepository::open(&root.path().join("connections.json")).unwrap(),
    );
    let mut live = LiveAdapter::with_data_dir(repo.clone(), root.path());
    assert_eq!(live.native_execute_shortcut(), Some(ModEnter));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);

    // The explicit save reads the latest document, not the boot snapshot.
    fixture["externalKeep"] = serde_json::json!({"added": true});
    std::fs::write(&path, fixture.to_string()).unwrap();
    live.write_native_execute_shortcut(ModR).unwrap();
    fixture["customKeymap"]["execute"] = serde_json::json!("Mod-r");
    let saved = std::fs::read(&path).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&saved).unwrap(),
        fixture
    );
    assert_eq!(live.native_execute_shortcut(), Some(ModR));

    let tmp = root.path().join("settings.json.tmp");
    std::fs::create_dir(&tmp).unwrap();
    assert!(live.write_native_execute_shortcut(ModEnter).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    assert_eq!(
        live.native_execute_shortcut(),
        Some(ModR),
        "failed write cannot leak into runtime"
    );
    drop(live);
    let mut fresh = LiveAdapter::with_data_dir(repo, root.path());
    assert_eq!(fresh.native_execute_shortcut(), Some(ModR));

    let wrong_shape = br#"{"customKeymap":[],"unrelated":"keep"}"#;
    std::fs::write(&path, wrong_shape).unwrap();
    std::fs::remove_dir(&tmp).unwrap();
    assert!(fresh.write_native_execute_shortcut(ModEnter).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), wrong_shape);
    assert_eq!(fresh.native_execute_shortcut(), Some(ModR));

    for malformed in [b"".as_slice(), b" \n\t".as_slice(), b"{broken".as_slice()] {
        std::fs::write(&path, malformed).unwrap();
        assert!(fresh.write_native_execute_shortcut(ModEnter).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), malformed);
        assert_eq!(fresh.native_execute_shortcut(), Some(ModR));
    }
    std::fs::remove_file(&path).unwrap();
    fresh
        .write_native_execute_shortcut(ModEnter)
        .expect("a missing file is a new install");
    assert_eq!(fresh.native_execute_shortcut(), Some(ModEnter));
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap(),
        serde_json::json!({"customKeymap": {"execute": "Mod-Enter"}})
    );
}

#[test]
fn ui_settings_persist_through_the_file_and_survive_a_reopen() {
    let dir = temp_dir("settings");
    let store_path = dir.join("connections.json");
    let repository = Arc::new(FileConnectionRepository::open(&store_path).unwrap());

    // A fresh adapter: no ui settings yet (the memory port's defaults
    // answer the UI), a write lands in the file, a read answers it.
    let mut adapter = LiveAdapter::with_data_dir(repository.clone(), &dir);
    assert!(
        adapter.read_ui_settings().is_err(),
        "a fresh install has no ui settings"
    );
    assert_eq!(
        adapter.native_context_directory().unwrap(),
        dir.join("contexts").to_string_lossy()
    );
    let context_dir = datazen_ui_api::Setting::ContextDir {
        path: "/tmp/datazen-context-fixture".into(),
    };
    adapter.write_ui_setting(context_dir.clone()).unwrap();
    assert_eq!(
        adapter.native_context_directory().unwrap(),
        "/tmp/datazen-context-fixture"
    );
    adapter
        .write_ui_setting(datazen_ui_api::Setting::TablePageSize { rows: 50 })
        .unwrap();
    adapter
        .write_ui_setting(datazen_ui_api::Setting::Theme { dark: false })
        .unwrap();
    let settings = adapter.read_ui_settings().unwrap();
    assert!(settings.contains(&context_dir));
    assert!(settings.contains(&datazen_ui_api::Setting::TablePageSize { rows: 50 }));
    assert!(settings.contains(&datazen_ui_api::Setting::Theme { dark: false }));
    assert!(
        dir.join("settings.json").exists(),
        "the settings file exists"
    );

    // A fresh adapter over the same data dir sees them: persistence.
    let mut reopened = LiveAdapter::with_data_dir(repository.clone(), &dir);
    let settings = reopened.read_ui_settings().unwrap();
    assert!(settings.contains(&context_dir));
    assert!(settings.contains(&datazen_ui_api::Setting::TablePageSize { rows: 50 }));

    // The validation rules are the product's, not the store's: an
    // out-of-range page size is refused and nothing is written.
    let before = dir.join("settings.json");
    let before = std::fs::read_to_string(&before).unwrap();
    let error = reopened
        .write_ui_setting(datazen_ui_api::Setting::TablePageSize { rows: 999 })
        .unwrap_err();
    assert!(
        error.contains("1..=500"),
        "the refusal names the rule: {error}"
    );
    let after = std::fs::read_to_string(&dir.join("settings.json")).unwrap();
    assert_eq!(before, after, "a refused write changes nothing on disk");

    // Layout sizes (L1) land in the ui object's layout sub-object and
    // survive a reopen; a second write to the same region replaces in
    // place, another region coexists.
    let size = |key: &str, points: u32| datazen_ui_api::Setting::Layout {
        key: key.into(),
        value: points,
    };
    reopened
        .write_ui_setting(size("navigator-width", 280))
        .unwrap();
    reopened
        .write_ui_setting(size("navigator-width", 312))
        .unwrap();
    reopened
        .write_ui_setting(size("editor-height", 320))
        .unwrap();
    let settings = reopened.read_ui_settings().unwrap();
    assert!(settings.contains(&size("navigator-width", 312)));
    assert!(settings.contains(&size("editor-height", 320)));
    let mut fresh = LiveAdapter::with_data_dir(repository, &dir);
    assert!(
        fresh
            .read_ui_settings()
            .unwrap()
            .contains(&size("navigator-width", 312)),
        "the layout size survives a reopen"
    );

    // The shared validation refuses a bad layout key and a bad size, and
    // the file stays as it was.
    let before = std::fs::read_to_string(&dir.join("settings.json")).unwrap();
    let error = fresh.write_ui_setting(size("Navigator", 280)).unwrap_err();
    assert!(
        error.contains("layout key"),
        "the refusal names the rule: {error}"
    );
    let error = fresh
        .write_ui_setting(size("navigator-width", 0))
        .unwrap_err();
    assert!(
        error.contains("1..=10000"),
        "the refusal names the rule: {error}"
    );
    let after = std::fs::read_to_string(&dir.join("settings.json")).unwrap();
    assert_eq!(
        before, after,
        "a refused layout write changes nothing on disk"
    );
}
