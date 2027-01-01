use serde::de::DeserializeOwned;
use serde_json::Value;

use super::types::{NamedView, NamedViewExportFile, NamedViewScope, NAMED_VIEW_EXPORT_VERSION};

pub fn build_named_view_export(views: &[NamedView], exported_at: &str) -> NamedViewExportFile {
    NamedViewExportFile {
        version: NAMED_VIEW_EXPORT_VERSION,
        exported_at: exported_at.to_owned(),
        views: views.to_vec(),
    }
}

// This is the file boundary: keep the same serde field validation while
// taking the already-owned operand values, rather than cloning each subtree.
fn take_field<T: DeserializeOwned>(entry: &mut Value, key: &str) -> Option<T> {
    serde_json::from_value(entry.get_mut(key)?.take()).ok()
}

fn read_exported_view(mut entry: Value, now: &str) -> Option<NamedView> {
    let mut scope = entry.get_mut("scope")?.take();
    let scope = NamedViewScope {
        connection_id: take_field(&mut scope, "connectionId")?,
        database: take_field(&mut scope, "database"),
        schema: take_field(&mut scope, "schema"),
        table: take_field(&mut scope, "table")?,
    };
    let filter_logic: String = take_field(&mut entry, "filterLogic")?;
    if filter_logic != "and" && filter_logic != "or" {
        return None;
    }
    Some(NamedView {
        id: take_field(&mut entry, "id")?,
        name: take_field(&mut entry, "name")?,
        scope,
        filters: take_field(&mut entry, "filters")?,
        filter_logic,
        raw_where: take_field(&mut entry, "rawWhere"),
        sorts: take_field(&mut entry, "sorts")?,
        visible_columns: take_field(&mut entry, "visibleColumns"),
        column_order: take_field(&mut entry, "columnOrder"),
        is_default: entry.get("isDefault") == Some(&Value::Bool(true)),
        created_at: take_field(&mut entry, "createdAt").unwrap_or_else(|| now.to_owned()),
        updated_at: take_field(&mut entry, "updatedAt"),
    })
}

pub fn parse_named_view_export(text: &str, now: &str) -> Result<NamedViewExportFile, String> {
    let mut payload: Value =
        serde_json::from_str(text).map_err(|_| "The file is not valid JSON.".to_owned())?;
    if !payload.is_object() {
        return Err("The file does not hold a saved-view export.".to_owned());
    }
    let version = payload.get("version").and_then(Value::as_u64);
    if version != Some(NAMED_VIEW_EXPORT_VERSION as u64) {
        return Err(format!(
            "The file has version {}, expected {}.",
            version.map_or("undefined".to_owned(), |value| value.to_string()),
            NAMED_VIEW_EXPORT_VERSION
        ));
    }
    let entries = match payload.get_mut("views").map(Value::take) {
        Some(Value::Array(items)) => items,
        _ => return Err("The file does not hold a list of views.".to_owned()),
    };
    let mut views = Vec::with_capacity(entries.len());
    for entry in entries {
        match read_exported_view(entry, now) {
            Some(view) => views.push(view),
            None => return Err("The file holds a view that is not a saved view.".to_owned()),
        }
    }
    Ok(NamedViewExportFile {
        version: NAMED_VIEW_EXPORT_VERSION,
        exported_at: take_field(&mut payload, "exportedAt").unwrap_or_else(|| now.to_owned()),
        views,
    })
}
