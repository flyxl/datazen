//! The formal native Editor may reset a complete supported default keymap.
//! Never clear unsupported or imported bindings just to imitate the button.

use datazen_ui_api::{NativeExecuteShortcut, NativeNewQueryShortcut};
use serde_json::{Map, Value};

use super::LiveAdapter;

const CHANGED: &str = "The saved shortcuts changed or are not fully supported.";
const FAILURE: &str = "Could not reset the saved shortcuts.";

fn resettable(map: &Map<String, Value>, formatter: bool) -> Option<&Value> {
    if map.get("keymapPreset").is_some_and(|value| value.as_str() != Some("default")) {
        return None;
    }
    let raw = map.get("customKeymap")?;
    let values = raw.as_object()?;
    if values.is_empty() || values.len() > 3 {
        return None;
    }
    values.iter().all(|(action, raw)| {
        let Some(chord) = raw.as_str() else { return false };
        if chord.is_empty() || chord.len() > 64 || chord.chars().any(char::is_control) {
            return false;
        }
        match action.as_str() {
            "execute" => NativeExecuteShortcut::from_wire(chord).is_some(),
            "newQuery" => NativeNewQueryShortcut::from_wire(chord).is_some(),
            "formatSql" => formatter && datazen_ui::native_format_shortcut_is_recognized(chord),
            _ => false,
        }
    }).then_some(raw)
}

impl LiveAdapter {
    fn reset_formatter_available(&self) -> bool {
        #[cfg(feature = "native-sql-formatter")]
        { self.native_sql_formatter.is_some() }
        #[cfg(not(feature = "native-sql-formatter"))]
        { false }
    }

    pub(super) fn can_reset_owned_shortcuts(&self) -> bool {
        self.settings_document.lock().ok().is_some_and(|document| {
            document.as_object().and_then(|map| resettable(map, self.reset_formatter_available())).is_some()
        })
    }

    pub(super) fn reset_owned_shortcuts(&mut self) -> Result<(), String> {
        let formatter = self.reset_formatter_available();
        let path = crate::settings::settings_path(&self.data_dir);
        let repository = crate::settings::FileSettingsRepository::open(&path);
        let mut cache = self.settings_document.lock().map_err(|_| FAILURE)?;
        let current = cache.as_object().ok_or(CHANGED)?;
        let expected = resettable(current, formatter).ok_or(CHANGED)?.clone();
        let expected_preset = current.get("keymapPreset").cloned();
        let mut stale = false;
        let stored = repository.update_strict(|latest| {
            if latest.get("keymapPreset") != expected_preset.as_ref()
                || resettable(latest, formatter) != Some(&expected)
            {
                stale = true;
                return Err(CHANGED);
            }
            latest.insert("customKeymap".into(), Value::Object(Map::new()));
            Ok(())
        }).map_err(|_| if stale { CHANGED } else { FAILURE })?;
        *cache = stored;
        Ok(())
    }
}
