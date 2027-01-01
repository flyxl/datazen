//! Adapts the mounted shell's connection inventory and catalog to the Navigator port.

use crate::ui::layout::Flexible;
use std::collections::HashMap;
use std::rc::Rc;

use crate::workspace_state::catalog_deferred::DeferredDatabase;
use datazen_ui_api::{
    native_connection_folders::NativeNavigatorEntry, ConnectionProfile, WorkspaceApi,
};
use rune::{col, El, ScrollSpec};

use super::build_flat_rows::deps::locator::{
    connection_expand_key, PINNED_GROUP_KEY, RECENT_GROUP_KEY,
};
use super::build_flat_rows::inputs::{
    ActiveEntrySnapshot, ConnectionSnapshot, DriverMeta, GroupedSection, SchemaStateSnapshot,
    TableInfo, TableType,
};
use super::build_flat_rows::{build_navigator_flat_rows, BuildFlatRowsParams};
use super::folder_live;
use super::native_objects;
use super::navigator_tree_row::{navigator_tree_row, RowAction, TreeRowHostPort};
use super::types::NavigatorRow;
use crate::state_def::AppState;
use crate::views::{
    connection_menu,
    navigation::{object_structure, saved_object_filter},
};

const PINNED: &str = "nav:pinned";
const RECENT: &str = "nav:recent";
const UNGROUPED: &str = "nav:all";

fn group_key(group: &str) -> String {
    match group {
        PINNED_GROUP_KEY => PINNED.to_owned(),
        RECENT_GROUP_KEY => RECENT.to_owned(),
        "" => UNGROUPED.to_owned(),
        name => folder_live::row_key(name),
    }
}

fn profile_snapshot(
    profile: &ConnectionProfile,
    group: &str,
    entry: Option<&NativeNavigatorEntry>,
) -> ConnectionSnapshot {
    ConnectionSnapshot {
        id: profile.id.clone(),
        name: profile.name.clone(),
        database_type: profile.engine.clone(),
        host: profile.host.clone(),
        group: (!group.is_empty()).then(|| group.to_owned()),
        pinned: entry.map(|entry| entry.pinned),
        last_connected_at: entry.and_then(|entry| entry.last_connected_at.clone()),
        ..ConnectionSnapshot::default()
    }
}

fn grouped(state: &AppState, visible: &[ConnectionProfile]) -> Vec<GroupedSection> {
    let (folders, ungrouped) = folder_live::group_rows(state, visible.to_vec(), "");
    let by_id: HashMap<_, _> = visible.iter().map(|p| (p.id.as_str(), p)).collect();
    let inventory = super::order_live::entries(state);
    let entries: HashMap<_, _> = inventory
        .iter()
        .map(|entry| (entry.id.as_str(), entry))
        .collect();
    let positions: HashMap<_, _> = inventory
        .iter()
        .enumerate()
        .map(|(i, entry)| (entry.id.as_str(), i))
        .collect();
    let memberships: HashMap<_, _> = folders
        .iter()
        .flat_map(|(group, members)| members.iter().map(move |p| (p.id.as_str(), group.as_str())))
        .collect();
    let snapshot = |id: &str| {
        by_id.get(id).map(|profile| {
            profile_snapshot(
                profile,
                memberships.get(id).copied().unwrap_or(""),
                entries.get(id).copied(),
            )
        })
    };
    let pinned: Vec<_> = inventory
        .iter()
        .filter(|entry| entry.pinned)
        .filter_map(|entry| snapshot(&entry.id))
        .collect();

    // Keep successful opens from this window, then merge saved timestamps so
    // Recent also survives a launch.
    let mut persisted_recent: Vec<_> = inventory
        .iter()
        .filter_map(|entry| {
            let time =
                chrono::DateTime::parse_from_rfc3339(entry.last_connected_at.as_deref()?).ok()?;
            let profile = by_id.get(entry.id.as_str())?;
            Some((
                std::cmp::Reverse(time),
                profile.name.to_lowercase(),
                entry.id.as_str(),
            ))
        })
        .collect();
    persisted_recent.sort();
    let mut seen = std::collections::HashSet::new();
    let recent: Vec<_> = state
        .recent_connection_ids
        .iter()
        .map(String::as_str)
        .chain(persisted_recent.into_iter().map(|(_, _, id)| id))
        .filter(|id| seen.insert(*id))
        .filter_map(snapshot)
        .take(datazen_ui_api::RECENT_CONNECTION_LIMIT)
        .collect();
    let mut sections = Vec::new();
    if !pinned.is_empty() {
        sections.push(GroupedSection {
            group: PINNED_GROUP_KEY.into(),
            connections: pinned,
        });
    }
    if !recent.is_empty() {
        sections.push(GroupedSection {
            group: RECENT_GROUP_KEY.into(),
            connections: recent,
        });
    }
    for (group, mut profiles) in folders
        .into_iter()
        .chain((!ungrouped.is_empty()).then_some((String::new(), ungrouped)))
    {
        profiles.sort_by_key(|p| {
            (
                !entries.get(p.id.as_str()).is_some_and(|entry| entry.pinned),
                positions.get(p.id.as_str()).copied().unwrap_or(usize::MAX),
            )
        });
        let connections = profiles
            .iter()
            .map(|p| profile_snapshot(p, &group, entries.get(p.id.as_str()).copied()))
            .collect();
        sections.push(GroupedSection { group, connections });
    }
    sections
}

