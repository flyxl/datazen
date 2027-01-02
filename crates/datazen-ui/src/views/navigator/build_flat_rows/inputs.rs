
use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::Value;

use super::deps::sql_namespace::SqlNamespace;

crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum TableType {
        #[default]
        Table => "table",
        SystemTable => "systemTable",
        View => "view",
        MaterializedView => "materializedView",
    }
    pub fn as_str;
}

impl TableType {
    pub fn parse(raw: &str) -> Self {
        match raw {
            "systemTable" => Self::SystemTable,
            "view" => Self::View,
            "materializedView" => Self::MaterializedView,
            _ => Self::Table,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableInfo {
    pub name: String,
    pub schema: Option<String>,
    pub table_type: TableType,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DatabaseObject {
    pub kind: String,
    pub schema: Option<String>,
    pub name: String,
    pub signature: Option<String>,
    pub target_schema: Option<String>,
    pub target_name: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConnectionSnapshot {
    pub id: String,
    pub name: String,
    pub database_type: String,
    pub host: Option<String>,
    pub database: Option<String>,
    pub group: Option<String>,
    pub pinned: Option<bool>,
    pub last_connected_at: Option<String>,
    pub options: Option<Value>,
    pub driver_label: Option<String>,
}

impl ConnectionSnapshot {
    pub fn new(id: &str, name: &str, database_type: &str) -> Self {
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            database_type: database_type.to_owned(),
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActiveEntrySnapshot {
    pub db_session_id: Option<String>,
    pub status: String,
}

#[derive(Clone, Debug, Default)]
pub struct SchemaStateSnapshot {
    pub current_database: Option<String>,
    pub databases: Vec<String>,
    pub database_type: Option<String>,
    pub tables: Vec<TableInfo>,
    pub views: Vec<TableInfo>,
    pub schema_names: Vec<String>,
    pub namespace_tree: SqlNamespace,
    pub loaded_paths: HashSet<String>,
    pub path_items: BTreeMap<String, Vec<TableInfo>>,
    pub loading: bool,
    pub ensuring_count: usize,
    pub error: Option<String>,
    pub schema_epoch: u64,
}

#[derive(Clone, Debug, Default)]
pub struct UsageStateSnapshot {
    pub active_connections: HashMap<String, ActiveEntrySnapshot>,
    pub schemas: HashMap<String, SchemaStateSnapshot>,
    pub db_tables_map: BTreeMap<String, Vec<TableInfo>>,
    pub db_objects_map: BTreeMap<String, Vec<DatabaseObject>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DriverMeta {
    pub label: Option<String>,
    pub is_key_value: bool,
    pub has_multi_database: bool,
    pub database_field_type: String,
    pub namespace_ensure: Option<String>,
    pub schema_tree_mode: Option<String>,
    pub default_schema: Option<String>,
    pub db_counts_command: Option<String>,
    pub supported_object_kinds: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct GroupedSection {
    pub group: String,
    pub connections: Vec<ConnectionSnapshot>,
}
