use super::*;

fn column_update(value: Option<&Value>) -> ValuePresentationEdit<'_> {
    ValuePresentationEdit {
        timestamp_renderer: None,
        rules: None,
        column_override: Some(ColumnOverrideEdit {
            connection_id: "connection-1",
            database: Some("db"),
            namespace: Some("public"),
            table: "events",
            column: "created_at",
            override_value: value,
        }),
    }
}

#[test]
fn updates_one_column_and_preserves_other_settings_and_unknown_fields() {
    let value = json!({ "mode": "raw" });
    let update = column_update(Some(&value));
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
    assert!(apply_update(&mut future, &column_update(Some(&json!({ "mode": "raw" })))).is_err());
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
    assert!(apply_update(&mut full, &column_update(Some(&json!({ "mode": "raw" })))).is_err());
}

#[test]
fn renderer_rules_and_column_use_one_fresh_document_and_repeated_edit_is_noop() {
    let options = json!({"opaque": {"future": [1, 2, 3]}});
    let rules = [json!({"futureRule": "preserve exact value"})];
    let column_value = json!({
        "mode": "custom", "rendererId": "test.renderer",
        "options": {"integer": 42, "enabled": false}
    });
    let mut update = column_update(Some(&column_value));
    update.timestamp_renderer = Some(TimestampRendererEdit {
        enabled: true,
        options: &options,
    });
    update.rules = Some(&rules);
    let key = column_override_key(update.column_override.as_ref().unwrap()).unwrap();
    // Unknown fields, peers and options belong to different owners.
    let mut document = json!({
        "valuePresentation": {
            "version": 1,
            "renderers": {"other.renderer": {"enabled": false, "options": {"keep": 17}}},
            "rules": [{"old": true}],
            "columnOverrides": {"peer": {"mode": "raw"}},
            "futureField": {"keep": true}
        },
        "other": {"keep": 31}
    })
    .as_object()
    .unwrap()
    .clone();
    assert_eq!(apply_update(&mut document, &update), Ok(true));
    assert_eq!(
        document["valuePresentation"]["renderers"]["datazen.timestamp"],
        json!({"enabled": true, "options": options})
    );
    assert_eq!(document["valuePresentation"]["rules"], json!(rules));
    assert_eq!(
        document["valuePresentation"]["columnOverrides"][key],
        column_value
    );
    assert_eq!(
        document["valuePresentation"]["columnOverrides"]["peer"],
        json!({"mode": "raw"})
    );
    assert_eq!(
        document["valuePresentation"]["renderers"]["other.renderer"]["options"]["keep"],
        17
    );
    assert_eq!(
        document["valuePresentation"]["futureField"],
        json!({"keep": true})
    );
    assert_eq!(document["other"]["keep"], 31);
    let saved = document.clone();
    assert_eq!(apply_update(&mut document, &update), Ok(false));
    assert_eq!(document, saved);
}

#[test]
fn exact_column_key_distinguishes_missing_empty_and_literal_identity() {
    let mut column = ColumnOverrideEdit {
        connection_id: " c\"🦀 ",
        database: None,
        namespace: Some(""),
        table: " exact/table ",
        column: "quoted\\name",
        override_value: None,
    };
    let key = column_override_key(&column).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&key).unwrap(),
        json!([" c\"🦀 ", null, "", " exact/table ", "quoted\\name"])
    );
    column.database = Some("");
    column.namespace = None;
    assert_ne!(column_override_key(&column).unwrap(), key);
}

#[test]
fn invalid_override_and_blank_identity_fail_without_touching_working_document() {
    let mut document = json!({"unrelated": "kept"}).as_object().unwrap().clone();
    let original = document.clone();
    for invalid in [
        json!({"mode": "raw", "extra": true}),
        json!({"mode": "custom", "rendererId": " ", "options": {}}),
        json!({"mode": "custom", "rendererId": "x", "options": []}),
        json!({"mode": "inherit"}),
        json!("raw"),
    ] {
        assert_eq!(
            apply_update(&mut document, &column_update(Some(&invalid))),
            Err("Column presentation override is invalid.")
        );
        assert_eq!(document, original);
    }
    let mut update = column_update(None);
    update.column_override.as_mut().unwrap().connection_id = " ";
    assert!(apply_update(&mut document, &update).is_err());
    assert_eq!(document, original);
}

#[test]
fn absent_clear_is_noop_and_renderer_preserves_the_existing_version_policy() {
    let mut missing = json!({"unrelated": "kept"}).as_object().unwrap().clone();
    let original = missing.clone();
    assert_eq!(apply_update(&mut missing, &column_update(None)), Ok(false));
    assert_eq!(missing, original);

    // Preserve the deployed behavior for this move. A future guarded patch
    // must explicitly define/reject unknown versions across all edited paths.
    let mut future = json!({"valuePresentation":{"version":2,"future":true}})
        .as_object()
        .unwrap()
        .clone();
    let options = json!({"futureOpt": true});
    let mut update = ValuePresentationEdit {
        timestamp_renderer: Some(TimestampRendererEdit {
            enabled: true,
            options: &options,
        }),
        rules: None,
        column_override: None,
    };
    assert_eq!(apply_update(&mut future, &update), Ok(true));
    assert_eq!(future["valuePresentation"]["version"], 2);
    assert_eq!(future["valuePresentation"]["future"], true);
    let original = future.clone();
    let rules = [];
    update.rules = Some(&rules);
    assert_eq!(
        apply_update(&mut future, &update),
        Err("Unsupported value-presentation version.")
    );
    assert_eq!(future, original);
}

#[test]
fn full_column_overrides_allow_replacing_the_existing_exact_identity() {
    let raw = json!({"mode": "raw"});
    let key =
        column_override_key(column_update(Some(&raw)).column_override.as_ref().unwrap()).unwrap();
    let mut overrides = Map::new();
    for index in 0..(MAX_COLUMN_OVERRIDES - 1) {
        overrides.insert(format!("other-{index}"), raw.clone());
    }
    overrides.insert(key.clone(), raw.clone());
    let mut document = json!({
        "valuePresentation": {"version": 1, "columnOverrides": overrides}
    })
    .as_object()
    .unwrap()
    .clone();
    let custom = json!({"mode":"custom", "rendererId":"test.renderer", "options":{"x":1}});
    let edit = column_update(Some(&custom));
    assert_eq!(apply_update(&mut document, &edit), Ok(true));
    let saved = document["valuePresentation"]["columnOverrides"]
        .as_object()
        .unwrap();
    assert_eq!(saved.len(), MAX_COLUMN_OVERRIDES);
    assert_eq!(saved.get(&key), Some(&custom));
    assert_eq!(saved["other-0"], raw);
    assert_eq!(apply_update(&mut document, &edit), Ok(false));
}