fn connection_branch<'a>(
    state: &'a AppState,
    id: &str,
    sections: &'a [GroupedSection],
) -> Option<&'a str> {
    let contains = |section: &&GroupedSection| section.connections.iter().any(|p| p.id == id);
    state
        .navigator_connection_branch
        .as_ref()
        .filter(|(owner, _)| owner == id)
        .and_then(|(_, group)| {
            sections
                .iter()
                .filter(contains)
                .find(|section| &section.group == group)
        })
        // Recent and pinned are shortcut rows. When a connection is opened
        // from the home card, expand its durable folder/ungrouped branch just
        // like React, whose connected-branch effect runs before Recent updates.
        // Explicit user selection above still wins.
        .or_else(|| {
            sections.iter().filter(contains).find(|section| {
                section.group != RECENT_GROUP_KEY && section.group != PINNED_GROUP_KEY
            })
        })
        .or_else(|| sections.iter().find(contains))
        .map(|section| section.group.as_str())
}

fn build_params(state: &AppState, visible: &[ConnectionProfile]) -> BuildFlatRowsParams {
    let sections = grouped(state, visible);
    let mut params = BuildFlatRowsParams {
        expanded_groups: sections
            .iter()
            .filter(|s| !state.collapsed.contains(&group_key(&s.group)))
            .map(|s| s.group.clone())
            .collect(),
        grouped: sections,
        query: state.navigator_filter.text.clone(),
        ..BuildFlatRowsParams::default()
    };
    let memory_session = state.workspace.session();
    let selected = state
        .desktop_connection
        .as_deref()
        .or_else(|| memory_session.map(|session| session.connection_id.as_str()))
        .or_else(|| state.connecting_connection_id.as_deref())
        .or_else(|| {
            state
                .failed_connection_open
                .as_ref()
                .map(|(id, _)| id.as_str())
        });
    params.active_connection_id = selected.map(str::to_owned);

    if state.connect_loading.is_some() {
        if let Some(id) = state.connecting_connection_id.as_ref() {
            params.active_connections.insert(
                id.clone(),
                ActiveEntrySnapshot {
                    db_session_id: None,
                    status: "connecting".into(),
                },
            );
            if let Some(group) = connection_branch(state, id, &params.grouped) {
                params
                    .expanded_connections
                    .insert(connection_expand_key(group, id));
            }
        }
    }
    if let Some((id, _)) = state.failed_connection_open.as_ref() {
        params.active_connections.insert(
            id.clone(),
            ActiveEntrySnapshot {
                db_session_id: None,
                status: "error".into(),
            },
        );
    }

    let Some(id) = selected.or_else(|| {
        // The in-memory fixtures can provide a catalog before opening a session.
        state.desktop_catalog.as_ref()?;
        visible.first().map(|p| p.id.as_str())
    }) else {
        return params;
    };
    if !state.session_open() || params.active_connections.contains_key(id) {
        return params;
    }

    let Some(profile) = visible.iter().find(|p| p.id == id) else {
        return params;
    };
    let key = match state.navigator_value_search_session_generation {
        Some(generation) => format!("{id}:{generation}"),
        None => id.to_owned(),
    };
    params.active_connections.insert(
        id.into(),
        ActiveEntrySnapshot {
            db_session_id: Some(key.clone()),
            status: "connected".into(),
        },
    );

    if let Some(group) = connection_branch(state, id, &params.grouped) {
        if !state.collapsed.contains(&connection_expand_key(group, id)) {
            params
                .expanded_connections
                .insert(connection_expand_key(group, id));
        }
    }

    let saved = saved_object_filter::projection(state);
    let catalog = state.catalog_view();
    let kv = state.native_kv.as_ref();
    let mut schema = SchemaStateSnapshot {
        database_type: Some(profile.engine.clone()),
        ..SchemaStateSnapshot::default()
    };
    if let Some(kv) = kv {
        schema.databases = kv.navigator_databases().collect();
    }
    for database in catalog.databases.iter().filter(|db| {
        saved.is_none_or(|prefs| datazen_ui_api::should_show_database(&db.name, prefs))
    }) {
        let db_name = &database.name;
        let db_key = format!("{id}::{db_name}");
        let map_key = format!("{key}::{db_name}");
        let catalog_status = state.database_catalog_status(id, db_name);
        let mut items = Vec::new();
        match catalog_status {
            Some(DeferredDatabase::Unloaded) => {
                // A search cannot claim matches in a catalog it did not read.
                params.unloaded_dbs.insert(map_key.clone());
            }
            status => {
                if !state.collapsed.contains(&db_key) || !params.query.trim().is_empty() {
                    params.expanded_dbs.insert(db_key.clone());
                }
                match status {
                    Some(DeferredDatabase::Loading) => {
                        params.loading_dbs.insert(map_key.clone());
                    }
                    Some(DeferredDatabase::Failed(message)) => {
                        params.db_errors.insert(map_key.clone(), message.clone());
                    }
                    _ => {}
                }
            }
        }
        for namespace in database.schemas.iter().filter(|namespace| {
            saved.is_none_or(|prefs| datazen_ui_api::should_show_schema(&namespace.name, prefs))
        }) {
            params
                .db_schema_names
                .entry(format!("{key}::{db_name}"))
                .or_default()
                .push(namespace.name.clone());
            let schema_key = format!("{db_key}::{}", namespace.name);
            if !state.collapsed.contains(&schema_key) {
                params.expanded_schemas.insert(schema_key.clone());
            }
            for owner in [&db_key, &schema_key] {
                for category in ["tables", "views"] {
                    if category == "views" && namespace.views.is_empty() {
                        continue;
                    }
                    let key = format!("{owner}::{category}");
                    if !state.collapsed.contains(&key) {
                        params.expanded_cats.insert(key);
                    }
                }
            }
            if schema.current_database.is_none() {
                schema.schema_names.push(namespace.name.clone());
            }
            for (names, table_type) in [
                (&namespace.tables, TableType::Table),
                (&namespace.views, TableType::View),
            ] {
                items.extend(
                    names
                        .iter()
                        .filter(|name| {
                            saved_object_filter::shows_relation(
                                state,
                                db_name,
                                &namespace.name,
                                name,
                            )
                        })
                        .map(|name| TableInfo {
                            name: name.clone(),
                            schema: Some(namespace.name.clone()),
                            table_type,
                        }),
                );
            }
        }
        if schema.current_database.is_none() {
            schema.current_database = Some(db_name.clone());
            for item in &items {
                match item.table_type {
                    TableType::View => schema.views.push(item.clone()),
                    _ => schema.tables.push(item.clone()),
                }
            }
        }
        schema.databases.push(db_name.clone());
        params.db_tables_map.insert(map_key, items);
    }
    let supported_object_kinds = native_objects::populate(state, id, &catalog, &mut params);
    params.db_registry.insert(
        profile.engine.clone(),
        DriverMeta {
            is_key_value: kv.is_some(),
            has_multi_database: catalog.databases.len() > 1,
            supported_object_kinds,
            ..DriverMeta::default()
        },
    );
    params.schemas.insert(key, schema);
    params
}

