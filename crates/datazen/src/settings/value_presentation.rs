//! Path-scoped value-presentation edits on a fresh settings document.
//! The application owns validation and path merging; a host supplies the
//! authorized latest document and commits it only after a successful edit.

use serde_json::{json, Map, Value};

/// Borrow an already-owned host command's fields without copying its payload.
/// This is an application input view, not another persisted or wire DTO.
pub struct ValuePresentationEdit<'a> {
    pub timestamp_renderer: Option<TimestampRendererEdit<'a>>,
    pub rules: Option<&'a [Value]>,
    pub column_override: Option<ColumnOverrideEdit<'a>>,
}

pub struct TimestampRendererEdit<'a> {
    pub enabled: bool,
    pub options: &'a Value,
}

/// Identity and a replacement for precisely one column. Absent value clears
/// the named override (Inherit); none of the identity fields is normalized.
pub struct ColumnOverrideEdit<'a> {
    pub connection_id: &'a str,
    pub database: Option<&'a str>,
    pub namespace: Option<&'a str>,
    pub table: &'a str,
    pub column: &'a str,
    pub override_value: Option<&'a Value>,
}

const MAX_COLUMN_OVERRIDES: usize = 200;

fn is_valid_column_identity(update: &ColumnOverrideEdit<'_>) -> bool {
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

fn column_override_key(update: &ColumnOverrideEdit<'_>) -> Result<String, &'static str> {
    serde_json::to_string(&json!([
        update.connection_id,
        update.database,
        update.namespace,
        update.table,
        update.column,
    ]))
    .map_err(|_| "Column presentation identity is invalid.")
}

/// Apply the requested paths to the repository's fresh working document.
/// Returning false allows an unchanged write to be skipped. On error the
/// caller must discard the working copy, never persist a partial mutation.
pub fn apply_update(
    document: &mut Map<String, Value>,
    update: &ValuePresentationEdit<'_>,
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
    if let Some(rules) = update.rules {
        let next = Value::Array(rules.to_vec());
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
        match column.override_value {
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
mod tests;
