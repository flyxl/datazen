//! Persist and apply the small set of driver settings admitted by Native.
//!
//! Each field is exposed only when the live registry supplied a matching
//! contribution. Updates merge into the latest settings document so an
//! unrelated driver preference is preserved.

use std::path::Path;
use std::sync::{Arc, Mutex};

use datazen_ui_api::{NativeDriverSettingsChoice, NativeDriverSettingsContribution};
use serde_json::Value;

/// Project registered metadata once. The view contract borrows immutable
/// slices, so the option lists must live as long as the fields referring to them.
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
    let mut cache = document
        .lock()
        .map_err(|_| "Driver settings are temporarily unavailable.")?;
    let repository =
        crate::settings::FileSettingsRepository::open(&crate::settings::settings_path(data_dir));
    let stored = repository
        .update_strict(|object| {
            let all = object
                .entry("driverSettings")
                .or_insert_with(|| serde_json::json!({}))
                .as_object_mut()
                .ok_or("Driver settings are invalid.")?;
            let driver = all
                .entry(driver_id.to_owned())
                .or_insert_with(|| serde_json::json!({}))
                .as_object_mut()
                .ok_or("Driver settings are invalid.")?;
            driver.insert(setting_key.to_owned(), value.clone());
            Ok(())
        })
        .map_err(|_| "The driver setting could not be saved; the previous value was kept.")?;
    *cache = stored;

    datazen_driver_bundle::settings::committed(driver_id, setting_key, &value);
    Ok(())
}