#[cfg(test)]
mod connection_branch_tests {
    use super::*;

    fn section(group: &str, id: &str) -> GroupedSection {
        GroupedSection {
            group: group.to_owned(),
            connections: vec![ConnectionSnapshot::new(id, "tools", "redis")],
        }
    }

    #[test]
    fn active_connection_defaults_to_durable_branch_before_recent_shortcut() {
        let state = AppState::default();
        let sections = vec![section(RECENT_GROUP_KEY, "tools"), section("", "tools")];

        assert_eq!(connection_branch(&state, "tools", &sections), Some(""));
    }

    #[test]
    fn explicit_recent_branch_overrides_durable_default() {
        let mut state = AppState::default();
        state.navigator_connection_branch = Some(("tools".to_owned(), RECENT_GROUP_KEY.to_owned()));
        let sections = vec![section(RECENT_GROUP_KEY, "tools"), section("", "tools")];

        assert_eq!(
            connection_branch(&state, "tools", &sections),
            Some(RECENT_GROUP_KEY)
        );
    }
}

fn expand_connection(state: &mut AppState, id: &str, section: &str, toggle: bool) {
    let key = connection_expand_key(section, id);
    let expanded = state
        .navigator_connection_branch
        .as_ref()
        .is_some_and(|(owner, group)| owner == id && group == section)
        && !state.collapsed.contains(&key);
    state.navigator_connection_branch = Some((id.to_owned(), section.to_owned()));
    if toggle && expanded {
        state.collapsed.insert(key);
    } else {
        state.collapsed.remove(&key);
    }
    let already_connecting =
        state.connect_loading.is_some() && state.connecting_connection_id.as_deref() == Some(id);
    if !state.connection_is_open(id) && !already_connecting {
        state.open_connection(id);
    }
}

