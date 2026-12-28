//! Shared Rune menu bindings for database and schema nodes.
use std::collections::HashMap;

use datazen_ui_api::{NativeQueryDatabase, TabKind};
use rune::El;

use crate::{
    components::menu_bar::product_feature_enabled,
    i18n::t,
    state_def::AppState,
    types::QuerySidebarPanel,
    ui::{
        kit::kit,
        menu::{context_menu, Item},
    },
    views::navigator::use_navigator_context_menus::deps::{
        native_menu::MenuNode,
        schema_tree_menu::{ProductFeatures, SchemaTreeContextMenuLabels},
    },
};

use super::{consume, current, Request, Target};

pub(super) type Actions = HashMap<&'static str, Item<AppState>>;

pub(super) fn query_target(
    state: &AppState,
    database: &str,
) -> Option<Option<NativeQueryDatabase>> {
    let connection_id = state.desktop_connection.as_deref()?;
    if let Some(mut context) = state.desktop.native_query_database_context() {
        if context.current.connection_id != connection_id
            || !context.choices.iter().any(|choice| choice == database)
        {
            return None;
        }
        context.current.database = database.to_owned();
        return Some(Some(context.current));
    }

    let target = state.desktop.native_query_tool_target()?;
    (target.current.connection_id == connection_id && target.current.database == database)
        .then_some(None)
}

fn open_query_history(state: &mut AppState, new_target: Option<NativeQueryDatabase>) {
    let already_query = state
        .tabs
        .selected()
        .is_some_and(|tab| tab.kind == TabKind::Query);
    let existing = state
        .tabs
        .tabs()
        .iter()
        .find(|tab| tab.kind == TabKind::Query)
        .map(|tab| tab.id);
    let created = !already_query && existing.is_none();
    let opened = match (already_query, existing) {
        (true, _) => true,
        (false, Some(tab)) => state.select_tab(tab),
        (false, None) => state.open_query_tab("Query").is_some(),
    };
    if !opened {
        return;
    }
    if created {
        if let (Some(tab), Some(target)) = (state.tabs.selected().map(|tab| tab.id), new_target) {
            state.query_database_targets.insert(tab, target);
        }
    }
    state.select_query_sidebar(QuerySidebarPanel::History);
}

pub(super) fn labels() -> SchemaTreeContextMenuLabels {
    SchemaTreeContextMenuLabels {
        refresh: t("connWin.refresh").to_owned(),
        new_query: t("common.newQuery").to_owned(),
        query_history: t("main.ctx.queryHistory").to_owned(),
        copy_name: t("common.copyName").to_owned(),
        new_table: t("common.newTable").to_owned(),
        view_er_diagram: t("schemaTree.viewErDiagram").to_owned(),
        execute_sql_file: t("common.executeSqlFile").to_owned(),
        data_transfer: t("common.dataTransfer").to_owned(),
        compare_schema: t("schemaTree.compareSchema").to_owned(),
        compare_data: t("schemaTree.compareData").to_owned(),
        drop_schema: t("schemaTree.dropSchema").to_owned(),
        ..Default::default()
    }
}

pub(super) fn menu_features(state: &AppState) -> ProductFeatures {
    let supported = super::super::migration_menu::available(state);
    ProductFeatures {
        data_transfer: supported && product_feature_enabled("dataTransfer"),
        schema_diff: supported && product_feature_enabled("schemaDiff"),
        data_sync: supported && product_feature_enabled("dataSync"),
    }
}

