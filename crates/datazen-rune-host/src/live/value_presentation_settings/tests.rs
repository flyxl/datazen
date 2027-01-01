use super::*;

fn column_update(value: Option<Value>) -> NativeValuePresentationUpdate {
    NativeValuePresentationUpdate {
        timestamp_renderer: None,
        rules: None,
        column_override: Some(NativeColumnPresentationOverrideUpdate {
            connection_id: "connection-1".to_owned(),
            database: Some("db".to_owned()),
            namespace: Some("public".to_owned()),
            table: "events".to_owned(),
            column: "created_at".to_owned(),
            override_value: value,
        }),
    }
}

#[test]
fn updates_one_column_and_preserves_other_settings_and_unknown_fields() {
    let update = column_update(Some(json!({ "mode": "raw" })));
    let key = update
        .column_override
        .as_ref()
        .and_then(|column| column_override_key(column).ok())
        .unwrap_or_default();
    let mut overrides = Map::new();
    overrides.insert("other-key".to_owned(), json!({ "mode": "raw" }));
    let mut presentation = Map::new();
    presentation.insert("version".to_owned(), json!(1));
    presentation.insert(
        "renderers".to_owned(),
        json!({ "other": { "enabled": true, "options": { "keep": 7 } } }),
    );
    presentation.insert("rules".to_owned(), json!([{ "name": "existing" }]));
    presentation.insert("columnOverrides".to_owned(), Value::Object(overrides));
    presentation.insert("futureField".to_owned(), json!({ "keep": true }));
    let mut document = Map::new();
    document.insert("valuePresentation".to_owned(), Value::Object(presentation));
    document.insert("unrelatedSetting".to_owned(), json!("kept"));

    assert!(apply_update(&mut document, &update).is_ok_and(|changed| changed));
    let saved = &document["valuePresentation"];
    assert_eq!(saved["columnOverrides"][key]["mode"], "raw");
    assert_eq!(saved["columnOverrides"]["other-key"]["mode"], "raw");
    assert_eq!(saved["renderers"]["other"]["options"]["keep"], 7);
    assert_eq!(saved["rules"][0]["name"], "existing");
    assert_eq!(saved["futureField"]["keep"], true);
    assert_eq!(document["unrelatedSetting"], "kept");
}

#[test]
fn clears_only_the_named_column_and_refuses_unknown_versions_and_cap_overflow() {
    let update = column_update(None);
    let key = update
        .column_override
        .as_ref()
        .and_then(|column| column_override_key(column).ok())
        .unwrap_or_default();
    let mut overrides = Map::new();
    overrides.insert(key.clone(), json!({ "mode": "raw" }));
    overrides.insert("other-key".to_owned(), json!({ "mode": "raw" }));
    let mut presentation = Map::new();
    presentation.insert("version".to_owned(), json!(1));
    presentation.insert("renderers".to_owned(), json!({}));
    presentation.insert("columnOverrides".to_owned(), Value::Object(overrides));
    let mut document = Map::new();
    document.insert("valuePresentation".to_owned(), Value::Object(presentation));
    assert!(apply_update(&mut document, &update).is_ok_and(|changed| changed));
    assert!(document["valuePresentation"]["columnOverrides"]
        .get(key)
        .is_none());
    assert_eq!(
        document["valuePresentation"]["columnOverrides"]["other-key"]["mode"],
        "raw"
    );

    let mut future = json!({ "valuePresentation": { "version": 2, "future": true } })
        .as_object()
        .cloned()
        .unwrap_or_default();
    assert!(apply_update(&mut future, &column_update(Some(json!({ "mode": "raw" })))).is_err());
    assert_eq!(future["valuePresentation"]["future"], true);

    let mut full_overrides = serde_json::Map::new();
    for index in 0..MAX_COLUMN_OVERRIDES {
        full_overrides.insert(format!("key-{index}"), json!({ "mode": "raw" }));
    }
    let mut full = json!({
        "valuePresentation": {
            "version": 1,
            "renderers": {},
            "columnOverrides": full_overrides
        }
    })
    .as_object()
    .cloned()
    .unwrap_or_default();
    assert!(apply_update(&mut full, &column_update(Some(json!({ "mode": "raw" })))).is_err());
}