fn toggle_database(state: &mut AppState, connection: &str, database: &str) {
    let key = format!("{connection}::{database}");
    if state.desktop_connection.as_deref() == Some(connection) {
        state.set_navigator_search_database(database);
        let request = match state.database_catalog_status(connection, database) {
            Some(DeferredDatabase::Unloaded) => true,
            Some(DeferredDatabase::Failed(_)) => state.collapsed.contains(&key),
            _ => false,
        };
        if request && state.begin_database_catalog_view(connection, database) {
            state.collapsed.remove(&key);
            return;
        }
    }
    state.toggle_expand(&key);
}

pub(super) fn relation_paths<'a>(
    catalog: &'a datazen_ui_api::Catalog,
    table: &'a str,
) -> impl Iterator<Item = (&'a str, &'a str)> + 'a {
    catalog.databases.iter().flat_map(move |db| {
        db.schemas.iter().flat_map(move |schema| {
            schema
                .tables
                .iter()
                .chain(&schema.views)
                .filter(move |name| name.as_str() == table)
                .map(move |_| (db.name.as_str(), schema.name.as_str()))
        })
    })
}

fn open_relation(state: &mut AppState, database: String, schema: &str, table: String) {
    if native_objects::document::open(state, &database, &table) {
        return;
    }
    // A later database load may add the same name; lazy catalogs preserve the
    // exact locator of an already-open table instead of rebinding it by label.
    let scoped = state.deferred_db_catalogs.is_some()
        || state.desktop_catalog.as_ref().is_some_and(|catalog| {
            relation_paths(catalog, &table).nth(1).is_some()
                || catalog
                    .databases
                    .iter()
                    .filter(|node| node.name == database)
                    .flat_map(|node| &node.schemas)
                    .filter(|node| node.name == schema)
                    .any(|node| node.views.contains(&table))
        });
    // A second press of the same tree item must not create a duplicate
    // editable grid. Explicit new tabs and differently scoped names stay distinct.
    if state.tabs.selected().is_some_and(|tab| {
        tab.kind == datazen_ui_api::TabKind::Table
            && tab.title == table
            && state.create_table.tab != Some(tab.id)
            && match state.bound_table_tabs.get(&tab.id) {
                Some(target) => {
                    target.database == database
                        && target.schema == schema
                        && target.table == table
                        && !state.bound_value_filters.contains_key(&tab.id)
                }
                None => !scoped,
            }
    }) {
        return;
    }
    if !scoped {
        state.open_table_tab(&table);
        return;
    }
    let Some(connection) = state.desktop_connection.clone() else {
        return;
    };
    let Some(session) = state.navigator_value_search_session_generation else {
        return;
    };
    state.open_bound_table_tab(datazen_ui_api::NativeStructureTarget {
        connection,
        session,
        database,
        schema: schema.to_owned(),
        table,
    });
}

