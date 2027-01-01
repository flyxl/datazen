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
