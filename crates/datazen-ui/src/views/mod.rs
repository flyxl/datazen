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
pub mod create_database_dialog;
pub mod create_schema_dialog;
pub mod create_user_dialog;
pub mod database_object_view;
pub mod ddl_view;
pub mod document_connection_view;
pub mod er;
pub mod execute_sql_file_dialog;
pub mod export_dialog;
pub mod foreign_keys_view;
pub mod home;
pub mod import_dialog;
pub mod indexes_view;
pub(crate) mod native_indexes;
pub mod navigator;
pub mod object_browser;
pub mod panel_content_renderer;
pub mod panel_tab_bar;
pub mod pending_plan_dialog;
pub mod privilege_view;
pub mod process_list_view;
pub mod query;
pub mod query_panel;
pub mod result_workspace;
pub mod server_status_view;
pub mod set_value_date_dialog;
pub(crate) mod shell_menu;
pub mod structure_column_table;
pub mod structure_index_table;
pub mod structure_plan_preview;
pub mod structure_view;
pub mod table_clipboard_status;
pub mod table_column_filter;
pub mod table_filter_toolbar;
pub mod table_fk_breadcrumb;
pub mod table_fk_error_banner;
pub mod table_foreign_key_navigation;
pub mod table_load_error_state;
pub mod table_no_primary_key_tip;
pub mod table_pending_changes_bar;
pub mod table_read_only_tip;
pub mod table_status_banners;
pub mod table_structure_editor;
pub mod table_toolbar;
pub mod table_view;
pub mod table_view_clipboard;
pub mod use_connection_tabs;
pub mod use_dirty_index;
pub mod use_kv_workspace_slots;
pub mod use_named_view_menu;
pub mod use_table_actions;
pub mod workspace_mode_sidebar;
// T606: pure tableEditing decisions (editability, navigation, candidates, set value).
pub mod table_editing;
pub mod use_connection_context_menu;
pub mod use_kv_slot_actions;
pub mod use_panel_handlers;
// T612: pure useConnectionWorkspaceMeta derivation (contexts, capabilities, toolbar).
mod use_connection_workspace_meta;
pub use use_connection_workspace_meta::*;

pub(crate) mod connection_ssh_preset;
mod connections;
mod connections_home;
mod dashboards_workflows;
// Both subtrees are `pub`: seg3's data-sync ports and seg4's data-transfer
// ports are consumed across views and by their test bridges.
pub mod data_sync;
// The windows/workspace subtree ports (T436 lands useTransferJobRun here);
// `data_transfer_attached_jobs` carries the shared `JobState`/`JobProgress`
// vocabulary the schema-diff commands shell (T377) re-uses.
pub mod data_transfer;
mod main;
mod native_csv_import;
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