pub(super) fn actions(
    state: &AppState,
    request: &Request,
    labels: &SchemaTreeContextMenuLabels,
    can_query: bool,
    file_database: Option<&str>,
    features: ProductFeatures,
) -> Actions {
    let schema_node = matches!(request.target, Target::Schema { .. });
    let target_parts = move |target: Target| match target {
        Target::Database(database) if !schema_node => Some((database, None)),
        Target::Schema { database, schema } if schema_node => Some((database, Some(schema))),
        _ => None,
    };
    let file_target = file_database.and_then(|database| {
        let id = state.desktop_connection.as_deref()?;
        crate::app::native_workspace_sql_file::target(state, id, database)
    });
    let file_name = file_target.as_ref().and_then(|target| {
        state
            .desktop_connections
            .as_ref()?
            .iter()
            .find(|profile| profile.id == target.connection_id)
            .map(|profile| profile.name.clone())
    });

    let mut actions = Actions::new();
    let refresh_lease = request.lease.clone();
    actions.insert(
        "refresh",
        Item::new(labels.refresh.clone()).on_select(move |state| {
            let Some(request) = consume(state, &refresh_lease) else {
                return;
            };
            if current(state, &request) {
                state.refresh_catalog();
            }
        }),
    );

    if can_query {
        let query_lease = request.lease.clone();
        actions.insert(
            "new-query",
            Item::new(labels.new_query.clone()).on_select_tx(move |state, tx| {
                let Some(request) =
                    consume(state, &query_lease).filter(|request| current(state, request))
                else {
                    return;
                };
                let Some((database, _)) = target_parts(request.target) else {
                    return;
                };
                let Some(target) = query_target(state, &database) else {
                    return;
                };
                let Some(tab) = state.open_query_tab("Query") else {
                    return;
                };
                if let Some(target) = target {
                    state.query_database_targets.insert(tab, target);
                }
                state.sql.focus();
                tx.focus("sql-editor-scroll", tx.by_keys());
            }),
        );
    }

    let history_lease = request.lease.clone();
    actions.insert(
        "query-history",
        Item::new(labels.query_history.clone()).on_select(move |state| {
            let Some(request) =
                consume(state, &history_lease).filter(|request| current(state, request))
            else {
                return;
            };
            let Some((database, _)) = target_parts(request.target) else {
                return;
            };
            open_query_history(state, query_target(state, &database).flatten());
        }),
    );

    if let (Some(target), Some(connection_name)) = (file_target, file_name) {
        let file_lease = request.lease.clone();
        actions.insert(
            "execute-sql-file",
            Item::new(labels.execute_sql_file.clone()).on_select_tx(move |state, tx| {
                let Some(request) =
                    consume(state, &file_lease).filter(|request| current(state, request))
                else {
                    return;
                };
                if state.desktop.read_native_safe_mode() != Ok(false) {
                    return;
                }
                let Some(actual) = crate::app::native_workspace_sql_file::target(
                    state,
                    &target.connection_id,
                    &target.database,
                ) else {
                    return;
                };
                if actual != target {
                    return;
                }
                crate::app::native_workspace_sql_file::open(
                    state,
                    tx,
                    &actual,
                    connection_name.clone(),
                    request.opener,
                );
            }),
        );
    }

    let migration_lease = request.lease.clone();
    let migration_items = super::super::migration_menu::items(state, move |state| {
        let request = consume(state, &migration_lease).filter(|request| current(state, request))?;
        let (database, schema) = target_parts(request.target)?;
        Some(crate::native_transfer_state::MigrationSource {
            connection: state.desktop_connection.clone()?,
            database,
            schema,
        })
    });
    let ids = [
        (features.data_transfer, "data-transfer"),
        (features.schema_diff, "compare-schema"),
        (features.data_sync, "compare-data"),
    ]
    .into_iter()
    .filter_map(|(enabled, id)| enabled.then_some(id));
    actions.extend(ids.zip(migration_items));
    actions
}

pub(super) fn mount(
    request: &Request,
    dark: bool,
    layer: &mut Vec<El>,
    nodes: Vec<MenuNode<()>>,
    mut actions: Actions,
) {
    let (key, mut allow_separator) = match request.target {
        Target::Database(_) => ("navigator-sqlite-database", false),
        Target::Schema { .. } => ("navigator-sqlite-schema", true),
        Target::Table(_) => return,
    };
    let close_lease = request.lease.clone();
    let anchor = rune::el().size(0.0, 0.0).a11y_hidden();
    let mut menu = context_menu::<AppState>(key, anchor, Some(request.point));
    for node in nodes {
        match node {
            MenuNode::Item { id, .. } => {
                if let Some(item) = actions.remove(id.as_str()) {
                    menu = menu.item(item);
                    allow_separator = true;
                }
            }
            MenuNode::Separator if allow_separator => menu = menu.separator(),
            MenuNode::Separator | MenuNode::Submenu { .. } => {}
        }
    }
    let _ = menu
        .on_close(move |state| {
            let _ = consume(state, &close_lease);
        })
        .build(kit(dark), layer);
}
