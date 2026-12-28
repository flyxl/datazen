//! Native schema context menu assembled from the shared React schema-tree menu port.
use rune::El;

use crate::{
    state_def::AppState,
    ui::menu::Item,
    views::navigator::use_navigator_context_menus::deps::schema_tree_menu::{
        build_schema_tree_context_menu_items, BuildSchemaTreeMenuArgs, SchemaTreeMenuSlots,
        SchemaTreeNodeKind,
    },
};

use super::{consume, current, schema_actions, Request, Target};

use super::tree_menu::{self, query_target};

pub(super) fn mount(state: &AppState, request: &Request, dark: bool, layer: &mut Vec<El>) {
    let Target::Schema { database, schema } = &request.target else {
        return;
    };
    let labels = tree_menu::labels();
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
    let features = tree_menu::menu_features(state);
    let mut actions = tree_menu::actions(
        state,
        request,
        &labels,
        query_context.is_some(),
        (!read_only && !safe_mode).then_some(database.as_str()),
        features,
    );
    let mut handlers = SchemaTreeMenuSlots::empty();
    handlers.on_refresh = Some(());
    handlers.on_new_query = query_context.as_ref().map(|_| ());
    handlers.on_query_history = Some(());
    handlers.on_execute_sql_file = actions.contains_key("execute-sql-file").then_some(());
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

    if let Some(item) = drop_schema {
        actions.insert("drop-schema", item);
    }

    tree_menu::mount(request, dark, layer, nodes, actions);
}
