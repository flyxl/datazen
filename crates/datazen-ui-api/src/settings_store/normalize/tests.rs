use serde_json::json;

use super::*;

#[test]
fn language_normalization_canonicalizes_builtins_and_preserves_packs() {
    assert_eq!(normalize_settings_language(""), "en");
    assert_eq!(normalize_settings_language("en_US"), "en");
    assert_eq!(normalize_settings_language(" zh "), "zh-CN");
    assert_eq!(normalize_settings_language("zh_TW"), "zh-CN");
    assert_eq!(normalize_settings_language("ja-JP"), "ja-JP");
    assert_eq!(resolve_ui_language("de-DE"), "de-DE");
}

#[test]
fn loaded_settings_fill_defaults_and_normalize_special_fields() {
    let settings = normalize_loaded_settings(&json!({
        "language": "zh",
        "theme": { "mode": "light", "packId": "" },
        "connectionPoolSize": 7,
        "monitor": { "refreshSec": 10 }
    }));
    assert_eq!(settings["language"], "zh-CN");
    assert_eq!(settings["theme"]["mode"], "light");
    assert!(settings["theme"]["packId"].is_null());
    assert_eq!(settings["connectionPoolSize"], 7);
    assert_eq!(settings["monitor"]["refreshSec"], 10);
    assert_eq!(settings["queryResultLimit"], 5000);
    assert_eq!(settings["valuePresentation"]["version"], 1);
}

#[test]
fn value_presentation_parsing_is_tolerant() {
    assert_eq!(parse_stored_value_presentation(None)["version"], 1);
    assert_eq!(
        parse_stored_value_presentation(Some(&json!(null)))["renderers"],
        json!({})
    );
    let unknown = parse_stored_value_presentation(Some(&json!({"version": 2, "rules": [1]})));
    assert_eq!(unknown["version"], 2);
    assert_eq!(unknown["rules"], json!([1]));
}

#[test]
fn revision_changes_only_when_json_changes() {
    let value = json!({"version": 1});
    assert_eq!(next_value_presentation_revision(&value, &value, 4), 4);
    assert_eq!(
        next_value_presentation_revision(&value, &json!({"version": 2}), 4),
        5
    );
}

#[test]
fn unknown_version_requires_a_numeric_non_one_version() {
    assert!(is_unknown_version_value_presentation(Some(
        &json!({"version": 2})
    )));
    assert!(!is_unknown_version_value_presentation(Some(
        &json!({"version": 1})
    )));
    assert!(!is_unknown_version_value_presentation(Some(
        &json!({"version": "2"})
    )));
    assert!(!is_unknown_version_value_presentation(Some(&json!([]))));
    assert!(!is_unknown_version_value_presentation(None));
}
