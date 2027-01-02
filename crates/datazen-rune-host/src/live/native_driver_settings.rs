use std::path::Path;
use std::sync::{Arc, Mutex};

use datazen_ui_api::{NativeDriverSettingsChoice, NativeDriverSettingsContribution};
use serde_json::Value;

pub(super) fn admitted_contribution(engine: &str) -> Option<NativeDriverSettingsContribution> {
    use datazen_driver_bundle::settings::{Kind, SECTIONS};
    use datazen_ui_api::{NativeDriverSettingsCapability, NativeDriverSettingsOption};
    use std::sync::LazyLock;

    static OPTIONS: LazyLock<Vec<Vec<NativeDriverSettingsOption>>> = LazyLock::new(|| {
        SECTIONS
            .iter()
            .flat_map(|section| section.fields)
            .map(|field| match field.kind {
                Kind::Boolean => Vec::new(),
                Kind::Choice { options, .. } => options
                    .iter()
                    .map(|&(value, label_key)| NativeDriverSettingsOption { value, label_key })
                    .collect(),
            })
            .collect()
    });
    static ENTRIES: LazyLock<Vec<NativeDriverSettingsCapability>> = LazyLock::new(|| {
        SECTIONS
            .iter()
            .flat_map(|section| section.fields)
            .zip(OPTIONS.iter())
            .map(|(field, options)| {
                let (boolean_setting_key, choice) = match field.kind {
                    Kind::Boolean => (Some(field.key), None),
                    Kind::Choice { default, .. } => (
                        None,
                        Some(NativeDriverSettingsChoice {
                            setting_key: field.key,
                            default_value: default,
                            options,
                        }),
                    ),
                };
                NativeDriverSettingsCapability {
                    label_key: field.label,
                    status_key: field.description,
                    boolean_setting_key,
                    choice,
                }
            })
            .collect()
    });
    let mut remaining = ENTRIES.as_slice();
    for section in SECTIONS {
        let (entries, rest) = remaining.split_at(section.fields.len());
        if section.driver_id == engine {
            return Some(NativeDriverSettingsContribution {
                driver_id: section.driver_id,
                label: section.label,
                entries,
            });
        }
        remaining = rest;
    }
    None
}

#[derive(Clone, Copy)]
enum DeclaredSetting {
    Boolean,
    Choice(NativeDriverSettingsChoice),
}

fn declared_setting(
    contributions: &[NativeDriverSettingsContribution],
    driver_id: &str,
    setting_key: &str,
) -> Option<DeclaredSetting> {
    contributions
        .iter()
        .find(|contribution| contribution.driver_id == driver_id)?
        .entries
        .iter()
        .find_map(|entry| {
            if entry.boolean_setting_key == Some(setting_key) {
                Some(DeclaredSetting::Boolean)
            } else {
                entry
                    .choice
                    .filter(|choice| choice.setting_key == setting_key)
                    .map(DeclaredSetting::Choice)
            }
        })
}

pub(crate) fn read(
    contributions: &[NativeDriverSettingsContribution],
    document: &Arc<Mutex<Value>>,
    driver_id: &str,
    setting_key: &str,
) -> Result<Option<Value>, String> {
    if declared_setting(contributions, driver_id, setting_key).is_none() {
        return Err("This driver setting is not available in the current build.".into());
    }
    let document = document
        .lock()
        .map_err(|_| "Driver settings are temporarily unavailable.")?;
    Ok(document
        .get("driverSettings")
        .and_then(|all| all.get(driver_id))
        .and_then(|driver| driver.get(setting_key))
        .cloned())
}

pub(crate) fn write(
    contributions: &[NativeDriverSettingsContribution],
    data_dir: &Path,
    document: &Arc<Mutex<Value>>,
    driver_id: &str,
    setting_key: &str,
    value: Value,
) -> Result<(), String> {
    let value = match declared_setting(contributions, driver_id, setting_key) {
        Some(DeclaredSetting::Boolean) => Value::Bool(
            value
                .as_bool()
                .ok_or_else(|| "This driver setting requires a boolean value.".to_owned())?,
        ),
        Some(DeclaredSetting::Choice(choice)) => {
            let selected = value.as_str().ok_or_else(|| {
                "This driver setting requires one of its declared text values.".to_owned()
            })?;
            if !choice.options.iter().any(|option| option.value == selected) {
                return Err(
                    "This driver setting value is not available in the current build.".into(),
                );
            }
            Value::String(selected.to_owned())
        }
        None => {
            return Err("This driver setting is not available in the current build.".into());
        }
    };
    save_nested_settings(
        data_dir,
        document,
        |object| put_nested_setting(object, driver_id, setting_key, value.clone()),
        || datazen_driver_bundle::settings::committed(driver_id, setting_key, &value),
    )
}

pub(super) fn put_nested_setting(
    object: &mut serde_json::Map<String, Value>,
    namespace: &str,
    key: &str,
    value: Value,
) -> Result<(), &'static str> {
    let all = object
        .entry("driverSettings")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or("Driver settings are invalid.")?;
    let bag = all
        .entry(namespace.to_owned())
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or("Driver settings are invalid.")?;
    bag.insert(key.to_owned(), value);
    Ok(())
}

pub(super) fn save_nested_settings(
    data_dir: &Path,
    document: &Arc<Mutex<Value>>,
    edit: impl FnOnce(&mut serde_json::Map<String, Value>) -> Result<(), &'static str>,
    after_commit: impl FnOnce(),
) -> Result<(), String> {
    let mut cache = document
        .lock()
        .map_err(|_| "Driver settings are temporarily unavailable.")?;
    let repository =
        crate::settings::FileSettingsRepository::open(&crate::settings::settings_path(data_dir));
    let stored = repository
        .update_strict(edit)
        .map_err(|_| "The driver setting could not be saved; the previous value was kept.")?;
    *cache = stored;
    after_commit();
    Ok(())
}

pub(super) fn initialize(document: &Mutex<Value>) {
    let settings = document.lock().ok();
    datazen_driver_bundle::settings::initialize(
        settings.as_deref().and_then(|s| s.get("driverSettings")),
    );
}

#[cfg(test)]
mod tests;
