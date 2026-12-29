//! Mounted Navigator composed from the toolbar and tree ports.

use super::navigator::{folder_live, navigator_toolbar, port_host};
use crate::components::connection::connection_share_dialog::ImportSource;
use crate::state_def::AppState;
use rune::tok;
use rune::{col, El};
use std::rc::Rc;

pub(crate) mod connection_menu;
pub(crate) mod migration_menu;
pub(crate) mod object_structure;
pub(crate) mod saved_delete;
pub(crate) mod saved_object_filter;

/// The Navigator toolbar, search, and scrollable connection/catalog tree.
pub fn navigator_panel(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    if state.sql_search_open() {
        return col()
            .key("datazen-navigator")
            .w(state.navigator_width() as f32)
            .h_full()
            .min_h(0.)
            .fill(theme.bg)
            .child(super::hub::search_panel(state, dark));
    }
    let vm = navigator_toolbar::NavigatorToolbarVm {
        search_query: state.navigator_filter.clone(),
    };
    let mut children = Vec::new();
    navigator_toolbar::build_mounted(
        &vm,
        &navigator_toolbar::NavigatorToolbarHostPort {
            on_new_connection: Some(Rc::new(AppState::open_connection_dialog)),
            on_new_group: Some(Rc::new(folder_live::open_new)),
            on_collapse_all: Some(Rc::new(port_host::collapse_all)),
            on_import: Some(Rc::new(|state| {
                super::navigator::connection_export_live::open_import(
                    state,
                    ImportSource::File,
                    "navigator-import",
                );
            })),
            on_export: state.desktop.supports_native_connection_export().then(|| {
                Rc::new(super::navigator::connection_export_live::open) as Rc<dyn Fn(&mut AppState)>
            }),
            on_refresh: Some(Rc::new(|state| {
                state.sync_desktop_connections();
                if state.session_open() {
                    state.refresh_catalog();
                }
            })),
            on_collapse_sidebar: Some(Rc::new(|state| state.navigator_hidden = true)),
            on_search_values: state.available_navigator_value_search().map(|_| {
                Rc::new(super::navigator::native_value_search::open)
                    as Rc<dyn Fn(&mut AppState, &mut rune::Tx)>
            }),
            ..Default::default()
        },
        Rc::new(|state| &mut state.navigator_filter),
        dark,
        &mut children,
    );
    let tree = port_host::render(state, dark);
    let tree = if state.session_open() {
        col()
            .key("object-tree")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(tree)
    } else {
        tree
    };
    col()
        .key("datazen-navigator")
        .w(state.navigator_width() as f32)
        .h_full()
        .min_h(0.0)
        .fill(theme.bg)
        .children(children)
        .child(tree)
        .child(super::hub::navigator_actions(dark))
}
