
use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::Value;

use super::build_flat_rows::deps::sql_namespace::{path_key, SqlNamespace};
use super::build_flat_rows::deps::tree_rules::{effective_expanded, searched_row_levels};
use super::build_flat_rows::inputs::{TableInfo, TableType};
use super::types::NavigatorRow;

pub use super::types::row_key as get_unified_row_key;

pub const CONNECTION_CHILD_DEPTH: usize = 2;

pub const DATABASE_CHILD_DEPTH: usize = CONNECTION_CHILD_DEPTH + 1;

pub fn should_use_multi_database_tree(
    meta_has_multi_database: bool,
    meta_database_field_type: &str,
    initial_database: Option<&str>,
) -> bool {
    if !meta_has_multi_database {
        return false;
    }
    if meta_database_field_type == "domain" {
        return true;
    }
    !initial_database.is_some_and(|d| !d.trim().is_empty())
}

pub fn depth_padding(depth: usize) -> f32 {
    0.375 + depth as f32
}

pub fn group_by_schema(
    items: &[TableInfo],
    extra_schema_names: &[String],
) -> Option<BTreeMap<String, Vec<TableInfo>>> {
    group_by_schema_refs(items.iter(), extra_schema_names).map(|groups| {
        groups
            .into_iter()
            .map(|(name, items)| (name.to_owned(), items.into_iter().cloned().collect()))
            .collect()
    })
}

pub(crate) fn group_by_schema_refs<'a>(
    items: impl Iterator<Item = &'a TableInfo> + Clone,
    extra_schema_names: &'a [String],
) -> Option<BTreeMap<&'a str, Vec<&'a TableInfo>>> {
    let has_any_schema = items
        .clone()
        .any(|item| item.schema.as_deref().is_some_and(|s| !s.is_empty()));
    if !has_any_schema && extra_schema_names.is_empty() {
        return None;
    }
    let mut map = BTreeMap::<&str, Vec<&TableInfo>>::new();
    for schema in extra_schema_names {
        map.entry(schema.as_str()).or_default();
    }
    for item in items {
        if item.name.is_empty() {
            continue;
        }
        let key = item.schema.as_deref().unwrap_or_default();
        map.entry(key).or_default().push(item);
    }
    Some(map)
}

pub fn resolve_drop_database_fallback(
    databases: &[String],
    dropping: &str,
    configured_db: Option<&str>,
) -> Option<String> {
    datazen_ui_api::native_drop_database::resolve_fallback(databases, dropping, configured_db)
}

pub fn extract_error_message(error: &Value, fallback: &str) -> String {
    match error {
        Value::String(s) if !s.trim().is_empty() => s.clone(),
        Value::Object(obj) => match obj.get("message") {
            Some(Value::String(s)) if !s.trim().is_empty() => s.clone(),
            _ => fallback.to_owned(),
        },
        _ => fallback.to_owned(),
    }
}

pub fn escape_ident(name: &str, quote_char: &str) -> String {
    match quote_char {
        "`" => format!("`{}`", name.replace('`', "``")),
        "\"" => format!("\"{}\"", name.replace('"', "\"\"")),
        "[" => format!("[{}]", name.replace(']', "]]")),
        _ => name.to_owned(),
    }
}

pub fn quote_relation_name(name: &str, schema: Option<&str>, quote_char: &str) -> String {
    match schema {
        Some(schema) => format!(
            "{}.{}",
            escape_ident(schema, quote_char),
            escape_ident(name, quote_char)
        ),
        None => escape_ident(name, quote_char),
    }
}

pub fn namespace_tree_contains(tree: &SqlNamespace, query: &str) -> bool {
    if tree.is_leaf() {
        return false;
    }
    for (key, child) in tree.entries() {
        if key.to_lowercase().contains(query) {
            return true;
        }
        if !child.is_leaf() && namespace_tree_contains(&child, query) {
            return true;
        }
    }
    false
}

pub struct NamespaceLeafContext {
    pub table_name: String,
    pub schema: Option<String>,
    pub database: Option<String>,
}