pub(super) fn initialize(document: &Mutex<Value>) {
    let settings = document.lock().ok();
    datazen_driver_bundle::settings::initialize(
        settings.as_deref().and_then(|s| s.get("driverSettings")),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{
        NativeDriverSettingsCapability, NativeDriverSettingsChoice,
        NativeDriverSettingsContribution, NativeDriverSettingsOption,
    };

    static ROUTING_OPTIONS: &[NativeDriverSettingsOption] = &[
        NativeDriverSettingsOption {
            value: "auto",
            label_key: "auto",
        },
        NativeDriverSettingsOption {
            value: "pinnedNode",
            label_key: "pinned",
        },
    ];
    static ENTRIES: &[NativeDriverSettingsCapability] = &[
        NativeDriverSettingsCapability {
            label_key: "settings.extensions.native.flush",
            status_key: "settings.extensions.native.flushDescription",
            boolean_setting_key: Some("allowFlush"),
            choice: None,
        },
        NativeDriverSettingsCapability {
            label_key: "settings.extensions.native.clusterRouting",
            status_key: "settings.extensions.native.clusterRoutingDescription",
            boolean_setting_key: None,
            choice: Some(NativeDriverSettingsChoice {
                setting_key: "clusterRouting",
                default_value: "auto",
                options: ROUTING_OPTIONS,
            }),
        },
    ];
    static CONTRIBUTIONS: &[NativeDriverSettingsContribution] =
        &[NativeDriverSettingsContribution {
            driver_id: "redis",
            label: "Redis",
            entries: ENTRIES,
        }];

    #[test]
    fn declared_boolean_setting_persists_and_keeps_other_driver_values() {
        let root = tempfile::tempdir().unwrap();
        let data_dir = root.path();
        let path = crate::settings::settings_path(data_dir);
        std::fs::write(
            &path,
            r#"{"driverSettings":{"redis":{"clusterRouting":"auto"},"other":{"kept":true}}}"#,
        )
        .unwrap();
        let document = Arc::new(Mutex::new(
            serde_json::from_str::<Value>(&std::fs::read_to_string(&path).unwrap()).unwrap(),
        ));

        write(
            CONTRIBUTIONS,
            data_dir,
            &document,
            "redis",
            "allowFlush",
            Value::Bool(true),
        )
        .unwrap();

        let saved: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(saved["driverSettings"]["redis"]["allowFlush"], true);
        assert_eq!(saved["driverSettings"]["redis"]["clusterRouting"], "auto");
        assert_eq!(saved["driverSettings"]["other"]["kept"], true);
        assert_eq!(
            read(CONTRIBUTIONS, &document, "redis", "allowFlush").unwrap(),
            Some(Value::Bool(true))
        );
        assert_eq!(
            datazen_driver_bundle::settings::effective_boolean("redis", "allowFlush"),
            Some(true)
        );
    }

    #[test]
    fn declared_choice_persists_and_rejects_values_outside_its_schema() {
        let root = tempfile::tempdir().unwrap();
        let data_dir = root.path();
        let path = crate::settings::settings_path(data_dir);
        std::fs::write(&path, r#"{"driverSettings":{"redis":{"allowFlush":true}}}"#).unwrap();
        let document = Arc::new(Mutex::new(
            serde_json::from_str::<Value>(&std::fs::read_to_string(&path).unwrap()).unwrap(),
        ));

        write(
            CONTRIBUTIONS,
            data_dir,
            &document,
            "redis",
            "clusterRouting",
            Value::String("pinnedNode".into()),
        )
        .unwrap();
        assert_eq!(
            read(CONTRIBUTIONS, &document, "redis", "clusterRouting").unwrap(),
            Some(Value::String("pinnedNode".into()))
        );

        let before = std::fs::read(&path).unwrap();
        assert!(write(
            CONTRIBUTIONS,
            data_dir,
            &document,
            "redis",
            "clusterRouting",
            Value::String("unknown".into()),
        )
        .is_err());
        assert_eq!(std::fs::read(path).unwrap(), before);
        assert_eq!(
            document.lock().unwrap()["driverSettings"]["redis"]["allowFlush"],
            true
        );
    }

    #[test]
    fn admitted_redis_contribution_exposes_and_persists_cluster_routing() {
        let root = tempfile::tempdir().unwrap();
        let data_dir = root.path();
        let path = crate::settings::settings_path(data_dir);
        std::fs::write(
            &path,
            r#"{"driverSettings":{"redis":{"allowFlush":true},"other":{"kept":7}}}"#,
        )
        .unwrap();
        let document = Arc::new(Mutex::new(
            serde_json::from_slice::<Value>(&std::fs::read(&path).unwrap()).unwrap(),
        ));
        let contribution = admitted_contribution("redis")
            .expect("the admitted Redis driver exposes its settings contribution");
        assert!(admitted_contribution("sqlite").is_none());
        let contributions = std::slice::from_ref(&contribution);

        let choice = contribution.entries[1]
            .choice
            .expect("cluster routing is a declared typed choice");
        assert_eq!(choice.setting_key, "clusterRouting");
        assert_eq!(choice.default_value, "auto");
        assert_eq!(
            choice
                .options
                .iter()
                .map(|option| option.value)
                .collect::<Vec<_>>(),
            ["auto", "pinnedNode"]
        );
        assert_eq!(
            read(contributions, &document, "redis", "clusterRouting").unwrap(),
            None
        );

        write(
            contributions,
            data_dir,
            &document,
            "redis",
            "clusterRouting",
            Value::String("pinnedNode".into()),
        )
        .unwrap();

        assert_eq!(
            read(contributions, &document, "redis", "clusterRouting").unwrap(),
            Some(Value::String("pinnedNode".into()))
        );
        let saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["driverSettings"]["redis"]["allowFlush"], true);
        assert_eq!(saved["driverSettings"]["other"]["kept"], 7);
        assert_eq!(
            saved["driverSettings"]["redis"]["clusterRouting"],
            "pinnedNode"
        );

        let before_invalid_write = std::fs::read(&path).unwrap();
        assert!(write(
            contributions,
            data_dir,
            &document,
            "redis",
            "clusterRouting",
            Value::String("unknown".into()),
        )
        .is_err());
        assert_eq!(std::fs::read(path).unwrap(), before_invalid_write);
    }

    #[test]
    fn undeclared_fields_and_non_boolean_values_are_rejected_without_writes() {
        let root = tempfile::tempdir().unwrap();
        let data_dir = root.path();
        let path = crate::settings::settings_path(data_dir);
        let document = Arc::new(Mutex::new(serde_json::json!({})));

        assert!(write(
            CONTRIBUTIONS,
            data_dir,
            &document,
            "redis",
            "unknownSetting",
            Value::String("pinnedNode".into()),
        )
        .is_err());
        assert!(write(
            CONTRIBUTIONS,
            data_dir,
            &document,
            "unknown",
            "allowFlush",
            Value::Bool(true),
        )
        .is_err());
        assert!(write(
            CONTRIBUTIONS,
            data_dir,
            &document,
            "redis",
            "allowFlush",
            Value::String("true".into()),
        )
        .is_err());
        assert!(!path.exists());
        assert_eq!(
            read(CONTRIBUTIONS, &document, "unknown", "allowFlush").unwrap_err(),
            "This driver setting is not available in the current build."
        );
    }
}
