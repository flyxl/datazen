//! Shared DataZen UI for native and WebAssembly hosts.
//!
//! Hosts provide the ports in [`datazen_ui_api`]. The native host injects
//! a [`datazen_ui_api::DesktopAdapter`] through [`app_with_adapter`] or [`run_with_adapter`].

pub mod ai_chat_state;
pub mod ai_write_proposal_state;
mod app_approvals;
pub mod components;
pub mod connections_io_state;
pub mod constants;
pub mod data_grid;
mod database_types;
mod global_query_history_state;
pub mod graph_canvas;
pub mod hooks;
pub mod i18n;
pub mod icons;
mod native_admin_create;
mod native_ai_chat;
mod native_close_database;
mod native_create_table;
mod native_create_user;
mod native_query_format;
mod navigator_commands;
pub mod platform;
mod query_database_switch;
mod query_editor_tabs;
mod query_history_clear_state;
mod query_history_state;
mod query_nl2sql;
pub mod relation_metadata;
pub mod session_state;
mod settings_catalog;
pub mod settings_state;
pub mod snippets_state;
pub mod splitter;
pub mod sql_editor;
pub mod state_def;
mod state_macros;
pub mod structure_editor;
pub mod support;
pub mod table_data_connection_state;
pub mod table_data_count_strategy;
pub mod table_data_filter_utils;
pub mod types;
mod worker_reply;

/// Whether the native keyboard consumer can parse this CodeMirror chord.
pub fn native_format_shortcut_is_recognized(chord: &str) -> bool {
    native_query_format::parse_format_chord(chord).is_some()
}
pub mod app;
mod native_app_archive;
mod native_csv_state;
mod native_data_sync_explanation;
mod native_data_sync_state;
mod native_database_transfer_ddl;
mod native_database_transfer_state;
mod native_edit_preview;
mod native_migration_profiles;
mod native_query_close;
mod native_query_transactions;
mod native_result_message;
mod native_row_deletion;
mod native_schema_config;
mod native_schema_deploy_state;
mod native_schema_objects_state;
mod native_schema_tables;
mod native_table_transactions;
mod native_theme_pack;
mod native_transfer_mapping;
mod native_transfer_source;
mod native_transfer_sql_file;
mod native_transfer_state;
#[cfg(target_os = "macos")]
mod native_window_close;
pub mod pane_keys;
pub mod query_tool;
pub mod schema_workflows_state;
pub mod search_state;
mod shell_feedback;
pub mod tools_state;
pub mod ui;
pub mod views;
pub mod wapps_state;
pub mod workflow_page_state;
pub mod workspace_state;
pub mod workspace_tabs_store;

pub use constants::TABLE_PAGE_SIZE;
pub use constants::{
    APP_FONTS, APP_FONT_FAMILIES, NAVIGATOR_WIDTH_DEFAULT, NAVIGATOR_WIDTH_KEY,
    NAVIGATOR_WIDTH_MAX, NAVIGATOR_WIDTH_MIN, RAIL_WIDTH_COLLAPSED, RAIL_WIDTH_EXPANDED,
    SIDEBAR_RAIL_WIDTH_KEY,
};
pub use state_def::AppState;
pub use types::{Section, TableView, Tool};
// T049 (`@datazen/frontend/app` barrel): the shared-app launch surface,
// kept apart from the light port/contract surface like the React barrel.
#[cfg(not(target_arch = "wasm32"))]
pub use app::run_with_adapter;
pub use app::{
    app_with_adapter, app_with_adapter_and_query_tool, app_with_adapter_and_wapp_page_host, run,
};
pub use bootstrap::start_shared_app_state;
pub mod bootstrap;
pub mod commands;
pub use ::datazen_ui_api::Setting;
#[cfg(target_arch = "wasm32")]
pub use app::start;
pub use app::{app_ime, app_key, app_poll, view};
pub use rune::tok::type_;
pub use state_def::StructureState;
pub use views::query_selected;

#[doc(hidden)]
pub mod test_support {
    pub use crate::app::view;
    pub use crate::constants::*;
    pub use crate::views::favorites_section;
    pub use crate::{
        components, constants, data_grid, i18n, icons, relation_metadata, splitter, sql_editor,
        state_def, structure_editor, support, types, ui, views,
    };
    pub use crate::{query_selected, type_, AppState, Section, StructureState, TableView};
    pub use ::datazen_ui_api::*;
    pub use rune::{Env, Runtime};
    pub fn install_wapp_page_surface_host(
        state: &mut AppState,
        host: std::rc::Rc<dyn crate::views::wapp_page_host::WappPageSurfaceHost>,
    ) {
        state.wapp_page_surface_host = Some(host);
    }
    pub fn runtime() -> Runtime<AppState> {
        let env = Env {
            system_dark: true,
            scale: 1.0,
        };
        Runtime::new(AppState::default(), view, (1440.0, 900.0), env)
    }
    pub fn query_editor_input(rt: &Runtime<AppState>) -> Option<rune::ElementInfo> {
        rt.elements().into_iter().find(|node| {
            !node.exiting
                && node.key.as_deref() == Some("input")
                && node
                    .path
                    .split('/')
                    .any(|key| key == sql_editor::QUERY_EDITOR)
        })
    }

    pub fn query_editor_has_focus(rt: &Runtime<AppState>) -> bool {
        query_editor_input(rt).is_some_and(|node| node.focused)
    }

    pub fn answer_save_dialog(rt: &mut Runtime<AppState>, path: Option<&str>) {
        rt.frame(0.0);
        let (kind, _) = rt.file_dialog().expect("the press asked for a save dialog");
        assert_eq!(kind, rune::FileDialogKind::Save);
        rt.resolve_file_dialog(path.map(std::path::PathBuf::from))
            .expect("the dialog answers");
        rt.frame(0.0);
    }
}