pub(crate) fn collapse_all(state: &mut AppState) {
    native_objects::collapse_all(state);
    for section in grouped(state, state.visible_profiles()) {
        state.collapsed.insert(group_key(&section.group));
        for profile in section.connections {
            state
                .collapsed
                .insert(connection_expand_key(&section.group, &profile.id));
        }
    }
}

fn row_key(row: &NavigatorRow) -> Option<String> {
    Some(match row {
        NavigatorRow::Section {
            section: "recent", ..
        } => "nav-group-recent".into(),
        NavigatorRow::Group { group_name, .. } if group_name.is_empty() => "nav-group-all".into(),
        NavigatorRow::Group { group_name, .. } => folder_live::row_key(group_name),
        NavigatorRow::Connection {
            id, section_group, ..
        } if section_group == RECENT_GROUP_KEY => format!("nav-conn-recent-{id}"),
        NavigatorRow::Connection {
            id, section_group, ..
        } if section_group == PINNED_GROUP_KEY => format!("nav-conn-pinned-{id}"),
        NavigatorRow::Connection { id, .. } => format!("nav-conn-{id}"),
        NavigatorRow::Db { db_name, .. } => format!("tree-db-{db_name}"),
        NavigatorRow::Schema {
            db_name,
            schema_name,
            ..
        } => format!("tree-schema-{db_name}-{schema_name}"),
        NavigatorRow::Category { key, .. } => format!("tree-category-{key}"),
        NavigatorRow::Table { item, .. } => format!("tree-table-{}", item.name),
        NavigatorRow::Object { obj, cat_id, .. } => format!("tree-{cat_id}-{}", obj.name),
        NavigatorRow::EmptyGroup { group_name, .. } if group_name.is_empty() => {
            "nav-group-all-empty".into()
        }
        _ => return None,
    })
}

fn bind_context(
    el: El,
    key: Option<&str>,
    state: &AppState,
    row: &NavigatorRow,
    profiles: &[ConnectionProfile],
) -> El {
    match row {
        NavigatorRow::Category { cat_id, .. } | NavigatorRow::Object { cat_id, .. }
            if datazen_ui_api::ObjectKind::from_id(cat_id).is_some() =>
        {
            native_objects::bind_context(el, state, row)
        }
        NavigatorRow::Group { group_name, .. } if group_name.is_empty() => {
            folder_live::bind_ungrouped_menu(el, state)
        }
        NavigatorRow::Group { group_name, .. } => {
            let group = group_name.clone();
            el.on_secondary_press(move |s: &mut AppState, point, _| {
                folder_live::show_menu(s, &group, point)
            })
        }
        NavigatorRow::Connection { id, .. } => {
            if let Some(profile) = profiles.iter().find(|profile| &profile.id == id) {
                let key = row_key(row).unwrap_or_else(|| format!("nav-conn-{id}"));
                connection_menu::bind(el, state, profile, key)
            } else {
                el
            }
        }
        NavigatorRow::Db { db_name, .. } => {
            object_structure::bind_database(state, db_name, el, key.unwrap_or_default())
        }
        NavigatorRow::Schema {
            db_name,
            schema_name,
            ..
        } => {
            object_structure::bind_schema(state, db_name, schema_name, el, key.unwrap_or_default())
        }
        NavigatorRow::Table {
            item,
            db_name,
            cat_id: "tables" | "views",
            ..
        } => object_structure::bind(
            state,
            db_name,
            item.schema.as_deref().unwrap_or_default(),
            &item.name,
            el,
            key.unwrap_or_default(),
        ),
        _ => el,
    }
}

