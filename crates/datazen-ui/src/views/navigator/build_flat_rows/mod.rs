
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::i18n::t;

mod catalog;
pub mod deps;
mod helpers;
pub mod inputs;

pub use super::types::{row_key, DepthPair, NavigatorRow};

use crate::views::navigator::utils::{
    flatten_namespace_tree, group_by_schema, should_use_multi_database_tree,
    CONNECTION_CHILD_DEPTH, DATABASE_CHILD_DEPTH,
};
use deps::groups::format_group_label;
use deps::locator::{connection_expand_key, rank_connections, PINNED_GROUP_KEY, RECENT_GROUP_KEY};
use deps::object_filter::get_object_filter;
use deps::tree_rules::{effective_expanded, searched_row_levels};
use inputs::{
    ActiveEntrySnapshot, ConnectionSnapshot, DatabaseObject, DriverMeta, GroupedSection,
    SchemaStateSnapshot, TableInfo, TableType, UsageStateSnapshot,
};

#[derive(Clone, Default)]
pub struct BuildFlatRowsParams {
    pub grouped: Vec<GroupedSection>,
    pub expanded_groups: HashSet<String>,
    pub expanded_connections: HashSet<String>,
    pub expanded_dbs: HashSet<String>,
    pub expanded_schemas: HashSet<String>,
    pub expanded_cats: HashSet<String>,
    pub active_connections: HashMap<String, ActiveEntrySnapshot>,
    pub active_connection_id: Option<String>,
    pub schemas: HashMap<String, SchemaStateSnapshot>,
    pub db_tables_map: BTreeMap<String, Vec<TableInfo>>,
    pub db_schema_names: BTreeMap<String, Vec<String>>,
    pub db_errors: BTreeMap<String, String>,
    pub native_object_databases: Option<HashSet<String>>,
    pub db_objects_map: BTreeMap<String, Vec<DatabaseObject>>,
    pub loading_dbs: HashSet<String>,
    pub unloaded_dbs: HashSet<String>,
    pub open_dbs: HashMap<String, HashSet<String>>,
    pub query: String,
    pub db_registry: HashMap<String, DriverMeta>,
    pub usage_state: Option<UsageStateSnapshot>,
}

