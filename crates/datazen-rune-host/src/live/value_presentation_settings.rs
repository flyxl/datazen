//! Strict path-scoped writes for Native value-presentation settings.

use serde_json::{json, Map, Value};

use datazen_ui_api::{NativeColumnPresentationOverrideUpdate, NativeValuePresentationUpdate};

const MAX_COLUMN_OVERRIDES: usize = 200;

fn is_valid_column_identity(update: &NativeColumnPresentationOverrideUpdate) -> bool {
    !update.connection_id.trim().is_empty()
        && !update.table.trim().is_empty()
        && !update.column.trim().is_empty()
}

fn is_valid_override(value: &Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    match object.get("mode").and_then(Value::as_str) {
        Some("raw") => object.len() == 1,
        Some("custom") => {
            object.len() == 3
                && object
                    .get("rendererId")
                    .and_then(Value::as_str)
                    .is_some_and(|renderer| !renderer.trim().is_empty())
                && object.get("options").is_some_and(Value::is_object)
        }
        _ => false,
    }
}

fn column_override_key(
    update: &NativeColumnPresentationOverrideUpdate,
) -> Result<String, &'static str> {
    serde_json::to_string(&json!([
        update.connection_id,
        update.database,
        update.namespace,
        update.table,
        update.column,
    ]))
    .map_err(|_| "Column presentation identity is invalid.")
}

/// Apply the requested paths to one fresh settings document. Returning
/// `false` leaves the repository free to skip an unchanged write.
pub(super) fn apply_update(
    document: &mut Map<String, Value>,
    update: &NativeValuePresentationUpdate,
) -> Result<bool, &'static str> {
    if let Some(column) = &update.column_override {
        if !is_valid_column_identity(column)
            || column
                .override_value
                .as_ref()
                .is_some_and(|value| !is_valid_override(value))
        {
            return Err("Column presentation override is invalid.");
        }
    }

    let Some(presentation_value) = document.get_mut("valuePresentation") else {
        if update
            .column_override
            .as_ref()
            .is_some_and(|column| column.override_value.is_none())
        {
            return Ok(false);
        }
        document.insert(
            "valuePresentation".to_owned(),
            json!({ "version": 1, "renderers": {} }),
        );
        return apply_update(document, update);
    };
    let Some(presentation) = presentation_value.as_object_mut() else {
        return Err("Value-presentation settings are invalid.");
    };

    let version = presentation
        .get("version")
        .and_then(Value::as_f64)
        .unwrap_or(1.0);
    if (update.rules.is_some() || update.column_override.is_some()) && version != 1.0 {
        return Err("Unsupported value-presentation version.");
    }

    let mut changed = false;
    if let Some(renderer) = &update.timestamp_renderer {
        let renderers = presentation
            .entry("renderers")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or("Value-presentation renderers are invalid.")?;
        let next = json!({
            "enabled": renderer.enabled,
            "options": renderer.options,
        });
        if renderers.get("datazen.timestamp") != Some(&next) {
            renderers.insert("datazen.timestamp".to_owned(), next);
            changed = true;
        }
    }
    if let Some(rules) = &update.rules {
        let next = Value::Array(rules.clone());
        if presentation.get("rules") != Some(&next) {
            presentation.insert("rules".to_owned(), next);
            changed = true;
        }
    }
    if let Some(column) = &update.column_override {
        let key = column_override_key(column)?;
        let existing = presentation.get_mut("columnOverrides");
        if existing.is_none() && column.override_value.is_none() {
            return Ok(changed);
        }
        let overrides = match existing {
            Some(value) => value
                .as_object_mut()
                .ok_or("Value-presentation column overrides are invalid.")?,
            None => presentation
                .entry("columnOverrides")
                .or_insert_with(|| json!({}))
                .as_object_mut()
                .ok_or("Value-presentation column overrides are invalid.")?,
        };
        match &column.override_value {
            Some(value) => {
                if !overrides.contains_key(&key) && overrides.len() >= MAX_COLUMN_OVERRIDES {
                    return Err("Too many value-presentation column overrides.");
                }
                if overrides.get(&key) != Some(value) {
                    overrides.insert(key, value.clone());
                    changed = true;
                }
            }
            None => changed |= overrides.remove(&key).is_some(),
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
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
}
