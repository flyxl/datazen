//! View modules.

mod ai_chat;
mod app_root;
mod backup;
mod chrome;
mod connection_open_view;
mod connection_page;
#[cfg(test)]
mod connection_page_tests;
mod connection_workspace_home;
pub mod content_status_bar;
pub mod content_toolbar;
pub mod content_view;
pub mod content_view_dialogs;
pub mod content_view_drawers;
mod context_path;
pub mod create_database_dialog;
pub mod create_schema_dialog;
pub mod create_user_dialog;
pub mod database_object_view;
pub mod ddl_view;
pub mod document_connection_view;
pub mod er;
pub mod execute_sql_file_dialog;
pub mod export_dialog;
pub mod home;
pub(crate) mod hub;
pub mod import_dialog;
pub mod indexes_view;
pub(crate) mod native_indexes;
pub mod navigator;
pub mod object_browser;
pub use context_path::format_context_path;
pub mod panel_tab_bar;
pub mod pending_plan_dialog;
pub mod privilege_view;
pub mod process_list_view;
pub mod query;
pub mod result_workspace;
pub mod server_status_view;
pub(crate) mod shell_menu;
pub mod structure_column_table;
pub mod structure_index_table;
pub mod structure_plan_preview;
pub mod structure_view;
// Public view paths also serve embedders of these standalone controls.
pub use crate::components::data_table::{
    set_value_date_dialog, table_column_filter, table_filter_toolbar,
};
pub mod table_pending_changes_bar;
pub mod table_status_banners;
pub mod table_structure_editor;

pub(crate) mod connection_ssh_preset;
mod connections;
mod connections_home;
mod dashboards_workflows;
// Both subtrees are `pub`: seg3's data-sync ports and seg4's data-transfer
// ports are consumed across views and by their test bridges.
pub mod data_sync;
pub mod data_transfer;
mod main;
mod native_csv_import;
mod query_favorites;
mod transfer_forms;
pub use query_favorites::favorites_section;
pub use transfer_forms::{backup_section, export_section, import_section, progress_panel};
pub(crate) mod native_table_import;
pub(crate) mod native_transfer;
// The windows/dashboard subtree ports (T018: AddToDashboardDialog is its
// first); the dashboards page itself stays in dashboards_workflows.rs.
pub mod dashboard;
// The windows/onboarding subtree ports (T021: BrandSidebar is its first).
pub mod onboarding;
// The windows/schema-diff subtree ports (T025: the deploy panel is its first).
mod modals;
mod navigation;
pub mod schema_diff;
pub(crate) use navigation::connection_menu::Request as NavigatorConnectionMenuRequest;
pub(crate) use navigation::object_structure as navigator_object_structure;
pub(crate) use navigation::saved_delete as navigator_saved_delete;
pub(crate) use navigation::saved_object_filter as navigator_saved_object_filter;
pub(crate) mod settings;
pub(crate) use settings::installed_language_packs_live::{
    retire_preview as retire_language_pack_preview, PreviewState as LanguagePackPreviewState,
};
pub(crate) use settings::native_data_browsing_settings;
pub(crate) use settings::native_time_display_live;
mod rune_web_tool_page;
pub(crate) mod structure;
mod tools_ops;
mod tools_sync;
mod wapps;
mod workflow;
pub(crate) use workflow::command_sql_input;
pub(crate) use workflow::native_command_catalog;
pub(crate) use workflow::native_edit_step;
pub(crate) mod workspace;

pub use ai_chat::*;
pub use app_root::*;
#[allow(unused_imports)] // the Backup window (T026-S2) is the production consumer
pub use backup::*;
pub use chrome::*;
pub use connection_page::*;
pub use connection_workspace_home::*;
pub use connections::*;
pub use connections_home::*;
pub use content_status_bar::*;
pub use content_toolbar::*;
pub use content_view::*;
pub use content_view_dialogs::*;
pub use dashboards_workflows::*;
#[allow(unused_imports)] // the Data Sync window (T270) is the production consumer
pub use data_sync::*;
#[allow(unused_imports)] // the editor shell (T023-S2) is the production consumer
pub use data_transfer::*;
pub use er::er_view;
pub use main::*;
pub use modals::*;
pub use navigation::*;
pub use settings::*;
pub use structure::*;
pub use tools_ops::*;
pub use tools_sync::*;
pub use wapps::*;
pub use workflow::*;
pub use workspace::*;

pub(crate) mod native_kv;