pub fn namespace_leaf_context(
    segments: &[String],
    path_aliases: &HashMap<String, String>,
) -> NamespaceLeafContext {
    if segments.is_empty() {
        return NamespaceLeafContext {
            table_name: String::new(),
            schema: None,
            database: None,
        };
    }
    let table_name = segments[segments.len() - 1].clone();
    let parent_segments = &segments[..segments.len() - 1];
    if parent_segments.is_empty() {
        return NamespaceLeafContext {
            table_name,
            schema: None,
            database: None,
        };
    }
    let root_id = path_aliases
        .get(&parent_segments[0])
        .cloned()
        .unwrap_or_else(|| parent_segments[0].clone());
    let fetch_path = if parent_segments.len() == 1 {
        root_id
    } else {
        let mut path = root_id;
        for segment in &parent_segments[1..] {
            path.push('/');
            path.push_str(segment);
        }
        path
    };
    let schema = if parent_segments.len() >= 2 {
        Some(parent_segments[parent_segments.len() - 1].clone())
    } else {
        None
    };
    NamespaceLeafContext {
        table_name,
        schema,
        database: Some(fetch_path),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn flatten_namespace_tree(
    tree: &SqlNamespace,
    connection_id: &str,
    db_session_id: &str,
    base_depth: usize,
    rows: &mut Vec<NavigatorRow>,
    expanded_dbs: &HashSet<String>,
    query: &str,
    table_type_map: &HashMap<String, TableType>,
    loaded_paths: &HashSet<String>,
    parent_segments: &[String],
) {
    if tree.is_leaf() {
        return;
    }
    let searching = !query.is_empty();
    let levels = |depth: usize| searched_row_levels(depth, CONNECTION_CHILD_DEPTH, searching);

    for (name, child) in tree.entries() {
        if searching && !name.to_lowercase().contains(query) {
            if child.is_leaf() {
                continue;
            }
            if !namespace_tree_contains(&child, query) {
                continue;
            }
        }

        let mut segments = parent_segments.to_vec();
        segments.push(name.clone());
        let segments_ref: Vec<&str> = segments.iter().map(String::as_str).collect();
        let node_key = format!("{connection_id}::ns::{}", path_key(&segments_ref));

        if child.is_leaf() {
            rows.push(NavigatorRow::NamespaceNode {
                name: name.clone(),
                depth_pair: levels(base_depth),
                expanded: false,
                is_leaf: true,
                leaf_kind: Some(
                    table_type_map
                        .get(&name)
                        .cloned()
                        .unwrap_or(TableType::Table),
                ),
                segments: segments.clone(),
                key: node_key,
                connection_id: connection_id.to_owned(),
                db_session_id: db_session_id.to_owned(),
            });
        } else {
            let expanded = effective_expanded(expanded_dbs.contains(&node_key), searching);
            rows.push(NavigatorRow::NamespaceNode {
                name: name.clone(),
                depth_pair: levels(base_depth),
                expanded,
                is_leaf: false,
                leaf_kind: None,
                segments: segments.clone(),
                key: node_key,
                connection_id: connection_id.to_owned(),
                db_session_id: db_session_id.to_owned(),
            });
            if expanded {
                let child_len = child.len();
                let path_loaded = loaded_paths.contains(&path_key(&segments_ref));
                if child_len == 0 && !path_loaded && !searching {
                    rows.push(NavigatorRow::DbLoading {
                        depth_pair: levels(base_depth + 1),
                        owner_key: format!("ns:{}", path_key(&segments_ref)),
                    });
                } else {
                    flatten_namespace_tree(
                        &child,
                        connection_id,
                        db_session_id,
                        base_depth + 1,
                        rows,
                        expanded_dbs,
                        query,
                        table_type_map,
                        loaded_paths,
                        &segments,
                    );
                }
            }
        }
    }
}


pub const DRAG_GHOST_ID: &str = "datazen-drag-ghost";

#[derive(Clone, Debug, PartialEq)]
pub struct DragGhostSpec {
    pub id: &'static str,
    pub label: String,
    pub padding: (f32, f32),
    pub radius: f32,
    pub font_size: f32,
}

pub fn create_drag_ghost(label: &str) -> DragGhostSpec {
    DragGhostSpec {
        id: DRAG_GHOST_ID,
        label: label.to_owned(),
        padding: (4.0, 10.0),
        radius: 6.0,
        font_size: 12.0,
    }
}
