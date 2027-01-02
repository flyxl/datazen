
use serde_json::Value;

use crate::types::client_settings::{SettingsThemePreference, ThemePreferenceMode};

pub type ThemePreference = SettingsThemePreference;

pub type ThemeMode = ThemePreferenceMode;

pub const DEFAULT_THEME_PREFERENCE: ThemePreference = SettingsThemePreference {
    mode: ThemePreferenceMode::Dark,
    pack_id: None,
};

const MODES: [ThemePreferenceMode; 3] = [
    ThemePreferenceMode::Light,
    ThemePreferenceMode::Dark,
    ThemePreferenceMode::System,
];

fn is_mode(candidate: &str) -> Option<ThemePreferenceMode> {
    MODES.into_iter().find(|mode| mode.as_str() == candidate)
}

pub fn normalize_theme_preference(input: &Value) -> ThemePreference {
    if let Value::String(mode) = input {
        if let Some(mode) = is_mode(mode) {
            return SettingsThemePreference {
                mode,
                pack_id: None,
            };
        }
    }
    if let Value::Object(obj) = input {
        if let Some(Value::String(mode)) = obj.get("mode") {
            if let Some(mode) = is_mode(mode) {
                let pack_id = match obj.get("packId") {
                    Some(Value::String(pack)) if !pack.is_empty() => Some(pack.clone()),
                    _ => None,
                };
                return SettingsThemePreference { mode, pack_id };
            }
        }
    }
    DEFAULT_THEME_PREFERENCE
}

#[cfg(test)]
mod tests;
