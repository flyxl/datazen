//! Actions for the current schema node.
use rune::El;

use crate::{i18n::t, state_def::AppState, ui::menu::Item};

use super::{consume, current, schema_actions, Request, Target};

use super::tree_menu::{self, query_target};

pub(super) fn mount(state: &AppState, request: &Request, dark: bool, layer: &mut Vec<El>) {
    let Target::Schema { database, schema } = &request.target else {
        return;
    };
    let read_only = state
        .desktop
        .native_query_tool_target()
        .is_none_or(|target| target.connection_read_only);
    let safe_mode = state.desktop.read_native_safe_mode() != Ok(false);
    let query_context = query_target(state, database);
    let create_table = super::create_table_item(state, request);
    let drop_schema = schema_actions::drop_item(state, request);
    let view_er = state.navigator_schema_er_available(database, schema);
    let mut actions = tree_menu::actions(
        state,
        request,
        query_context.is_some(),
        (!read_only && !safe_mode).then_some(database.as_str()),
    );
    let copy_lease = request.lease.clone();
    actions.main.push(
        Item::new(t("common.copyName")).on_select_tx(move |state, tx| {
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

    if view_er {
        let er_lease = request.lease.clone();
        actions
            .main
            .push(
                Item::new(t("schemaTree.viewErDiagram")).on_select_tx(move |state, tx| {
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

    if !read_only {
        actions.main.extend(create_table);
        actions.drop_object = drop_schema;
    }

    tree_menu::mount(request, dark, layer, actions);
}
