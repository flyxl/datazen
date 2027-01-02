
use crate::components::ai::{AiChatPanelState, AiPendingDraft, AiWriteProposalHostState};
use crate::data_grid::DataGrid;
use crate::sql_editor::SqlEditor;
use crate::types::{QuerySidebarPanel, Section, TableView};
use crate::views::workflow_page::{
    WorkflowConfirmRequest, WorkflowContextMenuRequest, WorkflowListItem,
    WorkflowPanel, WorkflowSideTab, WorkflowStepOrder,
};
use crate::views::HistoryListItem;
use crate::views::{
    InstallWappStep, RunningExecutionCloseRequest, WappFilter, WappRemoveRequest,
};
use crate::views::{
    WorkflowCommandDefinition, WorkflowConnectionOption, WorkflowDraft, WorkflowFormSelect,
};
use std::cell::Cell;

use datazen_ui_api::types::wapp::WappSummary;
use datazen_ui_api::{
    ColumnDraft, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, MemoryWorkspace,
    ProgressSnapshot, Tabs, UnimplementedAdapter,
};
use rune::TextEdit;

mod connection;
mod query_results;
mod query;
mod shell;
pub(crate) mod result_edits;
mod results;

pub(crate) use connection::{KvDraft, ProbeState};
pub use query_results::QueryResultSession;
pub use query::QueryStore;
pub use shell::ShellStore;
pub use crate::query_editor_tabs::QueryEditorDraft;

use crate::components::chart::renderers::RendererCache;
pub(crate) use results::{
    ChartState, NativeExplainState, NativeQueryExportStatus, WorkflowChartExport,
    WorkflowStepChart, WorkflowStepSource,
};
pub use results::{FkBreadcrumb, QueryResultTab, StructureState, WidgetBarsState};

