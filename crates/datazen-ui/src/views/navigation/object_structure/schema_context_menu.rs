//! Native schema context menu assembled from the shared React schema-tree menu port.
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
        menu::{context_menu, Item, Menu},
    },
    views::navigator::use_navigator_context_menus::deps::{
        native_menu::MenuNode,
        schema_tree_menu::{
            build_schema_tree_context_menu_items, BuildSchemaTreeMenuArgs, ProductFeatures,
            SchemaTreeContextMenuLabels, SchemaTreeMenuSlots, SchemaTreeNodeKind,
        },
    },
};

use super::{consume, current, schema_actions, Request, Target};

type Actions = HashMap<&'static str, Item<AppState>>;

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

pub(super) fn open_query_history(state: &mut AppState, new_target: Option<NativeQueryDatabase>) {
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

fn labels() -> SchemaTreeContextMenuLabels {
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

fn append_nodes(
    mut menu: Menu<AppState>,
    nodes: Vec<MenuNode<()>>,
    actions: &mut Actions,
) -> Menu<AppState> {
    for node in nodes {
        match node {
            MenuNode::Item { id, .. } => {
                if let Some(item) = actions.remove(id.as_str()) {
                    menu = menu.item(item);
                }
            }
            MenuNode::Separator => menu = menu.separator(),
            MenuNode::Submenu { .. } => {}
        }
    }
    menu
}

fn menu_features(state: &AppState) -> ProductFeatures {
    let supported = super::super::migration_menu::available(state);
    ProductFeatures {
        data_transfer: supported && product_feature_enabled("dataTransfer"),
        schema_diff: supported && product_feature_enabled("schemaDiff"),
        data_sync: supported && product_feature_enabled("dataSync"),
    }
}

pub(super) fn mount(state: &AppState, request: &Request, dark: bool, layer: &mut Vec<El>) {
    let Target::Schema { database, schema } = &request.target else {
        return;
    };
    let labels = labels();
    let read_only = state
        .desktop
        .native_query_tool_target()
        .is_none_or(|target| target.connection_read_only);
    let safe_mode = state.desktop.read_native_safe_mode() != Ok(false);
    let query_context = query_target(state, database);
    let create_table = super::create_table_item(state, request);
    let drop_schema = schema_actions::drop_item(state, request);
    let view_er = state
        .navigator_schema_er_available(database, schema)
        .then_some(());
    let file_target = if read_only || safe_mode {
        None
    } else {
        state
            .desktop_connection
            .as_deref()
            .and_then(|id| crate::app::native_workspace_sql_file::target(state, id, database))
    };
    let file_name = file_target.as_ref().and_then(|target| {
        state
            .desktop_connections
            .as_ref()?
            .iter()
            .find(|profile| profile.id == target.connection_id)
            .map(|profile| profile.name.clone())
    });

    let features = menu_features(state);
    let mut handlers = SchemaTreeMenuSlots::empty();
    handlers.on_refresh = Some(());
    handlers.on_new_query = query_context.as_ref().map(|_| ());
    handlers.on_query_history = Some(());
    handlers.on_execute_sql_file = file_target.as_ref().and(file_name.as_ref()).map(|_| ());
    handlers.on_copy_name = Some(());
    handlers.on_view_er_diagram = view_er;
    handlers.on_new_table = create_table.as_ref().map(|_| ());
    handlers.on_data_transfer = features.data_transfer.then_some(());
    handlers.on_compare_schema = features.schema_diff.then_some(());
    handlers.on_compare_data = features.data_sync.then_some(());
    handlers.on_drop_schema = drop_schema.as_ref().map(|_| ());
    let nodes = build_schema_tree_context_menu_items(BuildSchemaTreeMenuArgs {
        kind: SchemaTreeNodeKind::Schema,
        labels: &labels,
        handlers,
        read_only,
        safe_mode,
        show_open_structure: false,
        show_er_focus: false,
        show_export: None,
        show_batch_export: None,
        show_new_table: true,
        category_id: None,
        features,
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

    if query_context.is_some() {
        let query_lease = request.lease.clone();
        actions.insert(
            "new-query",
            Item::new(labels.new_query.clone()).on_select_tx(move |state, tx| {
                let Some(request) =
                    consume(state, &query_lease).filter(|request| current(state, request))
                else {
                    return;
                };
                let Target::Schema { database, .. } = request.target else {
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
            let Target::Schema { database, .. } = request.target else {
                return;
            };
            open_query_history(state, query_target(state, &database).flatten());
        }),
    );

    if let (Some(target), Some(connection_name)) = (file_target.clone(), file_name.clone()) {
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

    let copy_lease = request.lease.clone();
    actions.insert(
        "copy-schema-name",
        Item::new(labels.copy_name.clone()).on_select_tx(move |state, tx| {
            let Some(request) = consume(state, &copy_lease) else {
                return;
            };
            if !current(state, &request) {
                return;
            }
            if let Target::Schema { schema, .. } = request.target {
                tx.copy(schema);
            }
        }),
    );

    if view_er.is_some() {
        let er_lease = request.lease.clone();
        actions.insert(
            "view-er-diagram",
            Item::new(labels.view_er_diagram.clone()).on_select_tx(move |state, tx| {
                let Some(request) =
                    consume(state, &er_lease).filter(|request| current(state, request))
                else {
                    return;
                };
                let Target::Schema { database, schema } = request.target else {
                    return;
                };
                if let Some(id) =
                    state.open_navigator_schema_er_tab(database, schema, request.opener)
                {
                    tx.scroll_into_view_in("tab-strip", format!("tab-{id}"));
                    tx.focus(format!("tab-close-{id}"), tx.by_keys());
                }
            }),
        );
    }

    if let Some(item) = create_table {
        actions.insert("new-table", item);
    }

    let migration_lease = request.lease.clone();
    let migration_items = super::super::migration_menu::items(state, move |state| {
        let request = consume(state, &migration_lease).filter(|request| current(state, request))?;
        let Target::Schema { database, schema } = request.target else {
            return None;
        };
        Some(crate::native_transfer_state::MigrationSource {
            connection: state.desktop_connection.clone()?,
            database,
            schema: Some(schema),
        })
    });
    let mut migration_ids = Vec::new();
    if features.data_transfer {
        migration_ids.push("data-transfer");
    }
    if features.schema_diff {
        migration_ids.push("compare-schema");
    }
    if features.data_sync {
        migration_ids.push("compare-data");
    }
    for (id, item) in migration_ids.into_iter().zip(migration_items) {
        actions.insert(id, item);
    }
    if let Some(item) = drop_schema {
        actions.insert("drop-schema", item);
    }

    let close_lease = request.lease.clone();
    let anchor = rune::el().size(0.0, 0.0).a11y_hidden();
    let menu = context_menu::<AppState>("navigator-sqlite-schema", anchor, Some(request.point));
    let menu = append_nodes(menu, nodes, &mut actions);
    let _ = menu
        .on_close(move |state| {
            let _ = consume(state, &close_lease);
        })
        .build(kit(dark), layer);
}