pub fn build_navigator_flat_rows(params: &BuildFlatRowsParams) -> Vec<NavigatorRow> {
    let mut rows: Vec<NavigatorRow> = Vec::new();
    let query = params.query.as_str();
    let searching = !query.is_empty();
    let query_lower = query.to_lowercase();

    let levels = |depth: usize| -> DepthPair {
        searched_row_levels(depth, CONNECTION_CHILD_DEPTH, searching)
    };
    let is_open = |own: bool| -> bool { effective_expanded(own, searching) };

    let mut unique_connections: Vec<ConnectionSnapshot> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for section in &params.grouped {
        for connection in &section.connections {
            if seen.insert(connection.id.clone()) {
                unique_connections.push(connection.clone());
            }
        }
    }
    let usage_state = params
        .usage_state
        .clone()
        .unwrap_or_else(|| UsageStateSnapshot {
            active_connections: params.active_connections.clone(),
            schemas: params.schemas.clone(),
            db_tables_map: params.db_tables_map.clone(),
            db_objects_map: params.db_objects_map.clone(),
        });
    let locator_results = rank_connections(&unique_connections, query, &usage_state);
    let matches_by_id: HashMap<String, deps::locator::ConnectionMatch> = locator_results
        .iter()
        .filter_map(|result| {
            result
                .match_payload
                .clone()
                .map(|m| (result.connection.id.clone(), m))
        })
        .collect();
    let sections: Vec<GroupedSection> = if searching {
        vec![GroupedSection {
            group: String::new(),
            connections: locator_results
                .iter()
                .map(|r| r.connection.clone())
                .collect(),
        }]
    } else {
        params.grouped.clone()
    };

    if sections.is_empty() {
        rows.push(NavigatorRow::NoConnections { depth_pair: (0, 0) });
        return rows;
    }

    for section in &sections {
        let group_name = section.group.as_str();
        let filtered_conns = &section.connections;
        if searching && filtered_conns.is_empty() {
            continue;
        }

        let is_pinned_section = group_name == PINNED_GROUP_KEY;
        let is_recent_section = group_name == RECENT_GROUP_KEY;
        let expanded = is_open(params.expanded_groups.contains(group_name));
        let display_name = if is_pinned_section {
            t("main.ctx.pinConnection").to_owned()
        } else if is_recent_section {
            t("context.recent").to_owned()
        } else if group_name.is_empty() {
            t("main.ungrouped").to_owned()
        } else {
            format_group_label(group_name)
        };

        if is_pinned_section || is_recent_section {
            rows.push(NavigatorRow::Section {
                depth_pair: (0, 0),
                section: if is_pinned_section {
                    "pinned"
                } else {
                    "recent"
                },
                display_name,
                count: filtered_conns.len(),
                expanded,
            });
        } else if !searching {
            rows.push(NavigatorRow::Group {
                depth_pair: (0, 0),
                group_name: group_name.to_owned(),
                display_name,
                count: filtered_conns.len(),
                expanded,
            });
        }

        if !expanded {
            continue;
        }
        if filtered_conns.is_empty() {
            let pair = levels(1);
            rows.push(NavigatorRow::EmptyGroup {
                depth_pair: pair,
                group_name: group_name.to_owned(),
            });
            continue;
        }

        for conn in filtered_conns {
            let object_filter = get_object_filter(conn);
            let entry = params.active_connections.get(&conn.id);
            let status = entry
                .map(|e| e.status.as_str())
                .unwrap_or("idle")
                .to_owned();
            let is_connected = status == "connected";
            let is_connecting = status == "connecting";
            let own_expanded = params
                .expanded_connections
                .contains(&connection_expand_key(group_name, &conn.id));
            let is_expanded = is_open(own_expanded);

            rows.push(NavigatorRow::Connection {
                depth_pair: levels(if searching {
                    0
                } else {
                    CONNECTION_CHILD_DEPTH - 1
                }),
                id: conn.id.clone(),
                name: conn.name.clone(),
                engine: conn.database_type.clone(),
                section_group: group_name.to_owned(),
                is_selected: params.active_connection_id.as_deref() == Some(conn.id.as_str()),
                status: status.clone(),
                expanded: is_open(is_expanded && (is_connected || is_connecting)),
                match_payload: matches_by_id.get(&conn.id).cloned(),
            });

            if (!is_connected && !is_connecting) || (!is_expanded && !searching) {
                continue;
            }

            if is_connecting {
                let pair = levels(CONNECTION_CHILD_DEPTH);
                rows.push(NavigatorRow::DbLoading {
                    depth_pair: pair,
                    owner_key: format!("conn:{}", conn.id),
                });
                continue;
            }

            let db_session_id = entry
                .and_then(|e| e.db_session_id.clone())
                .unwrap_or_default();
            let Some(schema_data) = params.schemas.get(&db_session_id) else {
                let pair = levels(CONNECTION_CHILD_DEPTH);
                rows.push(NavigatorRow::DbLoading {
                    depth_pair: pair,
                    owner_key: format!("session:{db_session_id}"),
                });
                continue;
            };

            let meta = params
                .db_registry
                .get(&conn.database_type)
                .cloned()
                .unwrap_or_default();

            if meta.schema_tree_mode.as_deref() == Some("custom")
                || meta.namespace_ensure.as_deref() == Some("path-hierarchy")
            {
                let tree = &schema_data.namespace_tree;
                let tree_empty = tree.is_leaf() || tree.len() == 0;
                if tree_empty {
                    if !searching && (schema_data.loading || schema_data.ensuring_count > 0) {
                        let pair = levels(CONNECTION_CHILD_DEPTH);
                        rows.push(NavigatorRow::DbLoading {
                            depth_pair: pair,
                            owner_key: format!("session:{db_session_id}"),
                        });
                    }
                    continue;
                }
                let mut type_map: HashMap<String, TableType> = HashMap::new();
                for tbl in &schema_data.tables {
                    type_map.insert(tbl.name.clone(), tbl.table_type);
                }
                flatten_namespace_tree(
                    tree,
                    &conn.id,
                    &db_session_id,
                    CONNECTION_CHILD_DEPTH,
                    &mut rows,
                    &params.expanded_dbs,
                    query,
                    &type_map,
                    &schema_data.loaded_paths,
                    &[],
                );
                continue;
            }

            if meta.is_key_value {
                let dbs = &schema_data.databases;
                if schema_data.loading && dbs.is_empty() {
                    let pair = levels(CONNECTION_CHILD_DEPTH);
                    rows.push(NavigatorRow::DbLoading {
                        depth_pair: pair,
                        owner_key: format!("session:{db_session_id}"),
                    });
                } else {
                    let filtered_dbs: Vec<&String> = dbs
                        .iter()
                        .filter(|d| !searching || d.to_lowercase().contains(&query_lower))
                        .collect();
                    for db_name in filtered_dbs {
                        let pair = levels(CONNECTION_CHILD_DEPTH);
                        rows.push(NavigatorRow::KvDb {
                            depth_pair: pair,
                            connection_id: conn.id.clone(),
                            db_session_id: db_session_id.clone(),
                            db_name: db_name.clone(),
                            is_selected: false,
                            db_counts_command: meta.db_counts_command.clone(),
                        });
                    }
                }
                continue;
            }

            let is_multi_db = should_use_multi_database_tree(
                meta.has_multi_database,
                &meta.database_field_type,
                conn.database.as_deref(),
            );

            catalog::Catalog {
                params,
                connection: conn,
                session: &db_session_id,
                meta: &meta,
                filter: &object_filter,
                query: &query_lower,
            }
            .append(&mut rows, schema_data, is_multi_db);
        }
    }

    rows
}
