use super::*;

fn pref(mode: ThemePreferenceMode, pack_id: Option<&str>) -> ThemePreference {
    SettingsThemePreference {
        mode,
        pack_id: pack_id.map(str::to_owned),
    }
}

/// The React suite (`__tests__/theme.test.ts`) ports below.
#[test]
fn migrates_legacy_string() {
    assert_eq!(
        normalize_theme_preference(&serde_json::json!("dark")),
        pref(ThemePreferenceMode::Dark, None)
    );
    assert_eq!(
        normalize_theme_preference(&serde_json::json!("light")),
        pref(ThemePreferenceMode::Light, None)
    );
    assert_eq!(
        normalize_theme_preference(&serde_json::json!("system")),
        pref(ThemePreferenceMode::System, None)
    );
}

#[test]
fn keeps_object_shape() {
    assert_eq!(
        normalize_theme_preference(&serde_json::json!({
            "mode": "light",
            "packId": "community.slate-blue"
        })),
        pref(ThemePreferenceMode::Light, Some("community.slate-blue"))
    );
}

#[test]
fn falls_back_on_garbage() {
    assert_eq!(
        normalize_theme_preference(&serde_json::json!(null)),
        DEFAULT_THEME_PREFERENCE
    );
    assert_eq!(
        normalize_theme_preference(&serde_json::json!({ "mode": "neon" })),
        DEFAULT_THEME_PREFERENCE
    );
}

/// Beyond the React suite — the normalizer's object arms the suite does
/// not reach: an empty-string packId dies (the `length > 0` leg) and a
/// non-string packId dies too.
#[test]
fn an_empty_or_non_string_pack_id_becomes_none() {
    assert_eq!(
        normalize_theme_preference(&serde_json::json!({
            "mode": "dark",
            "packId": ""
        })),
        pref(ThemePreferenceMode::Dark, None)
    );
    assert_eq!(
        normalize_theme_preference(&serde_json::json!({
            "mode": "dark",
            "packId": 7
        })),
        pref(ThemePreferenceMode::Dark, None)
    );
}

/// The default's own literal: dark, no pack — the pin the fallback
/// tests lean on.
#[test]
fn the_default_is_dark_with_no_pack() {
    assert_eq!(DEFAULT_THEME_PREFERENCE.mode, ThemePreferenceMode::Dark);
    assert_eq!(DEFAULT_THEME_PREFERENCE.pack_id, None);
}
