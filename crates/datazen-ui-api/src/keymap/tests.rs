use super::*;

fn custom(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

#[test]
fn action_and_preset_literals() {
    for (action, literal) in [
        (KeymapAction::Execute, "execute"),
        (KeymapAction::ExecuteAll, "executeAll"),
        (KeymapAction::NewQuery, "newQuery"),
        (KeymapAction::CloseTab, "closeTab"),
        (KeymapAction::SaveQuery, "saveQuery"),
        (KeymapAction::FormatSql, "formatSql"),
    ] {
        assert_eq!(action.as_str(), literal);
    }
    assert_eq!(KeymapPreset::Default.as_str(), "default");
    assert_eq!(KeymapPreset::parse("dbeaver"), Some(KeymapPreset::Dbeaver));
    assert_eq!(KeymapPreset::parse("unknown"), None);
}

#[test]
fn the_catalog_and_all_three_presets_are_exact() {
    assert_eq!(KEYMAP_ACTIONS.len(), 6);
    assert_eq!(
        KEYMAP_ACTIONS[0],
        (KeymapAction::Execute, "keymap.action.execute")
    );
    assert_eq!(KEYMAP_PRESETS.len(), 3);
    assert_eq!(
        get_action_shortcut(KeymapAction::ExecuteAll, "default", &BTreeMap::new()),
        "Mod-Shift-Enter"
    );
    assert_eq!(
        get_action_shortcut(KeymapAction::ExecuteAll, "dbeaver", &BTreeMap::new()),
        "Alt-x"
    );
    assert_eq!(
        get_action_shortcut(KeymapAction::NewQuery, "dbeaver", &BTreeMap::new()),
        "Ctrl-]"
    );
    assert_eq!(
        get_action_shortcut(KeymapAction::Execute, "navicat", &BTreeMap::new()),
        "Mod-r"
    );
    assert_eq!(
        get_action_shortcut(KeymapAction::FormatSql, "navicat", &BTreeMap::new()),
        "Mod-Shift-f"
    );
}

#[test]
fn custom_shortcuts_win_and_empty_custom_falls_back() {
    let overrides = custom(&[("execute", "F5")]);
    assert_eq!(
        get_action_shortcut(KeymapAction::Execute, "navicat", &overrides),
        "F5"
    );
    let empty = custom(&[("execute", "")]);
    assert_eq!(
        get_action_shortcut(KeymapAction::Execute, "navicat", &empty),
        "Mod-r"
    );
}

#[test]
fn native_snapshot_resolves_preset_and_custom_bindings() {
    let mut settings = NativeKeymapSettings {
        preset: KeymapPreset::Navicat,
        custom: custom(&[("saveQuery", "Alt-s")]),
    };

    assert_eq!(settings.binding(KeymapAction::Execute), "Mod-r");
    assert_eq!(settings.binding(KeymapAction::SaveQuery), "Alt-s");

    settings.preset = KeymapPreset::Dbeaver;
    assert_eq!(settings.binding(KeymapAction::ExecuteAll), "Alt-x");
    assert_eq!(
        NativeKeymapSettings::default().preset,
        KeymapPreset::Default
    );
}

#[test]
fn unknown_preset_falls_back_to_default() {
    assert_eq!(
        get_action_shortcut(KeymapAction::Execute, "mystery", &BTreeMap::new()),
        "Mod-Enter"
    );
}

#[test]
fn hook_and_code_mirror_formats() {
    assert_eq!(to_shortcut_hook_format("Mod-Shift-F12"), "mod+shift+f12");
    assert_eq!(to_code_mirror_key_format("mod+enter"), "Mod-Enter");
    assert_eq!(to_code_mirror_key_format("Ctrl-Shift-F"), "Ctrl-Shift-f");
    assert_eq!(to_code_mirror_key_format("esc"), "Escape");
    assert_eq!(to_code_mirror_key_format("f2"), "F2");
    assert_eq!(to_code_mirror_key_format("space"), "Space");
}

#[test]
fn mod_key_symbol_follows_the_platform() {
    assert_eq!(format_mod_key("macos"), "⌘");
    assert_eq!(format_mod_key("windows"), "Ctrl");
    assert_eq!(format_mod_key("unknown"), "Ctrl");
}

#[test]
fn display_format_is_injected_with_the_platform() {
    assert_eq!(
        format_shortcut_for_display("Mod-Alt-Enter", true),
        "Cmd+Option+Enter"
    );
    assert_eq!(
        format_shortcut_for_display("mod+alt+enter", false),
        "Ctrl+Alt+Enter"
    );
    assert_eq!(format_shortcut_for_display("shift+F3", false), "Shift+F3");
}

#[test]
fn shortcut_input_keeps_key_spelling_and_handles_platform_word_boundaries() {
    for (input, expected) in [
        ("  cmd  +   shift -   x ", "Mod-Shift-x"),
        ("Ctrl+   É", "Ctrl-É"),
        ("3cmd+f03", "3cmd-F03"),
        ("cmd_x+option", "cmd_x-Alt"),
        ("cmd中文+esc", "Mod中文-Escape"),
        ("option+ +enter", "Alt-Enter"),
    ] {
        assert_eq!(normalize_shortcut_input(input), expected);
    }
}

#[test]
fn shortcut_input_normalizes_platform_words_and_separators() {
    assert_eq!(
        normalize_shortcut_input(" Cmd + Shift - Enter "),
        "Mod-Shift-Enter"
    );
    assert_eq!(normalize_shortcut_input("Cmd + Option + F2"), "Mod-Alt-F2");
    assert_eq!(normalize_shortcut_input("esc"), "Escape");
    assert_eq!(normalize_shortcut_input("custom-pAst"), "custom-pAst");
}