pub(crate) fn render(state: &AppState, dark: bool) -> El {
    let profiles = state.visible_profiles();
    let params = build_params(state, profiles);
    let mut rows = build_navigator_flat_rows(&params);
    let mut tree = col()
        .key("navigator-connections")
        .role("tree")
        .focus_group()
        .focusable(true)
        .tab_index(-1)
        .w_full()
        .flex_height()
        .py(4.0)
        .clip_soft(0.0)
        .scroll(ScrollSpec::default());
    // A connection can be listed twice. Prefer its expanded branch, then the
    // first selected row in display order.
    let selected_key = rows
        .iter()
        .filter_map(|row| match row {
            NavigatorRow::Connection {
                is_selected: true,
                expanded,
                ..
            } => Some((!expanded, row)),
            _ => None,
        })
        .min_by_key(|(collapsed, _)| *collapsed)
        .and_then(|(_, row)| row_key(row));
    if let Some(key) = &selected_key {
        tree = tree.active_descendant(key.clone());
    }

    // Mount once per selection change. After the reveal, scrolling the tree
    // by hand must not bring the selected row back into view.
    if state.navigator_revealed_row != selected_key {
        tree = tree.child(
            rune::el()
                .key("navigator-reveal-selection")
                .absolute(0.0, 0.0)
                .a11y_hidden()
                .on_mount(move |state: &mut AppState, tx| {
                    state.navigator_revealed_row.clone_from(&selected_key);
                    if let Some(key) = &selected_key {
                        tx.scroll_into_view_in("navigator-connections", key.clone());
                    }
                }),
        );
    }

    let drag_targets = super::order_live::Targets::new(state, &rows);
    if let Some(targets) = &drag_targets {
        tree = tree.drawn_rect_into(&targets.viewport);
    }
    let mut emitted_keys = HashMap::new();
    let generation = state.navigator_value_search_session_generation;
    let scope = Rc::new((
        params.active_connection_id,
        saved_object_filter::rendered_owner(state),
    ));
    for (index, row) in rows.iter_mut().enumerate() {
        let (section, opened) = match row {
            NavigatorRow::Connection {
                section_group,
                expanded,
                ..
            } => (section_group.clone(), *expanded),
            _ => (String::new(), false),
        };
        let scope = Rc::clone(&scope);
        let object = native_objects::target(state, row);
        let object_category = match row {
            NavigatorRow::Category {
                cat_id, db_name, ..
            } => datazen_ui_api::ObjectKind::from_id(cat_id).map(|kind| (db_name.clone(), kind)),
            _ => None,
        };
        let kv_count = if let NavigatorRow::KvDb {
            db_name,
            is_selected,
            ..
        } = row
        {
            *is_selected = state
                .native_kv
                .as_ref()
                .is_some_and(|kv| kv.navigator_database_is_selected(db_name));
            state.navigator_objects.count(state, db_name)
        } else {
            None
        };
        let host = TreeRowHostPort {
            kv_count,
            drop_marker: super::order_live::drop_marker(state, row),
            on_action: Some(Rc::new(move |state: &mut AppState, action| match action {
                RowAction::ToggleGroup(group) => state.toggle_expand(&group_key(&group)),
                RowAction::SelectConnection(id) => {
                    if !super::order_live::suppresses_press(state, &id) {
                        expand_connection(state, &id, &section, false);
                    }
                }
                RowAction::OpenConnection(id) => expand_connection(state, &id, &section, false),
                RowAction::ToggleConnection {
                    connection_id,
                    section_group,
                } => {
                    if opened && state.connection_is_open(&connection_id) {
                        state.navigator_connection_branch =
                            Some((connection_id.clone(), section_group.clone()));
                    }
                    expand_connection(state, &connection_id, &section_group, opened);
                }
                RowAction::ToggleDatabase {
                    connection_id,
                    db_name,
                } => toggle_database(state, &connection_id, &db_name),
                RowAction::ToggleCategory { key, .. } => {
                    if let Some((database, kind)) = &object_category {
                        native_objects::toggle(state, &key, database, *kind);
                    } else {
                        state.toggle_expand(&key);
                    }
                }
                RowAction::SelectObject => {
                    if let Some((attachment, target)) = &object {
                        native_objects::open(state, attachment, target.clone());
                    }
                }
                RowAction::ToggleSchema(key) | RowAction::ToggleNamespace(key) => {
                    state.toggle_expand(&key)
                }
                RowAction::SelectTable {
                    name,
                    schema,
                    database,
                } => {
                    let (connection, owner) = scope.as_ref();
                    if connection
                        .as_deref()
                        .is_some_and(|id| !state.connection_is_open(id))
                        || state.navigator_value_search_session_generation != generation
                        || state.connect_loading.is_some()
                    {
                        return;
                    }
                    let schema = schema.as_deref().unwrap_or_default();
                    if saved_object_filter::owns_rendered_leaf(state, owner.as_ref())
                        && saved_object_filter::may_open_rendered_leaf(
                            state, &database, schema, &name,
                        )
                    {
                        state.set_navigator_search_database(&database);
                        open_relation(state, database, schema, name);
                    }
                }
                RowAction::SelectKvDb {
                    connection_id,
                    db_name,
                } => {
                    if state.connection_is_open(&connection_id) {
                        if let Some(index) = db_name.strip_prefix("db").and_then(|n| n.parse().ok())
                        {
                            state.kv_choose_db(index);
                        }
                    }
                }
                RowAction::NewConnection => state.open_connection_dialog(),
            })),
        };
        let mut el = navigator_tree_row(row, dark, &host);
        let key = row_key(row).map(|key| {
            let count = emitted_keys.entry(key.clone()).or_insert(0);
            *count += 1;
            if *count == 1 {
                key
            } else {
                format!("{key}-{}", *count)
            }
        });
        if let Some(key) = &key {
            el = el.key(key);
        }
        if let Some(targets) = &drag_targets {
            el = targets.bind(el, index);
        }
        tree = tree.child(bind_context(el, key.as_deref(), state, row, profiles));
    }
    tree
}

