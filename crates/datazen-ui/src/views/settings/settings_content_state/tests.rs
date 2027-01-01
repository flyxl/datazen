use super::*;
use datazen_ui_api::{get_action_shortcut, normalize_shortcut_input, KeymapPreset};
use std::collections::BTreeMap;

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
    let empty = BTreeMap::new();
    assert_eq!(get_action_shortcut(KeymapAction::Execute, "default", &empty), "Mod-Enter");
    assert_eq!(get_action_shortcut(KeymapAction::ExecuteAll, "dbeaver", &empty), "Alt-x");
    assert_eq!(get_action_shortcut(KeymapAction::NewQuery, "navicat", &empty), "Mod-q");
    assert_eq!(
        get_action_shortcut(KeymapAction::NewQuery, "navicat", &BTreeMap::from([
            ("newQuery".to_owned(), "Ctrl-t".to_owned())])),
        "Ctrl-t"
    );
    assert_eq!(
        get_action_shortcut(KeymapAction::NewQuery, "navicat", &BTreeMap::from([
            ("newQuery".to_owned(), String::new())])),
        "Mod-q"
    );
    assert_eq!(get_action_shortcut(KeymapAction::CloseTab, "nope", &empty), "Mod-w");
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
    assert!(state.apply_field(&SettingsField::Language("zh-CN".to_owned())));
    assert!(state.apply_field(&SettingsField::ConfirmOnDelete(false)));
    assert!(state.apply_field(&SettingsField::LogPath("/isolated/logs".to_owned())));
    assert_eq!(state.mirror.language, "zh-CN");
    assert!(!state.mirror.confirm_on_delete);
    assert_eq!(state.mirror.log_path, "/isolated/logs");
}

#[test]
fn keymap_drafts_read_typed_settings_without_mutating_other_drafts_or_the_source() {
    let mut state = SettingsContentState::new();
    state.pool_size_edit = TextEdit::new("17");
    state.log_path_edit = TextEdit::new("/pending/path");
    let settings = NativeKeymapSettings {
        preset: KeymapPreset::Navicat,
        custom: BTreeMap::from([
            ("execute".to_owned(), "Ctrl-t".to_owned()),
            ("newQuery".to_owned(), String::new()),
            ("futureAction".to_owned(), "F8".to_owned()),
        ]),
    };
    let original = settings.clone();
    state.sync_keymap_edits(&settings, false);
    assert_eq!(state.keymap_edit(KeymapAction::Execute).text, "Ctrl+T");
    assert_eq!(state.keymap_edit(KeymapAction::NewQuery).text, "Ctrl+Q");
    assert_eq!(state.pool_size_edit.text, "17");
    assert_eq!(state.log_path_edit.text, "/pending/path");
    assert_eq!(settings, original);
    state.sync_keymap_edits(&settings, true);
    assert_eq!(state.keymap_edit(KeymapAction::NewQuery).text, "Cmd+Q");
    assert_eq!(settings, original);
}

#[test]
fn result_limits_render_grouped() {
    assert_eq!(SettingsContentState::formatted_rows(1000), "1,000");
    assert_eq!(SettingsContentState::formatted_rows(50000), "50,000");
    assert_eq!(SettingsContentState::formatted_rows(500), "500");
}
