use super::*;

#[test]
fn unknown_initial_sections_fall_back_to_general() {
    assert_eq!(parse_settings_section("appearance"), "appearance");
    assert_eq!(parse_settings_section("nope"), "general");
    assert_eq!(parse_settings_section(""), "general");
    let mut state = SettingsContentState::new();
    state.set_initial_section(Some("mcpClient"));
    assert_eq!(state.active_section, "mcpClient");
    state.set_initial_section(Some("nope"));
    assert_eq!(state.active_section, "general");
    state.set_initial_section(None);
    assert_eq!(state.active_section, "general");
}

#[test]
fn available_sections_follow_the_capabilities_set() {
    assert_eq!(available_sections(None).len(), 12);
    let web = crate::platform::capabilities::WEB_CAPABILITIES;
    let ids: Vec<&str> = available_sections(Some(&web))
        .into_iter()
        .map(|section| section.id)
        .collect();
    assert_eq!(
        ids,
        [
            "general",
            "appearance",
            "dataBrowsing",
            "editor",
            "behavior"
        ]
    );
    assert!(!updater_enabled(Some(&web)));
    assert!(updater_enabled(None));
    assert!(updater_enabled(Some(
        &crate::platform::capabilities::DESKTOP_CAPABILITIES
    )));
    assert!(!version_read_enabled(Some(&web)));
    assert!(version_read_enabled(None));
}

#[test]
fn the_language_options_dedup_by_value() {
    let packs = vec![
        ("zh-CN".to_owned(), "重复包".to_owned()),
        ("ja".to_owned(), "日本語".to_owned()),
    ];
    let extensions = vec![
        ("ja".to_owned(), "重複拡張".to_owned()),
        ("ko".to_owned(), "한국어".to_owned()),
    ];
    let options = language_options(&BUILTIN_LOCALE_OPTIONS, &packs, &extensions);
    assert_eq!(
        options,
        vec![
            ("en".to_owned(), "English".to_owned()),
            ("zh-CN".to_owned(), "简体中文".to_owned()),
            ("ja".to_owned(), "日本語".to_owned()),
            ("ko".to_owned(), "한국어".to_owned()),
        ]
    );
}

#[test]
fn keymap_shortcuts_resolve_custom_first() {
    assert_eq!(get_action_shortcut("execute", "default", &[]), "Mod-Enter");
    assert_eq!(get_action_shortcut("executeAll", "dbeaver", &[]), "Alt-x");
    assert_eq!(get_action_shortcut("newQuery", "navicat", &[]), "Mod-q");
    assert_eq!(
        get_action_shortcut(
            "newQuery",
            "navicat",
            &[("newQuery".to_owned(), "Ctrl-t".to_owned())]
        ),
        "Ctrl-t"
    );
    // An empty custom value does not shadow (React's `custom[action]`
    // truthiness check).
    assert_eq!(
        get_action_shortcut(
            "newQuery",
            "navicat",
            &[("newQuery".to_owned(), String::new())]
        ),
        "Mod-q"
    );
    // An unknown preset falls back to the default table.
    assert_eq!(get_action_shortcut("closeTab", "nope", &[]), "Mod-w");
}

#[test]
fn shortcut_display_and_normalize_round_trip() {
    assert_eq!(
        format_shortcut_for_display("Mod-Enter", false),
        "Ctrl+Enter"
    );
    assert_eq!(format_shortcut_for_display("Mod-Enter", true), "Cmd+Enter");
    assert_eq!(format_shortcut_for_display("Alt-x", true), "Option+X");
    assert_eq!(format_shortcut_for_display("Alt-x", false), "Alt+X");
    assert_eq!(
        format_shortcut_for_display("Mod-Shift-f", false),
        "Ctrl+Shift+F"
    );
    assert_eq!(normalize_shortcut_input("  cmd + enter "), "Mod-Enter");
    assert_eq!(normalize_shortcut_input("option - x"), "Alt-x");
    assert_eq!(normalize_shortcut_input("ctrl-shift-f"), "Ctrl-Shift-f");
    assert_eq!(normalize_shortcut_input(" mod - shift - f "), "Mod-Shift-f");
    assert_eq!(normalize_shortcut_input("Cmd-Enter"), "Mod-Enter");
    assert_eq!(normalize_shortcut_input("COMMAND-q"), "Mod-q");
    assert_eq!(normalize_shortcut_input("f3"), "F3");
    assert_eq!(normalize_shortcut_input("ctrl-f3"), "Ctrl-F3");
    // Non-canonical parts keep their spelling (the React
    // `return part` arm).
    assert_eq!(normalize_shortcut_input("Ctrl-q"), "Ctrl-q");
}

#[test]
fn apply_field_updates_the_mirror() {
    let mut state = SettingsContentState::new();
    assert!(state.apply_field(&SettingsField::DefaultPageSize(200)));
    assert_eq!(state.mirror.default_page_size, 200);
    // The pool input clamps to the 1..=100 range.
    state.apply_field(&SettingsField::ConnectionPoolSize(999));
    assert_eq!(state.mirror.connection_pool_size, 100);
    state.apply_field(&SettingsField::ConnectionPoolSize(0));
    assert_eq!(state.mirror.connection_pool_size, 1);
    state.apply_field(&SettingsField::ExtensionSetting {
        extension_id: "ext-a".to_owned(),
        key: "k".to_owned(),
        value: "v".to_owned(),
    });
    assert_eq!(
        state.mirror.extension_values("ext-a"),
        &[("k".to_owned(), "v".to_owned())]
    );
    state.apply_field(&SettingsField::ExtensionSetting {
        extension_id: "ext-a".to_owned(),
        key: "k2".to_owned(),
        value: "v2".to_owned(),
    });
    assert_eq!(state.mirror.extension_values("ext-a").len(), 2);
}

#[test]
fn editing_duplicate_settings_replaces_only_the_first_value_and_keeps_order() {
    let mut state = SettingsContentState::new();
    let pair = |value: &str| ("execute".to_owned(), value.to_owned());
    state.mirror.custom_keymap = vec![pair("first"), pair("second")];
    state.mirror.driver_settings = vec![("ext".into(), state.mirror.custom_keymap.clone())];
    let original = state.mirror.clone();
    state.apply_field(&SettingsField::CustomKeymapEdit {
        action: "execute",
        input: " ".into(),
    });
    state.apply_field(&SettingsField::ExtensionSetting {
        extension_id: "ext".into(),
        key: "execute".into(),
        value: "updated".into(),
    });
    assert_eq!(state.mirror.custom_keymap, [pair(""), pair("second")]);
    assert_eq!(
        state.mirror.extension_values("ext"),
        &[pair("updated"), pair("second")]
    );
    assert_eq!(
        original
            .with_extension_setting("ext", "execute", "updated")
            .driver_settings,
        state.mirror.driver_settings
    );
    assert_eq!(original.extension_values("ext")[0], pair("first"));
}

#[test]
fn result_limits_render_grouped() {
    assert_eq!(SettingsContentState::formatted_rows(1000), "1,000");
    assert_eq!(SettingsContentState::formatted_rows(50000), "50,000");
    assert_eq!(SettingsContentState::formatted_rows(500), "500");
}