#[cfg(test)]
mod lazy_catalog_tests {
    use super::*;
    use datazen_ui_api::{Catalog, DatabaseNode, SchemaNode};

    #[test]
    fn open_table_keeps_its_scope_after_the_progressive_catalog_is_ready() {
        let db = |name: &str| DatabaseNode {
            name: name.into(),
            schemas: vec![SchemaNode {
                name: "s".into(),
                tables: vec!["orders".into()],
                views: vec![],
            }],
        };
        let mut state = AppState::default();
        state.active = crate::types::Section::Workspace;
        state.desktop_connection = Some("conn".into());
        state.navigator_value_search_session_generation = Some(8);
        state.desktop_catalog = Some(Catalog {
            databases: vec![db("a")],
        });
        state.deferred_db_catalogs = Some(Default::default());
        open_relation(&mut state, "a".into(), "s", "orders".into());
        let first = state.tabs.selected_table().unwrap().id;
        assert_eq!(state.bound_table_tabs.get(&first).unwrap().database, "a");

        state
            .desktop_catalog
            .as_mut()
            .unwrap()
            .databases
            .push(db("b"));
        open_relation(&mut state, "b".into(), "s", "orders".into());
        let second = state.tabs.selected_table().unwrap().id;
        assert_ne!(first, second);
        assert_eq!(state.bound_table_tabs.get(&first).unwrap().database, "a");
        assert_eq!(state.bound_table_tabs.get(&second).unwrap().database, "b");
    }
}