crate::state_macros::state_with_defaults! {
    pub struct AppState(workspace: MemoryWorkspace = MemoryWorkspace::new()) {
        pub query: QueryStore,
        pub shell: ShellStore,
        pub active: Section = Section::Connections,
        pub(crate) hub: crate::views::hub::Hub,
        pub(crate) settings_return_section: Option<Section>,
        pub(crate) workflow_format: crate::views::query_format::WorkflowFormatState,
        pub grid: DataGrid = DataGrid::new(),
        pub(crate) table_drafts: crate::workspace_state::table_drafts::TableDrafts,
        pub workspace: MemoryWorkspace = workspace,
        pub desktop: Box<dyn DesktopAdapter> = Box::new(UnimplementedAdapter),
        pub desktop_connections: Option<Vec<ConnectionProfile>>,
        pub desktop_error: Option<String>,
        pub(crate) native_driver_settings_error: Option<String>,
        pub connections_load_error: Option<String>,
        pub value_presentation_registry:
            crate::support::value_presentation::registry::ValuePresentationRegistry,
        pub tabs: Tabs = Tabs::new(),
        pub(crate) create_table: crate::native_create_table::CreateTable,
        pub(crate) native_admin_create: crate::native_admin_create::AdminCreate,
        pub(crate) native_create_user: crate::native_create_user::NativeCreateUser,
        pub(crate) native_close_database: crate::native_close_database::NativeCloseDatabase,
        pub(crate) navigator_commands: crate::navigator_commands::Commands,
        pub table_page: u32,
        pub(crate) table_page_sizes:
            std::collections::BTreeMap<u32, (crate::workspace_state::TablePageSizeOwner, u32)>,
        pub(crate) table_page_size_picker: Option<(u32, u32, u32)>,
        pub(crate) table_page_size_read: Option<(crate::workspace_state::TablePageSizeOwner, u32, u32)>,
        pub(crate) table_page_size_retry: Option<(crate::workspace_state::TablePageSizeOwner, u32)>,
        pub(crate) time_display_read: crate::workspace_state::time_display::TimeDisplayRead,
        pub(crate) table_page_size_offer: Option<(crate::workspace_state::TablePageSizeOwner, u32)>,
        pub(crate) manual_table_sorts: std::collections::BTreeMap<u32, ColumnSort>,
        pub(crate) table_detail: crate::data_grid::detail::TableDetail,
        pub(crate) table_freeze: crate::data_grid::freeze::TableFreeze,
        pub(crate) table_binary_load: crate::data_grid::binary_load::State,
        pub(crate) table_date_picker: crate::data_grid::date_picker::State,
        pub(crate) column_stats: crate::data_grid::native_column_stats::GridColumnStats,
        pub(crate) column_presentation:
            crate::data_grid::native_column_presentation::GridColumnPresentation,
        pub(crate) table_field_filter: crate::data_grid::field_filter::TableFieldFilter,
        pub filter: Option<ColumnFilter>,
        pub(crate) structured_logic: datazen_ui_api::FilterConnector = datazen_ui_api::FilterConnector::And,
        pub(crate) structured_filter: Vec<datazen_ui_api::FilterCondition>,
        pub filter_column: u32,
        pub filter_editor: TextEdit = TextEdit::new(String::new()),
        pub(crate) filter_sql_request_id: u64,
        pub(crate) navigator_saved_delete: crate::views::navigator_saved_delete::SavedDelete,
        pub(crate) navigator_saved_object_filter: crate::views::navigator_saved_object_filter::Slot,
        pub(crate) navigator_connection_menu: Option<crate::views::NavigatorConnectionMenuRequest>,
        pub(crate) navigator_table_structure_menu:
            Option<crate::views::navigator_object_structure::Request>,
        pub(crate) navigator_relation_action:
            Option<crate::views::navigator_object_structure::PendingAction>,
        pub navigator_filter: TextEdit = TextEdit::new(String::new()),
        pub(crate) navigator_order_drag: crate::views::navigator::order_live::DragState,
        pub(crate) navigator_hidden: bool,
        pub(crate) navigator_revealed_row: Option<String>,
        pub(crate) native_batch_export: crate::views::navigator::native_batch_export::NativeBatchExport,
        pub(crate) navigator_single_export:
            crate::views::navigator::native_batch_export::single::SingleExport,
        pub(crate) native_monitor: crate::views::navigator::native_monitor::NativeMonitor,
        pub(crate) navigator_objects: crate::views::navigator::native_objects::NavigatorObjects,
        pub(crate) navigator_connection_branch: Option<(String, String)>,
        pub(crate) native_folders: crate::views::navigator::folder_live::FolderUi,
        pub recent_connection_ids: Vec<String>,
        pub read_generation: u32,
        pub table_loading: Option<u32>,
        pub(crate) table_read_error: Option<String>,
        pub(crate) native_grid_export: crate::data_grid::native_export::NativeGridExport,
        pub(crate) table_next_probe: Option<crate::workspace_state::TableNextProbe>,
        pub commit_loading: Option<u32>,
        pub(crate) table_commit_error: Option<String>,
        pub(crate) edit_preview: crate::native_edit_preview::NativeEditPreview,
        pub(crate) native_table_transactions:
            crate::native_table_transactions::NativeTableTransactionState,
        pub connect_loading: Option<u32>,
        pub(crate) connecting_connection_id: Option<String>,
        pub(crate) failed_connection_open: Option<(String, String)>,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        pub(crate) onboarding_sample_open: Option<(u32, String, bool)>,
        pub desktop_catalog: Option<datazen_ui_api::Catalog>,
        pub(crate) deferred_db_catalogs: Option<
            std::collections::BTreeMap<String, crate::workspace_state::catalog_deferred::DeferredDatabase>,
        >,
        pub(crate) native_kv: Option<crate::views::native_kv::KvWorkbench>,
        pub(crate) parked_redis:
            std::collections::BTreeMap<String, crate::views::native_kv::KvWorkbench>,
        pub desktop_connection: Option<String>,
        pub table_view: TableView = TableView::Data,
        pub(crate) er_metadata: crate::views::er::metadata::State,
        pub er_schema: Option<(String, String)>,
        pub(crate) er_database_tab: Option<crate::schema_workflows_state::ErDatabaseTab>,
        pub(crate) er_open_menu: crate::views::er::open_table::State,
        #[cfg(not(target_arch = "wasm32"))]
        pub(crate) er_native_export: crate::views::er::native_export::State,
        pub er_selected: Option<String>,
        pub er_search: TextEdit = TextEdit::default(),
        pub er_zoom: f32 = 1.0,
        pub(crate) er_pan: (f32, f32) = (0.0, 0.0),
        pub(crate) er_graph_epoch: u64,
        pub(crate) er_auto_fit_pending: bool,
        pub(crate) er_layered_cache: crate::views::er::mounted_layered::LayoutCache,
        pub(crate) er_collapsed_overrides: std::collections::BTreeMap<String, bool>,
        pub er_graph_interaction: crate::graph_canvas::GraphInteraction,
        pub er_positions: std::collections::BTreeMap<String, (f32, f32)>,
        pub column_drafts: std::collections::BTreeMap<String, Vec<ColumnDraft>>,
        pub(crate) native_column_submission: crate::views::structure::ColumnSubmission,
        pub(crate) connected_column_selection: Option<(u32, u32, String)>,
        pub draft_name: TextEdit = TextEdit::new(String::new()),
        pub draft_type: TextEdit = TextEdit::new(String::new()),
        pub page_size_input: TextEdit = TextEdit::new(String::new()),
        pub max_rows_input: TextEdit = TextEdit::new(String::new()),
        pub settings_error: Option<String>,
        pub(crate) settings_content: crate::views::settings_content_state::SettingsContentState,
        pub(crate) native_mcp_launch_permission: datazen_ui_api::NativeMcpLaunchPermission = datazen_ui_api::NativeMcpLaunchPermission::Unavailable,
        pub(crate) native_mcp_launch_saved: Option<bool>,
        pub(crate) mcp_stdio_editor: crate::views::mcp_stdio_editor::Editor,
        pub(crate) native_mcp_inventory: Option<
            Result<
                datazen_ui_api::NativeMcpClientInventory,
                datazen_ui_api::NativeMcpClientInventoryError,
            >,
        >,
        pub(crate) native_mcp_client:
            crate::views::settings::mcp_client_section_state::McpClientSectionState,
        pub(crate) native_mcp_settings:
            crate::views::settings::mcp_settings_section_state::McpSettingsSectionState,
        pub(crate) native_tunnels: crate::views::tunnels_live::NativeTunnels,
        pub(crate) language_pack_preview: crate::views::LanguagePackPreviewState,
        #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
        pub(crate) general_locale_entry: crate::settings_state::GeneralLocaleEntryWitness,
        pub(crate) installed_language_packs: Option<
            Result<
                Vec<datazen_ui_api::NativeInstalledLanguagePack>,
                datazen_ui_api::NativeInstalledLanguagePacksError,
            >,
        >,
        pub(crate) prompt_settings: crate::views::prompts_live::LivePromptSettings,
        pub(crate) appearance_select: Option<usize>,
        pub(crate) appearance_error: Option<String>,
        pub theme_toggle_open: bool,
        pub connection_search: TextEdit = TextEdit::new(String::new()),
        pub connections_show_all: bool,
        pub home_copied_id: Option<String>,
        pub home_copied_until: Option<f64>,
        pub connection_dialog_open: bool,
        pub(crate) connection_edit: Option<crate::connections_io_state::ConnectionEdit>,
        pub(crate) connection_rename: Option<crate::connections_io_state::ConnectionRename>,
        pub connection_dialog_epoch: u64,
        pub(crate) connection_mutation_id: u64,
        pub(crate) connection_save: crate::connections_io_state::ConnectionSaveState,
        pub import_dialog_open: bool,
        pub(crate) navigator_connection_export: crate::views::navigator::connection_export_live::Slot,
        pub install_wapp_open: bool,
        pub install_wapp_epoch: u64,
        pub install_wapp_step: InstallWappStep = InstallWappStep::Select,
        pub install_wapp_preview: Option<datazen_ui_api::ReviewedWapp>,
        pub install_wapp_inspecting: bool,
        pub install_wapp_installing: bool,
        pub install_wapp_error: Option<String>,
        pub wapps: Vec<WappSummary>,
        pub wapps_loaded: bool,
        pub(crate) wapps_snapshot_known: bool,
        pub(crate) wapps_pending: Option<u32>,
        pub(crate) wapps_generation: u32,
        pub(crate) wapps_list_problem: Option<datazen_ui_api::WappListError>,
        pub wapps_error: Option<String>,
        pub wapp_search: TextEdit = TextEdit::new(String::new()),
        pub wapp_filter: WappFilter = WappFilter::Workspace,
        pub wapp_action_error: Option<String>,
        pub(crate) wapp_action_generation: u64,
        pub(crate) wapp_action_pending: Option<u64>,
        pub wapp_remove_request: Option<WappRemoveRequest>,
        pub wapp_remove_epoch: u64,
        pub(crate) wapp_session_approval:
            Option<crate::views::workspace::wapp_page_host::WappSessionApprovalRequest>,
        pub(crate) wapp_session_approval_epoch: u64,
        pub(crate) workspace_tabs: crate::workspace_tabs_store::WorkspaceTabsStore,
        pub(crate) workspace_shell_states:
            std::collections::BTreeMap<String, crate::views::wapp_page_shell::WappPageShellState>,
        pub(crate) workspace_entry_cache: crate::views::wapp_page_shell::WappEntryCache,
        pub(crate) wapp_page_surface_host:
            Option<std::rc::Rc<dyn crate::views::wapp_page_host::WappPageSurfaceHost>>,
        pub(crate) connection_driver_query: TextEdit = TextEdit::new(""),
        pub connection_name: TextEdit = TextEdit::new(String::new()),
        pub connection_engine: TextEdit = TextEdit::new(String::new()),
        pub(crate) connection_form_snapshots:
            std::collections::BTreeMap<String, crate::connections_io_state::ConnectionFormSnapshot>,
        pub(crate) kv_draft: KvDraft,
        pub connection_address: TextEdit = TextEdit::new(String::new()),
        pub(crate) connection_port: TextEdit = TextEdit::new(""),
        pub connection_username: TextEdit = TextEdit::new(String::new()),
        pub connection_password: TextEdit = TextEdit::new(String::new()),
        pub connection_database: TextEdit = TextEdit::new(String::new()),
        pub connection_error: Option<String>,
        pub(crate) connection_probe_id: u64,
        pub(crate) connection_probe: ProbeState<datazen_ui_api::ConnectionProbeError>,
        pub(crate) connection_ssh_preset: crate::views::connection_ssh_preset::Editor,
        pub navigator_value_search_session_generation: Option<u32>,
        pub(crate) native_object_search: crate::views::navigator::native_object_search::SearchState,
        pub(crate) native_value_search: crate::views::navigator::native_value_search::NativeValueSearch,
        pub(crate) navigator_search_database: Option<(u32, String)>,
        pub value_search_value: TextEdit = TextEdit::new(String::new()),
        pub value_search_mode: u32,
        pub value_search_generation: u32,
        pub value_search_loading: Option<u32>,
        pub value_search_error: Option<String>,
        pub value_search_hits: Vec<datazen_ui_api::ValueSearchHit>,
        pub value_search_query: String,
        pub inbound_refs: Option<Vec<datazen_ui_api::InboundRef>>,
        pub fk_error: Option<String>,
        pub fk_breadcrumbs: Vec<FkBreadcrumb>,
        pub inbound_generation: u32,
        pub inbound_loading: Option<u32>,
        pub structure_generation: u32,
        pub(crate) table_ddl_context: Option<(u32, rune::PointerPress)>,
        pub(crate) bound_table_tabs:
            std::collections::BTreeMap<u32, datazen_ui_api::NativeStructureTarget>,
        pub(crate) bound_value_filters:
            std::collections::BTreeMap<u32, datazen_ui_api::native_navigator_objects::ValuePredicate>,
        pub(crate) bound_table: Option<(
            u32,
            datazen_ui_api::NativeStructureTarget,
            crate::workspace_state::bound_read::BoundRead,
        )>,
        pub(crate) bound_structure: Option<(
            u32,
            datazen_ui_api::NativeStructureTarget,
            Option<Result<datazen_ui_api::TableStructure, String>>,
        )>,
        pub structures: std::collections::BTreeMap<String, StructureState>,
        pub(crate) native_index_dialog: crate::views::native_indexes::IndexDialog,
        pub(crate) connected_fk_actions: Option<crate::workspace_state::ConnectedFkActions>,
        pub widget_bars_generation: u32,
        pub(crate) native_legacy_report_runs:
            crate::views::dashboard::native_legacy_report::LegacyReportRuns,
        pub(crate) native_dashboard_selection: crate::views::dashboard::native_selected::Selection,
        pub widget_bars: std::collections::BTreeMap<u64, WidgetBarsState>,
        pub export_format_index: u32,
        pub export_range: TextEdit = TextEdit::new(String::new()),
        pub export_job: Option<u64>,
        pub export_error: Option<String>,
        pub export_snapshot: Option<ProgressSnapshot>,
        pub import_step: u32,
        pub import_source: TextEdit = TextEdit::new(String::new()),
        pub import_target: TextEdit = TextEdit::new(String::new()),
        pub import_error: Option<String>,
        pub(crate) native_csv: crate::native_csv_state::NativeCsvState,
        pub(crate) table_csv_import: crate::views::native_table_import::TableImport,
        pub(crate) backup_picker_open: bool,
        pub backup_job: Option<u64>,
        pub backup_snapshot: Option<ProgressSnapshot>,
        pub backup_error: Option<String>,
        pub(crate) native_transfer: crate::native_transfer_state::NativeTransferState,
        #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
        pub(crate) native_app_handle: Option<rune::AppHandle<AppState>>,
        pub(crate) native_tools_backup_open: bool,
        pub widget_title: TextEdit = TextEdit::new(String::new()),
        pub widget_query: TextEdit = TextEdit::new(String::new()),
        pub widget_error: Option<String>,
        pub(crate) dashboard_create_error: Option<String>,
        pub(crate) dashboard_report_open: bool,
        pub(crate) stock_sql_prepare_failed: bool,
        pub(crate) basic_dashboard_sql_draft:
            Option<crate::views::dashboard::native_basic_sql_draft::Draft>,
        pub(crate) dashboard_sql_add: Option<crate::views::dashboard::native_stock_create::Draft>,
        pub(crate) workflow_runs: crate::schema_workflows_state::WorkflowRuns,
        pub(crate) compact_workflow_draft: WorkflowDraft = WorkflowDraft::empty(),
        pub workflow_form_open: Option<WorkflowFormSelect>,
        pub workflow_form_input_edits: std::collections::BTreeMap<String, TextEdit>,
        pub workflow_form_connections: Vec<WorkflowConnectionOption>,
        pub workflow_form_commands:
            std::collections::BTreeMap<String, std::rc::Rc<[WorkflowCommandDefinition]>>,
        pub workflow_form_databases: std::collections::BTreeMap<String, Vec<String>>,
        pub workflow_form_databases_loading: std::collections::BTreeSet<String>,
        pub workflow_list: std::rc::Rc<[WorkflowListItem]>,
        pub workflow_list_loading: bool,
        pub(crate) workflow_list_generation: u64,
        pub(crate) workflow_list_refresh_again: bool,
        pub workflow_store_error: Option<String>,
        pub workflow_panels: Vec<WorkflowPanel>,
        pub workflow_active_panel: Option<String>,
        pub(crate) workflow_csv: crate::views::workflow_page::result_csv::WorkflowCsvState,
        pub workflow_active_step: Option<usize>,
        pub workflow_operation_error: Option<String>,
        pub workflow_feedback: String,
        pub(crate) saved_edit_feedback: Option<Result<(), datazen_ui_api::native_workflow_edit::Error>>,
        pub workflow_side_tab: WorkflowSideTab = WorkflowSideTab::Workflows,
        pub workflow_history_items: Vec<HistoryListItem>,
        pub(crate) workflow_history_read: crate::workflow_page_state::HistoryReadState,
        pub workflow_variable_select: Option<String>,
        pub workflow_dir: Option<String>,
        pub(crate) workflow_session_step_order: WorkflowStepOrder = WorkflowStepOrder::Desc,
        pub(crate) workflow_step_order_error: Option<String>,
        pub workflow_confirm_request: Option<WorkflowConfirmRequest>,
        pub workflow_confirm_epoch: u64,
        pub(crate) workflow_add_dashboard: crate::views::dashboard::native_attach::AttachState,
        pub workflow_context_menu: Option<WorkflowContextMenuRequest>,
        pub(crate) workflow_chart_steps:
            std::collections::BTreeMap<std::rc::Rc<str>, WorkflowStepChart>,
        pub(crate) workflow_chart_renderers: RendererCache<(Option<String>, String)>,
        pub(crate) workflow_chart_axis_open: std::collections::HashMap<String, bool>,
        pub(crate) workflow_chart_axes_collapsed: bool,
        pub(crate) workflow_chart_export_id: u64,
        pub(crate) workflow_chart_image_export: Option<WorkflowChartExport>,
        pub workflow_panel_counter: u32,
        pub ai_chat_open: bool,
        pub ai_chat_panel: AiChatPanelState = AiChatPanelState::new(String::new()),
        pub(crate) native_ai_profiles: crate::views::native_ai_profiles::NativeAiSettings,
        pub(crate) ai_workflow_history: crate::views::compact_history::CompactHistory,
        pub ai_memory_enabled: bool,
        pub ai_pending_draft: Option<AiPendingDraft>,
        pub ai_draft_acks_applied: usize,
        pub ai_draft_last_issue: Option<(String, bool, bool)>,
        pub ai_chat_mounted: bool,
        pub ai_write_proposal: AiWriteProposalHostState = AiWriteProposalHostState::new(),

    }
}

impl AppState {
    pub(crate) fn without_demo_data() -> Self {
        Self::initialize(MemoryWorkspace::empty())
    }

    pub(crate) fn demo_fallback_allowed(&self) -> bool {
        self.workspace.allows_demo_fallback()
    }
}
