use std::path::Path;
use std::sync::{Arc, Mutex};

use datazen_ui_api::{NativeEditorFeature, NativeEditorFeaturePreference as Preference};
use serde_json::{Map, Value};

use super::native_driver_settings::{put_nested_setting, save_nested_settings};
use crate::settings::{settings_path, FileSettingsRepository};

const CURRENT: &str = "sql-editor-pro";
const LEGACY: &str = "sql-editor-enhanced";
const INVALID: &str = "The editor feature settings are invalid or unavailable.";

fn key(feature: NativeEditorFeature) -> &'static str {
    match feature {
        NativeEditorFeature::PasteAsIn => "pasteAsIn",
    }
}

fn object_member<'a>(
    root: &'a Map<String, Value>,
    key: &str,
) -> Result<Option<&'a Map<String, Value>>, &'static str> {
    root.get(key)
        .map(|v| v.as_object().ok_or(INVALID))
        .transpose()
}

fn bags(
    root: &Map<String, Value>,
) -> Result<(Option<&Map<String, Value>>, Option<&Map<String, Value>>), &'static str> {
    if root.contains_key("plugin_settings") || root.contains_key("wapp_settings") {
        return Err(INVALID);
    }
    let Some(all) = object_member(root, "driverSettings")? else {
        return Ok((None, None));
    };
    Ok((object_member(all, CURRENT)?, object_member(all, LEGACY)?))
}

fn flag(bag: Option<&Map<String, Value>>, key: &str) -> Result<Option<bool>, &'static str> {
    bag.and_then(|bag| bag.get(key))
        .map(|v| v.as_bool().ok_or(INVALID))
        .transpose()
}

fn preference(
    root: &Map<String, Value>,
    feature: NativeEditorFeature,
) -> Result<Preference, &'static str> {
    let (current, legacy) = bags(root)?;
    let key = key(feature);
    let current = flag(current, key)?;
    let legacy = flag(legacy, key)?;
    Ok(match (current, legacy) {
        (Some(a), Some(b)) if a != b => Preference::Conflict,
        (Some(value), _) | (_, Some(value)) => Preference::Value(value),
        (None, None) => Preference::Missing,
    })
}

pub(super) fn read(data_dir: &Path, feature: NativeEditorFeature) -> Result<Preference, String> {
    let document = FileSettingsRepository::open(&settings_path(data_dir))
        .strict_document()
        .map_err(|_| INVALID.to_owned())?;
    preference(document.as_object().ok_or(INVALID)?, feature).map_err(str::to_owned)
}

pub(super) fn write(
    data_dir: &Path,
    document: &Arc<Mutex<Value>>,
    feature: NativeEditorFeature,
    enabled: bool,
) -> Result<(), String> {
    save_nested_settings(
        data_dir,
        document,
        |root| {
            preference(root, feature)?;
            let sync_legacy = bags(root)?.1.is_some();
            put_nested_setting(root, CURRENT, key(feature), Value::Bool(enabled))?;
            if sync_legacy {
                put_nested_setting(root, LEGACY, key(feature), Value::Bool(enabled))?;
            }
            Ok(())
        },
        || {},
    )
    .map_err(|_| INVALID.to_owned())
}

#[cfg(test)]
mod tests;
