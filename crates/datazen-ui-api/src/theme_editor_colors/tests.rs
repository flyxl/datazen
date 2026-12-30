use super::*;

#[test]
fn preset_table_ids_labels_and_theme_id_validation() {
    assert_eq!(SQL_SYNTAX_PRESETS.len(), 7);
    assert_eq!(SQL_SYNTAX_PRESETS[0].id, "default");
    assert_eq!(SQL_SYNTAX_PRESETS[6].id, "github-dark");
    assert!(is_sql_syntax_theme_id(Some("monokai")));
    assert!(!is_sql_syntax_theme_id(Some("nope")));
    assert!(!is_sql_syntax_theme_id(None));
}

#[test]
fn default_preset_applies_mode_specific_extended_colors() {
    let preset = SqlSyntaxPreset::resolve("default");
    let dark = preset.palette(true);
    assert_eq!(dark.get("typeName"), Some("#e5c07b"));
    assert_eq!(dark.get("propertyName"), Some("#61afef"));
    assert_eq!(dark.get("variableName"), Some("#e06c75"));
    assert_eq!(dark.get("name"), Some("#abb2bf"));
    assert_eq!(dark.get("keyword"), Some("#93c5fd"));

    let light = preset.palette(false);
    assert_eq!(light.get("typeName"), Some("#b45309"));
    assert_eq!(light.get("name"), Some("#111827"));
}

#[test]
fn named_presets_distinguish_overrides_from_unset_slots() {
    let dark = SqlSyntaxPreset::resolve("vscode-dark").palette(true);
    assert_eq!(dark.get("keyword"), Some("#569cd6"));
    assert_eq!(dark.get("selection"), Some("rgba(38, 79, 120, 0.5)"));
    assert_eq!(dark.get("typeName"), Some("#4EC9B0"));
    assert_eq!(dark.get("background"), None);

    let dark = SqlSyntaxPreset::resolve("monokai").palette(true);
    assert_eq!(dark.get("background"), Some("#272822"));
    assert_eq!(dark.get("variableName"), Some("#f8f8f2"));

    let fallback = SqlSyntaxPreset::resolve("nope");
    assert_eq!(fallback, &SQL_SYNTAX_PRESETS[0]);
    assert_eq!(fallback.dark.get("comment"), Some("#9ca3af"));
    assert_eq!(fallback.dark.get("typeName"), Some("#e5c07b"));
}

#[test]
fn crate_root_surface_is_reexported() {
    let _ = crate::is_sql_syntax_theme_id;
    assert_eq!(crate::SQL_SYNTAX_PRESETS.len(), 7);
    let _: Option<crate::SqlSyntaxPreset> = None;
    let _: Option<crate::Palette> = None;
}
