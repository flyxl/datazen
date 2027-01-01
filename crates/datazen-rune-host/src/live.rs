//! The live adapter: the shared UI's seam over real use cases (N3).
//!
//! Real IO never runs on the UI frame loop (plan invariant 3): every job
//! goes to one worker thread that owns a tokio runtime, and the answers
//! come back through [`DesktopAdapter::poll_jobs`]. N3 wires opening a
//! connection — resolve the driver through `datazen`'s registry (never a
//! second registration), connect, read the catalog through the driver's
//! catalog contract — and the connection list still answers through the
//! file store's use case, whose futures are always ready.

use datazen::connection::application::ConnectionService;
use datazen::connection::domain::ConnectionRepository;
use datazen::dashboard::application::create::create_widget_from_sql;
use datazen::dashboard::domain::repository as dashboard_rules;
use datazen::dashboard::domain::repository::DashboardRepositoryError;
use datazen::dashboard::domain::types::ViewMode;
use datazen::execution::application::orchestration::RuntimeConnectionUseCases;
use datazen::execution::application::ConnectionUseCases as _;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::execution::target::ExecutionTarget;
use datazen::schema::CachedColumns;
use datazen::shared::context::RequestContext;
use datazen::shared::error::{ApiError, ApiErrorCode};
use datazen::shared::id::{ConnectionId, Counter};
use datazen::table_browsing::api::{
    read_native_table_page_with_plan, read_table_page, NativeTableDefaultOrder, TableReadRequest,
    TargetBinding, TargetCommandRunner,
};
use datazen::table_editing::change_set::{
    CommitPendingChangesRequest, PendingRowChange, RowChangeTableContext,
};
use datazen::table_editing::ports::ArtifactChunkReader;
use datazen::table_editing::{commit_changes, preview_changes, ConnectionFacts, TableColumnSource};
use datazen::workflow::application::registry::WorkflowRegistry;
use datazen::workflow::domain::model::{WorkflowDefinition, WorkflowStep, WorkflowVisibility};
use datazen_driver_api::filters::{FilterCondition, SortCondition};
use datazen_driver_api::{ConnectionHandle, DatabaseDriver, TableType, Value as Cell};
use datazen_driver_bundle::file as local_db;
use datazen_ui_api::native_kv::{KvProbeError, KvRead, KvReply};
use datazen_ui_api::ports::{ConnectionPort, PreferencesPort, TunnelPort};
use datazen_ui_api::{
    AdapterDelivery, AdapterJob, Catalog, ColumnFilter, ColumnSort, ConnectionDraft,
    ConnectionProbeError, ConnectionProfile, DashboardWidget, DatabaseNode, DesktopAdapter,
    KeymapAction, KeymapPreset, NativeKeymapSettings, NativeQueryArtifact, NativeQueryPage,
    NativeQueryScriptPage, NativeTablePage, NativeTableRowCount, ProgressSnapshot,
    QueryExecutionStats, SchemaNode, Snippet, TablePage, TableStructure, ValueSearchHit, Workflow,
    WorkflowStepResult, DESKTOP_NOT_IMPLEMENTED,
};
use datazen_ui_api::{FavoriteSpec, ImportPreview, ImportedConnectionSpec, InboundRef};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

/// Use the linked bundle's factories, including their shared resource providers.
pub(crate) fn host_registry() -> DriverRegistry {
    DriverRegistry::with_factories(datazen_driver_bundle::factories())
        .expect("the basic driver factories admit at construction")
}

#[path = "live/binary_cell_file.rs"]
mod binary_cell_file;
mod workflow_host;
use workflow_host::LiveWorkflowHost;
#[path = "live/grid_export.rs"]
mod grid_export;
#[path = "live_table_targets.rs"]
mod live_table_targets;
#[path = "live_table_transaction.rs"]
mod live_table_transaction;
#[cfg(all(test, target_os = "macos"))]
#[path = "live/logging_settings_tests.rs"]
mod logging_settings_tests;
#[path = "live/native_ai_workflow_tool_settings.rs"]
mod native_ai_workflow_tool_settings;
#[path = "native_kv.rs"]
mod native_kv;
#[path = "native_kv_string_search.rs"]
mod native_kv_string_search;
#[path = "live/native_mcp_admin.rs"]
mod native_mcp_admin;
#[path = "live/navigator_batch_export.rs"]
mod navigator_batch_export;
#[path = "live/settings_export.rs"]
mod settings_export;
#[path = "live/table_export.rs"]
mod table_export;
#[path = "live/preferences.rs"]
mod preferences;
#[path = "live/query_catalog_refresh.rs"]
mod query_catalog_refresh;
#[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
#[path = "live/retained_table_time_display.rs"]
mod retained_table_time_display;
#[path = "live/value_presentation_settings.rs"]
mod value_presentation_settings;
#[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
use retained_table_time_display::{
    port as retained_time_display, Refusal as TimeDisplayReadRefusal,
};
#[cfg(all(
    test,
    target_os = "linux",
    feature = "native-retained-table-time-display"
))]
#[path = "live/retained_table_time_display_fifo_tests.rs"]
mod retained_table_time_display_fifo_tests;
#[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
use datazen_ui_api::native_table_time_display as time_display_dto;
#[path = "live/native_admin_create.rs"]
mod native_admin_create;
#[path = "live/native_close_database.rs"]
mod native_close_database;
mod native_drop;
use native_drop::DropObject;
mod native_relation;
use native_relation::RelationAction;
mod job_admission;
#[path = "live/navigator_objects.rs"]
mod navigator_objects;
mod navigator_values;
mod sql_jobs;
mod table_filters;
mod table_schema_receipt;
mod toolbar_clear;
use live_table_targets::LiveTableTargets;
use table_filters::structured_conditions;
#[cfg(test)]
#[path = "live/data_browsing_settings_tests.rs"]
mod data_browsing_settings_tests;
mod driver_catalog;
mod editor_transactions;
mod fk_prediction;
#[path = "live_backup_window_port.rs"]
mod live_backup_window_port;
#[path = "live_chart_export.rs"]
mod live_chart_export;
#[path = "live_csv_import.rs"]
mod live_csv_import;
#[path = "live_data_sync.rs"]
mod live_data_sync;
#[path = "live_database_transfer.rs"]
mod live_database_transfer;
#[path = "live_migration_profiles.rs"]
mod live_migration_profiles;
#[path = "live_prompts.rs"]
mod live_prompts;
#[path = "live_query_command.rs"]
mod live_query_command;
#[path = "live_query_export.rs"]
mod live_query_export;
#[path = "live_reference_preview.rs"]
mod live_reference_preview;
#[cfg(all(
    feature = "native-query-regex",
    target_os = "linux",
    target_arch = "x86_64",
    target_pointer_width = "64"
))]
#[path = "live_regex.rs"]
mod live_regex;
#[path = "live_restore.rs"]
mod live_restore;
#[path = "live_result_write.rs"]
mod live_result_write;
#[cfg(feature = "native-sql-formatter")]
#[path = "live_sql_format.rs"]
mod live_sql_format;
#[path = "live_sql_transfer.rs"]
mod live_sql_transfer;
#[path = "live_sync.rs"]
mod live_sync;
#[path = "live_sync_child.rs"]
mod live_sync_child;
#[path = "live_sync_recovery.rs"]
mod live_sync_recovery;
#[path = "live_transfer.rs"]
mod live_transfer;
#[path = "live_transfer_scope.rs"]
mod live_transfer_scope;
#[path = "live_transfer_sql_file.rs"]
mod live_transfer_sql_file;
#[path = "native_ai_chat.rs"]
mod native_ai_chat;
#[path = "live/query_dashboard.rs"]
mod query_dashboard;
#[cfg(test)]
#[path = "live/query_dashboard_tests.rs"]
mod query_dashboard_tests;
mod query_script;
pub(crate) mod report_monitor;
mod table_toolbar;
#[path = "live_transfer/insert.rs"]
mod transfer_insert;
#[path = "live_transfer/support.rs"]
mod transfer_support;
use datazen_ui_api::native_csv_import::{CsvImportChoice, CsvImportReview, ImportWrite};
use datazen_ui_api::native_migration_profiles as migration_profiles;
#[path = "live_query_tool_metadata.rs"]
mod live_query_tool_metadata;
use datazen_ui_api::native_query_tool_metadata::{
    ReadError as QueryToolReadError, ReadReceiver as QueryToolReadReceiver,
    ReadReply as QueryToolReadReply, ReadRequest as QueryToolReadRequest,
};
use datazen_ui_api::native_transfer::{
    FileReadComparison, NativeTransferRequest, TransferChoice, TransferSide,
};

enum WorkflowRunTarget {
    LegacyName(String),
    SavedId(String),
}

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
use datazen_ui_api::native_dashboard_workflow_widget as workflow_widget_ui;

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
enum NativeWorkflowWidgetJob {
    Interactive {
        operation: workflow_widget_ui::Operation,
        ticket: workflow_widget_ui::Ticket,
        reply: tokio::sync::oneshot::Sender<workflow_widget_ui::Outcome>,
    },
    Check(tokio::sync::oneshot::Sender<bool>),
    Run(tokio::sync::oneshot::Sender<Option<uuid::Uuid>>),
}

/// A job on the worker's channel, with the generation the UI expects back.
enum HostJob {
    NativeMcpClient {
        epoch: u64,
        action: datazen_ui_api::NativeMcpClientAction,
    },
    ReadQueryTool {
        request: QueryToolReadRequest,
        reply: std::sync::mpsc::SyncSender<QueryToolReadReply>,
    },
    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    RunNativeWorkflowWidget {
        intent: crate::dashboards::workflow_widget_history::RunIntent,
        owner: QueuedSqlOwner,
        main_id: String,
        operation: NativeWorkflowWidgetJob,
    },
    PreviewTableRead {
        epoch: u64,
        session: QueuedSqlAdmission,
        table: String,
        page: u32,
        page_size: u32,
        default_order: NativeTableDefaultOrder,
        count_strategy: Option<datazen_driver_api::CountStrategy>,
        sort: Option<ColumnSort>,
        filter: Option<ColumnFilter>,
        structured: Vec<datazen_ui_api::FilterCondition>,
        raw_preview: Option<String>,
    },
    #[cfg(unix)]
    QueryRetention(
        datazen_ui_api::native_query_retention::Owner,
        datazen_ui_api::native_query_retention::Request,
        crate::history::query_retention_worker::Reply,
    ),
    #[cfg(target_os = "linux")]
    CombinedRetention(
        datazen_ui_api::native_combined_retention::Owner,
        datazen_ui_api::native_combined_retention::Request,
        crate::history::combined_retention_worker::Reply,
    ),
    SavedDelete(
        datazen_ui_api::native_saved_delete::Request,
        std::sync::mpsc::Sender<datazen_ui_api::native_saved_delete::Outcome>,
    ),
    CancelSavedDelete(datazen_ui_api::native_saved_delete::Owner),
    #[cfg(unix)]
    SavedObjectFilter(
        datazen_ui_api::native_saved_object_filter::Request,
        std::sync::mpsc::Sender<datazen_ui_api::native_saved_object_filter::Outcome>,
    ),
    #[cfg(unix)]
    LegacySnippets(
        datazen_ui_api::native_legacy_snippets::Request,
        std::sync::mpsc::Sender<
            Result<
                datazen_ui_api::native_legacy_snippets::Outcome,
                datazen_ui_api::native_legacy_snippets::Error,
            >,
        >,
    ),
    NavigatorBatchExport(navigator_batch_export::Work),
    GridExport {
        work: grid_export::Work,
        #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
        owner: datazen_ui_api::native_grid_export::Page,
    },
    NavigatorObjects(
        datazen_ui_api::native_navigator_objects::Request,
        std::sync::mpsc::Sender<Result<datazen_ui_api::native_navigator_objects::Reply, String>>,
    ),
    SqlCommand(sql_jobs::Command),
    DetachedSync(live_sync_child::Envelope),
    NativePrompts {
        epoch: u64,
        request: datazen_ui_api::native_prompts::NativePromptRequest,
    },
    ReadFileSchemaCatalog {
        epoch: u32,
        side: TransferSide,
        choice: TransferChoice,
        expected_file: Option<String>,
    },
    ReadNamedFileTransferTable {
        epoch: u32,
        side: TransferSide,
        choice: TransferChoice,
        expected_identity: String,
    },
    ReadNativeMigrationHistory {
        epoch: u64,
        operation: datazen_ui_api::native_transfer::MigrationOperation,
    },
    NativeMigrationProfiles {
        epoch: u64,
        kind: migration_profiles::Kind,
        request: migration_profiles::Request,
    },
    RecoverNativeSyncHistory {
        epoch: u64,
        run: datazen_ui_api::native_transfer::NativeMigrationHistoryRow,
    },
    ReadNativeTransfer {
        epoch: u32,
        side: TransferSide,
        choice: TransferChoice,
        allow_sql: bool,
    },
    ReviewNativeTransfer {
        epoch: u32,
        request: NativeTransferRequest,
    },
    RunNativeTransfer {
        epoch: u32,
        request: NativeTransferRequest,
    },
    CompareNativeSchema {
        epoch: u32,
        request: FileReadComparison,
    },
    PreviewNativeSync {
        epoch: u32,
        request: FileReadComparison,
    },
    ReviewNativeCsv {
        epoch: u32,
        choice: CsvImportChoice,
    },
    AppendNativeCsv {
        epoch: u32,
        review: CsvImportReview,
        write: Option<ImportWrite>,
    },
    RetireEditedConnection {
        id: String,
    },
    ProbeConnection {
        request_id: u64,
        config: datazen_driver_api::ConnectionConfig,
    },
    ProbeKv {
        epoch: u64,
        config: datazen_driver_api::ConnectionConfig,
    },
    ReadKv(Option<u32>, KvRead),
    NativeKvStringSearch {
        activation: u32,
        request: datazen_ui_api::NativeKvStringSearchRequest,
        work: native_kv_string_search::Work,
        reply: std::sync::mpsc::Sender<datazen_ui_api::NativeKvStringSearchDelivery>,
    },
    NativeKvAllSearch {
        activation: u32,
        request: datazen_ui_api::NativeKvAllSearchRequest,
        work: native_kv_string_search::Work,
        reply: std::sync::mpsc::Sender<datazen_ui_api::NativeKvAllSearchDelivery>,
    },
    CloseSql {
        request: datazen_ui_api::native_sql_close::Request,
        reply: std::sync::mpsc::Sender<datazen_ui_api::native_sql_close::Outcome>,
    },
    CloseKv {
        connection_id: String,
        session_generation: u32,
    },
    OpenConnection {
        generation: u32,
        id: String,
    },
    RefreshQueryCompletion {
        serial: u64,
        connection_id: String,
        session: QueuedSqlAdmission,
    },
    ValueSearch {
        generation: u32,
        session: QueuedSqlAdmission,
        value: String,
        mode: String,
    },
    RunWorkflow {
        generation: u32,
        target: WorkflowRunTarget,
        session: QueuedSqlAdmission,
        variables: std::collections::BTreeMap<String, serde_json::Value>,
    },
    ReadTable {
        generation: u32,
        table: String,
        session: QueuedSqlAdmission,
        page: u32,
        page_size: u32,
        default_order: NativeTableDefaultOrder,
        count_strategy: Option<datazen_driver_api::CountStrategy>,
        sort: Option<ColumnSort>,
        filter: Option<ColumnFilter>,
        structured: Vec<datazen_ui_api::FilterCondition>,
    },
    TableTransaction {
        generation: u32,
        table: String,
        session: QueuedSqlAdmission,
        operation: datazen_ui_api::native_table_transaction::Operation,
    },
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    ReadRetainedTableTimeDisplay(time_display_dto::Candidate),
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    AcceptRetainedTableTimeDisplay(time_display_dto::Ack),
    /// One table's structure, four reads in one job (E1): the schema
    /// (columns, indexes, foreign keys) and the DDL, over the live session
    /// the worker owns.
    ReadBoundTable {
        generation: u32,
        session: QueuedSqlAdmission,
        target: datazen_ui_api::NativeStructureTarget,
        page: u32,
        page_size: u32,
        sort: Option<ColumnSort>,
        filter: Option<ColumnFilter>,
        structured: Vec<datazen_ui_api::FilterCondition>,
        value_search: Option<datazen_ui_api::native_navigator_objects::ValuePredicate>,
    },
    ReadBoundStructure {
        generation: u32,
        session: QueuedSqlAdmission,
        target: datazen_ui_api::NativeStructureTarget,
    },
    ReadQueryCompletionColumns {
        serial: u64,
        session: QueuedSqlAdmission,
        target: datazen_ui_api::NativeStructureTarget,
    },
    ReadColumnStats {
        revision: u64,
        session: QueuedSqlAdmission,
        target: datazen_ui_api::NativeStructureTarget,
        column: String,
    },
    ReadErCatalog {
        request: datazen_ui_api::native_er_catalog::Request,
        reply: std::sync::mpsc::Sender<datazen_ui_api::native_er_catalog::Reply>,
        queued_at: std::time::Instant,
    },
    ReadStructure {
        generation: u32,
        session: QueuedSqlAdmission,
        table: String,
    },
    DescribeCreateTable {
        session: QueuedSqlAdmission,
        target: datazen_ui_api::NativeQueryToolTarget,
        reply: std::sync::mpsc::Sender<Result<datazen_ui_api::native_create_table::Setup, String>>,
    },
    SubmitCreateTable {
        session: QueuedSqlAdmission,
        request: datazen_ui_api::native_create_table::Request,
        reviewed: datazen_ui_api::native_create_table::Preview,
        revision: u64,
        reply: std::sync::mpsc::Sender<Result<(), String>>,
    },
    PreviewCreateTable {
        session: QueuedSqlAdmission,
        request: datazen_ui_api::native_create_table::Request,
        reply:
            std::sync::mpsc::Sender<Result<datazen_ui_api::native_create_table::Preview, String>>,
    },
    ChangeStructure {
        session: QueuedSqlAdmission,
        target: datazen_ui_api::NativeStructureTarget,
        revision: u64,
        change: column_change::Change,
        reply: std::sync::mpsc::Sender<Result<(), String>>,
    },
    #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
    RunNativeLegacyDashboardReport(legacy_dashboard_report::Job),
    #[cfg(all(
        target_os = "linux",
        feature = "native-legacy-dashboard-report",
        feature = "native-workflow-widget-run"
    ))]
    RunNativeIntegerTable(legacy_dashboard_report::stock::Packet),
    RefreshNativeDashboardQuery(datazen_ui_api::NativeDashboardQueryRefresh),
    RefreshNativeDashboardSql {
        generation: u32,
        id: u64,
    },
    /// One widget's chart bars (E2): the widget's query runs over the live
    /// session the worker owns.
    WidgetBars {
        generation: u32,
        session: QueuedSqlAdmission,
        id: u64,
    },
    /// One table's inbound references (E3): the catalog scan that lists the
    /// tables referencing it, over the live session the worker owns.
    InboundRefs {
        generation: u32,
        session: QueuedSqlAdmission,
        table: String,
    },
    CommitCells {
        generation: u32,
        session: QueuedSqlAdmission,
        batch: datazen_ui_api::CellEditBatch,
        review: Option<datazen_ui_api::CellEditReview>,
    },
    PreviewCells {
        nonce: u32,
        session: QueuedSqlAdmission,
        batch: datazen_ui_api::CellEditBatch,
    },
    DeleteHistoryRow {
        request: u64,
        id: String,
    },
    SaveHistorySql {
        export_id: u64,
        body: String,
        destination: std::path::PathBuf,
    },
    SaveWorkflowCsv {
        export_id: u64,
        table: datazen_ui_api::WorkflowCsvTable,
        destination: std::path::PathBuf,
    },
    CommitNativeQueryEdits(datazen_ui_api::NativeQueryEdits),
    ReleaseNativeQueryResult {
        execution_id: String,
    },
    #[cfg(unix)]
    ProbeNativeTunnel {
        epoch: u64,
        selection: crate::live_tunnels::probe::Selection,
        host: String,
        port: u16,
    },
    SaveNativeChart {
        owner: datazen_ui_api::NativeChartExportOwner,
        png: bool,
        svg: String,
        destination: PathBuf,
    },
    SavePublishedQueryArtifact {
        partial_confirmed: bool,
        result_id: u32,
        artifact_id: String,
        destination: PathBuf,
    },
    SaveNativeQueryExport {
        result_id: u32,
        request: datazen_ui_api::NativeQueryExportRequest,
        destination: PathBuf,
    },
    ReadQueryHistory {
        generation: u32,
        connection_id: String,
    },
    SearchToolbarQueryHistory {
        generation: u32,
        // Invalid input is dropped before crossing the worker queue.
        request: Option<datazen_ui_api::ToolbarQueryHistorySearchRequest>,
        owner: Option<QueuedSqlOwner>,
    },
    ReadToolbarFavorites {
        generation: u64,
        owner: Option<datazen_ui_api::ToolbarFavoritesOwner>,
        store: Arc<crate::favorites::FileFavorites>,
    },
    ToolbarHistoryClear {
        owner: datazen_ui_api::toolbar_query_history_clear::ToolbarHistoryClearOwner,
        action: toolbar_clear::Action,
    },
    ReadGlobalQueryHistory {
        epoch: datazen_ui_api::GlobalQueryHistoryEpoch,
        request: datazen_ui_api::GlobalQueryHistoryRequest,
    },
    EndEditorTransaction {
        tab: u32,
        confirmation: Option<editor_transactions::Confirmation>,
    },
    RollbackEditorTransaction {
        tab: u32,
        pin: editor_transactions::Pin,
        reply: std::sync::mpsc::Sender<bool>,
    },
    RunQuery {
        generation: u32,
        session: QueuedSqlAdmission,
        sql: String,
        history_sql: Option<String>,
        stop: Arc<std::sync::atomic::AtomicBool>,
        script: bool,
        scope: Option<ScopedQuery>,
        configured_limit: Option<u32>,
    },
    ExplainQuery {
        generation: u32,
        session: QueuedSqlAdmission,
        sql: String,
        stop: Arc<std::sync::atomic::AtomicBool>,
        target: Option<datazen_ui_api::NativeQueryDatabase>,
    },
}

/// Exact same-read optional extension carried only on the private channel.
type StructureFkSidecar = (
    datazen_ui_api::NativeForeignKeyActionsRequest,
    Vec<datazen_ui_api::NativeForeignKeyActions>,
);

use self::HostAnswer::Deliver;

/// A finished job on the answer channel.
enum HostAnswer {
    /// Ready for the UI. The remaining cases need host-side state or validation.
    Deliver(AdapterDelivery),
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    RetainedTableTimeDisplay {
        request: time_display_dto::Candidate,
        result: Result<retained_time_display::Offer, TimeDisplayReadRefusal>,
    },
    Structure {
        generation: u32,
        table: String,
        fk_actions: Option<StructureFkSidecar>,
        structure: Result<TableStructure, String>,
    },
    #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
    NativeLegacyDashboardReportRan(legacy_dashboard_report::Answer),
    #[cfg(all(
        target_os = "linux",
        feature = "native-legacy-dashboard-report",
        feature = "native-workflow-widget-run"
    ))]
    NativeIntegerTableRan(legacy_dashboard_report::stock::Answer),
    /// One widget's chart bars (or its failure sentence) (E2).
    WidgetBars {
        generation: u32,
        id: u64,
        bars: Result<Vec<(String, u32)>, String>,
        alert_fired: bool,
    },
    QueryPage {
        generation: u32,
        page: Result<NativeQueryPage, String>,
        execution_stats: Option<QueryExecutionStats>,
        artifact: Option<NativeQueryArtifact>,
        published: Option<datazen_ui_api::NativePublishedQueryResults>,
        native_block_reason: Option<datazen_ui_api::NativeQueryBlockReason>,
    },
    QueryScriptPages {
        generation: u32,
        pages: Result<Vec<NativeQueryScriptPage>, String>,
    },
    QueryExplained {
        generation: u32,
        result: Result<datazen_ui_api::ExplainResult, String>,
    },
}

/// The open live session, shared between the adapter and the worker. N4's
/// reads and N6's commits run over the same session.
#[derive(Default)]
struct LiveSession {
    _tunnel: Option<crate::live_tunnels::route::Lease>,
    kv_config: Option<[u8; 32]>,
    generation: u32,
    // A retained handle keeps its original epoch across foreground activations.
    kv_epoch: Option<u32>,
    kv_state: native_kv::KvSessionState,
    driver: Option<Arc<dyn DatabaseDriver>>,
    handle: Option<ConnectionHandle>,
    database: Option<String>,
    /// The configured database passed the live catalog check, or the catalog
    /// offered exactly one namespace; a multi-database fallback is not a choice.
    dashboard_save_database_verified: bool,
    workspace_sql_file_services: std::collections::HashMap<String, String>,
    dashboard_databases: Vec<String>,
    opened_file_identity: Option<String>,
    // Immutable provenance for this open. Never refresh from the current
    // profile on a report click, including after an object-filter save.
    #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
    opened_report_profile: Option<Arc<crate::store::saved_delete::SavedDeleteTicket>>,
    #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
    retained_report_source:
        Option<Arc<dyn datazen_driver_api::retained_report::RetainedReportSource>>,
    query_databases: Option<datazen_ui_api::QueryDatabaseContext>,
    table_targets: LiveTableTargets,
    /// Runtime session shared by the table transaction toolbar and its reads/writes.
    table_transaction_session: Option<live_table_transaction::ManualSession>,
    /// The connection id the session was opened for (N4's read context).
    connection: Option<String>,
    /// The connection's read-only flag, as opened (N6's commit facts).
    read_only: bool,
    object_filter: Option<datazen_ui_api::native_saved_object_filter::BoundedPrefs>,
}

fn csv_opened_identity(
    live: &Mutex<LiveSession>,
    choice: &CsvImportChoice,
) -> Result<Option<String>, String> {
    let Some(target) = &choice.bound_table else {
        return Ok(None);
    };
    let current = live.lock().map_err(|_| bound_structure::STALE)?;
    if current.read_only {
        return Err("The CSV import target is read-only.".into());
    }
    if target.connection != choice.connection_id
        || target.table != choice.table
        || target.database != local_db::CATALOG
        || target.schema != local_db::CATALOG
        || bound_structure::resolve(target, &current).is_none()
        || bound_structure::is_view(target, &current)
    {
        return Err(bound_structure::STALE.into());
    }
    current
        .opened_file_identity
        .clone()
        .map(Some)
        .ok_or_else(|| bound_structure::STALE.into())
}

fn dashboard_save_namespace_is_verified(
    configured: Option<&str>,
    active: Option<&str>,
    catalog: &[String],
) -> bool {
    let Some(active) = active.filter(|name| !name.trim().is_empty()) else {
        return false;
    };
    (configured == Some(active) && catalog.iter().any(|name| name == active))
        || matches!(catalog, [only] if only == active)
}

/// Snapshot the SQL session at host dispatch. Include the driver handle
/// identity as well as generation so a same-ID successor is not conflated
/// with the original pool.
#[derive(Debug, PartialEq, Eq)]
struct QueuedSqlOwner {
    connection: String,
    generation: u32,
    handle_id: String,
    pool_id: String,
}

struct BasicDashboardSqlPreflight {
    lease: datazen_ui_api::native_dashboard_widget_edit::LeaseId,
    board: crate::dashboards::stock_sql_add::BoardLease,
    session: QueuedSqlOwner,
    databases: datazen_ui_api::native_dashboard_sql_add::DatabaseOptions,
    profile_revision: u64,
}

fn same_basic_dashboard_sql_source(
    original: &QueuedSqlOwner,
    original_namespace: &str,
    original_revision: u64,
    current: Option<&QueuedSqlOwner>,
    namespace: Option<&str>,
    profile_revision: u64,
) -> bool {
    !original_namespace.trim().is_empty()
        && current == Some(original)
        && namespace == Some(original_namespace)
        && profile_revision == original_revision
}

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
struct NativeManualReportDraft {
    id: datazen_ui_api::native_dashboard_widget_edit::LeaseId,
    lease: crate::dashboards::native_widget_edit::ReportLease,
    owner: QueuedSqlOwner,
    main: String,
    profile: [u8; 32],
    revisions: std::collections::HashMap<String, [u8; 32]>,
}

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
struct NativeCapturedReportDraft {
    id: datazen_ui_api::native_dashboard_widget_edit::LeaseId,
    lease: crate::dashboards::native_widget_edit::ReportLease,
    owner: QueuedSqlOwner,
    main: String,
    profile: [u8; 32],
    sources: std::collections::HashMap<String, (crate::dashboards::CapturedAddSource, [u8; 32])>,
}

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
struct NativePendingQueryDraft {
    id: datazen_ui_api::native_dashboard_widget_edit::LeaseId,
    lease: crate::dashboards::pending_query_report::PendingLease,
    owner: QueuedSqlOwner,
    main: String,
    profile: [u8; 32],
}

enum QueuedSqlAdmission {
    Legacy,
    ExactSql(Option<QueuedSqlOwner>),
    ExactAsk {
        owner: QueuedSqlOwner,
        default_database: String,
    },
    Unavailable,
}

impl QueuedSqlAdmission {
    fn snapshot(session: &LiveSession) -> Option<QueuedSqlOwner> {
        if session.kv_epoch.is_some()
            || session.driver.as_ref()?.driver_category() != datazen_driver_api::DriverCategory::Sql
        {
            return None;
        }
        let handle = session.handle.as_ref()?;
        Some(QueuedSqlOwner {
            connection: session.connection.clone()?,
            generation: session.generation,
            handle_id: handle.id.clone(),
            pool_id: handle.pool_id.clone(),
        })
    }

    fn capture(live: &Mutex<LiveSession>) -> Self {
        match live.lock() {
            Ok(session) => Self::ExactSql(Self::snapshot(&session)),
            Err(_) => Self::Unavailable,
        }
    }

    fn attachment_digest(&self, domain: &[u8]) -> Option<String> {
        use sha2::{Digest, Sha256};

        let Self::ExactSql(Some(owner)) = self else {
            return None;
        };
        let mut digest = Sha256::new();
        digest.update(domain);
        digest.update(owner.generation.to_be_bytes());
        for field in [&owner.connection, &owner.handle_id, &owner.pool_id] {
            digest.update((field.len() as u64).to_be_bytes());
            digest.update(field.as_bytes());
        }
        Some(format!("{:x}", digest.finalize()))
    }

    fn edit_review_prefix(&self) -> Result<String, String> {
        // No profile, handle, or pool name leaves the worker. The existing
        // opaque fingerprint carries only its digest and the plan digest.
        self.attachment_digest(b"datazen-native-cell-edit-review-owner-v1")
            .map(|digest| format!("native-review-v1:{digest}:"))
            .ok_or_else(|| "Open the SQL connection and preview the changes again.".into())
    }

    fn allows(&self, live: &Mutex<LiveSession>) -> bool {
        match self {
            Self::Legacy => true,
            Self::Unavailable => false,
            _ => live
                .lock()
                .is_ok_and(|session| self.matches_session(&session)),
        }
    }

    /// Check the already locked session. Callers must not release the lock
    /// between this check and obtaining the driver handle for that session.
    fn matches_session(&self, session: &LiveSession) -> bool {
        match self {
            Self::Legacy => true,
            Self::Unavailable => false,
            Self::ExactSql(expected) => &Self::snapshot(session) == expected,
            Self::ExactAsk {
                owner,
                default_database,
            } => {
                Self::snapshot(session).as_ref() == Some(owner)
                    && session.database.as_ref() == Some(default_database)
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn toolbar_history_session_database(
    live: &Mutex<LiveSession>,
    requested_connection: &str,
    owner: Option<&QueuedSqlOwner>,
) -> Result<Option<String>, datazen_ui_api::ToolbarQueryHistorySearchError> {
    use datazen_ui_api::ToolbarQueryHistorySearchError::SessionChanged;
    let owner = owner
        .filter(|scope| scope.connection == requested_connection)
        .ok_or(SessionChanged)?;
    let session = live.lock().map_err(|_| SessionChanged)?;
    if QueuedSqlAdmission::snapshot(&session).as_ref() != Some(owner) {
        return Err(SessionChanged);
    }
    Ok(session.database.clone())
}

#[cfg(target_os = "linux")]
fn toolbar_favorites_owner(
    live: &Mutex<LiveSession>,
) -> Option<datazen_ui_api::ToolbarFavoritesOwner> {
    let admission = QueuedSqlAdmission::capture(live);
    let token = admission.attachment_digest(b"datazen-native-toolbar-favorites-owner-v1")?;
    let QueuedSqlAdmission::ExactSql(Some(owner)) = admission else {
        return None;
    };
    Some(datazen_ui_api::ToolbarFavoritesOwner {
        connection_id: owner.connection,
        session_generation: owner.generation,
        attachment_token: token,
    })
}

/// An ordinary query explicitly targeted by the live editor. Carry the
/// session generation through the worker queue, even when names repeat.
struct ScopedQuery {
    target: datazen_ui_api::NativeQueryDatabase,
    session_generation: u32,
    editor_tab: Option<u32>,
    attachment: Option<datazen_ui_api::native_navigator_objects::Attachment>,
}

impl ScopedQuery {
    fn allows(&self, session: &LiveSession) -> bool {
        self.session_generation == session.generation
            && session.allows_editor_query_database(&self.target)
    }

    fn block_reason(&self) -> Option<datazen_ui_api::NativeQueryBlockReason> {
        Some(datazen_ui_api::NativeQueryBlockReason::ReadOnly {
            editor_tab: self.editor_tab?,
            target: self.target.clone(),
            attachment: self.attachment.clone()?,
        })
    }
}

// Observation only: do not change the historical default-database route
// or infer an editor owner from a later live session.
fn query_block_owner_matches(
    live: &LiveSession,
    reason: &datazen_ui_api::NativeQueryBlockReason,
) -> bool {
    let datazen_ui_api::NativeQueryBlockReason::ReadOnly {
        target, attachment, ..
    } = reason;
    navigator_objects::attachment(live).as_ref() == Some(attachment)
        && (live.allows_editor_query_database(target)
            || (live.query_databases.is_none()
                && live.connection.as_deref() == Some(target.connection_id.as_str())
                && live.database.as_deref() == Some(target.database.as_str())))
}

impl LiveSession {
    fn allows_query_database(&self, target: &datazen_ui_api::NativeQueryDatabase) -> bool {
        self.is_open()
            && self.query_databases.as_ref().is_some_and(|context| {
                self.connection.as_deref() == Some(target.connection_id.as_str())
                    && target.connection_id == context.current.connection_id
                    && context.choices.contains(&target.database)
            })
    }

    fn allows_editor_query_database(&self, target: &datazen_ui_api::NativeQueryDatabase) -> bool {
        self.allows_query_database(target)
            || (self.is_open()
                && self.query_databases.is_none()
                && self.connection.as_deref() == Some(target.connection_id.as_str())
                && (self.database.as_deref() == Some(target.database.as_str())
                    || (self.database.is_none()
                        && self.query_editor().and_then(|e| e.implicit_database)
                            == Some(target.database.as_str()))))
    }

    fn supports_query_explain(&self) -> bool {
        self.is_open()
            && self.driver.as_ref().is_some_and(|driver| {
                driver.supports_explain()
                    && driver
                        .command_definitions()
                        .iter()
                        .any(|command| command.id == "explain")
            })
    }

    fn backup_source(&self) -> Option<datazen_ui_api::NativeBackupSource> {
        if !self.is_open()
            || self.opened_file_identity.is_none()
            || !local_db::supports(&self.driver.as_ref()?.driver_type())
        {
            return None;
        }
        Some(datazen_ui_api::NativeBackupSource {
            connection_id: self.connection.clone()?,
            database: self.database.clone()?,
            session_generation: self.generation,
        })
    }

    fn is_open(&self) -> bool {
        self.driver.is_some() && self.handle.is_some()
    }
}

mod connection_draft;
use connection_draft::{
    connection_draft_record, probe_connection, probe_draft, saved_connection_draft_record,
    ProbeRoute,
};
mod inline_tunnel;
mod kv_recent;
mod native_driver_settings;
mod retained_kv;
mod saved_delete;
#[cfg(unix)]
use saved_delete::close_saved_delete_owner;
use saved_delete::saved_delete_owner;
mod connection_share_export;
mod connection_share_import;
mod dashboard_sql_add;
mod er_catalog;
mod folder_port;

#[cfg(target_os = "linux")]
struct StartupDiagnosticsPort {
    // Hold the launch-approved root, never a user-supplied path or env value.
    profile: crate::startup_diagnostics_consent::ProfileAnchor,
    review: Mutex<Option<StartupDiagnosticsReview>>,
    #[cfg(feature = "native-ai-context-portal")]
    context_open: crate::native_ai_context_open::ContextOpen,
}

#[cfg(target_os = "linux")]
struct StartupDiagnosticsReview {
    token: String,
    revision: crate::startup_diagnostics_consent::ConsentRevision,
    enable: bool,
}

#[cfg(target_os = "linux")]
impl StartupDiagnosticsPort {
    fn new(profile: crate::startup_diagnostics_consent::ProfileAnchor) -> Self {
        Self {
            profile,
            review: Mutex::new(None),
            #[cfg(feature = "native-ai-context-portal")]
            context_open: Default::default(),
        }
    }

    fn read(&self) -> datazen_ui_api::NativeStartupDiagnosticsStatus {
        use crate::startup_diagnostics_consent::ConsentState as State;
        use datazen_ui_api::NativeStartupDiagnosticsStatus as Status;
        use std::sync::TryLockError;

        let mut slot = match self.review.try_lock() {
            Ok(slot) => slot,
            Err(TryLockError::WouldBlock) => return Status::Busy,
            Err(TryLockError::Poisoned(_)) => return Status::Unavailable,
        };
        // A new read replaces this adapter's only review. Even a failed or
        // passive reread revokes the previously displayed action.
        *slot = None;
        let Some(profile) = self.profile.renew_existing() else {
            return Status::Unavailable;
        };
        let mut issue_token = |revision, enable| {
            use rand::{rngs::OsRng, RngCore};
            let mut bytes = [0; 16];
            OsRng.try_fill_bytes(&mut bytes).ok()?;
            let token = uuid::Uuid::from_bytes(bytes).to_string();
            *slot = Some(StartupDiagnosticsReview {
                token: token.clone(),
                revision,
                enable,
            });
            Some(token)
        };
        match profile.read_consent() {
            State::NotConfigured(revision) => Status::NotConfigured {
                enable_token: issue_token(revision, true),
            },
            State::Disabled(revision) => Status::Disabled {
                enable_token: issue_token(revision, true),
            },
            State::Enabled(revision) => Status::Enabled {
                disable_token: issue_token(revision, false),
            },
            State::Busy => Status::Busy,
            State::Unavailable => Status::Unavailable,
        }
    }

    fn save(&mut self, token: &str, enable: bool) -> datazen_ui_api::NativeStartupDiagnosticsWrite {
        use crate::startup_diagnostics_consent::ConsentPersistence as Persistence;
        use datazen_ui_api::NativeStartupDiagnosticsWrite as Outcome;

        let Ok(slot) = self.review.get_mut() else {
            return Outcome::Unavailable;
        };
        // Consume once, before any disk operation. A route dismissal, cross-
        // adapter token, stale review, or opposite action has no authority.
        let Some(review) = slot
            .take()
            .filter(|review| review.token == token && review.enable == enable)
        else {
            return Outcome::Stale;
        };
        let Some(profile) = self.profile.renew_existing() else {
            return Outcome::Unavailable;
        };
        match profile.persist_consent(&review.revision, enable) {
            Persistence::Saved => Outcome::Saved,
            Persistence::SavedDurabilityUnknown => Outcome::SavedDurabilityUnknown,
            Persistence::Unchanged => Outcome::Unchanged,
            Persistence::Stale => Outcome::Stale,
            Persistence::Busy => Outcome::Busy,
            Persistence::Unavailable => Outcome::Unavailable,
        }
    }

    fn invalidate(&mut self) {
        if let Ok(slot) = self.review.get_mut() {
            *slot = None;
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
#[path = "live/startup_diagnostics_port_tests.rs"]
mod startup_diagnostics_port_tests;

// Private read-only slice, not connected to stock startup or rendering.
#[cfg(target_os = "linux")]
#[allow(dead_code)]
mod native_locale_refresh;

pub struct LiveAdapter {
    editor_transactions: Arc<editor_transactions::Transactions>,
    #[cfg(target_os = "linux")]
    startup_diagnostics: Option<StartupDiagnosticsPort>,
    #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
    general_locale_worker: Option<native_locale_refresh::worker::GeneralLocaleWorker>,
    #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
    general_locale_request: Option<(
        u64,
        native_locale_refresh::worker::GeneralOwner,
        native_locale_refresh::worker::GeneralRequest,
    )>,
    mcp_listener: Option<crate::native_mcp::Listener>,
    pub(crate) approvals: crate::native_approval_bridge::ApprovalBridge,
    #[cfg(unix)]
    query_retention_reply: Option<(
        datazen_ui_api::native_query_retention::Owner,
        bool,
        std::sync::mpsc::Receiver<crate::history::query_retention_worker::Result>,
    )>,
    #[cfg(target_os = "linux")]
    combined_retention_reply: Option<(
        datazen_ui_api::native_combined_retention::Owner,
        bool,
        std::sync::mpsc::Receiver<crate::history::combined_retention_worker::Result>,
    )>,
    folders: Option<folder_port::FileFolderPort>,
    connection_share_export: connection_share_export::Worker,
    connection_share_import: connection_share_import::Worker,
    profile_archive: crate::profile_archive::Port,
    rename_repository: Option<Arc<crate::FileConnectionRepository>>,
    dashboard_sql_add_draft: Option<dashboard_sql_add::Draft>,
    basic_dashboard_sql_preflight: Option<BasicDashboardSqlPreflight>,
    edit_review: Option<(String, String, crate::store::connection_rename::Stamp)>,
    rename_review: Option<(String, String, crate::store::connection_rename::Stamp)>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    language_pack_install: crate::installed_language_packs::InstallReviewSlot,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    active_custom_language: Option<Arc<datazen_ui_api::LanguagePackMessages>>,
    drivers: Arc<driver_catalog::DriverCatalog>,
    query_stops: std::collections::HashMap<u32, Arc<std::sync::atomic::AtomicBool>>,
    /// Jobs to the worker.
    jobs: Mutex<tokio::sync::mpsc::UnboundedSender<HostJob>>,
    saved_delete_supported: bool,
    connected_delete_closing: bool,
    connected_delete_owner: Arc<Mutex<Option<datazen_ui_api::native_sql_close::Owner>>>,
    saved_delete_reply: Option<(
        datazen_ui_api::native_saved_delete::Owner,
        std::sync::mpsc::Receiver<datazen_ui_api::native_saved_delete::Outcome>,
    )>,
    #[cfg(unix)]
    saved_object_filter_reply: Option<(
        datazen_ui_api::native_saved_object_filter::Owner,
        datazen_ui_api::native_saved_object_filter::Target,
        bool,
        std::sync::mpsc::Receiver<datazen_ui_api::native_saved_object_filter::Outcome>,
    )>,
    #[cfg(unix)]
    legacy_snippet_reply: Option<(
        datazen_ui_api::native_legacy_snippets::Owner,
        std::sync::mpsc::Receiver<
            Result<
                datazen_ui_api::native_legacy_snippets::Outcome,
                datazen_ui_api::native_legacy_snippets::Error,
            >,
        >,
    )>,
    sql_close: Option<(
        datazen_ui_api::native_sql_close::Request,
        std::sync::mpsc::Receiver<datazen_ui_api::native_sql_close::Outcome>,
    )>,
    /// Answers from the worker, drained on the poll path.
    answers: Mutex<std::sync::mpsc::Receiver<HostAnswer>>,
    #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
    legacy_report_generation: u64,
    #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
    legacy_report_pending: bool,
    #[cfg(all(
        target_os = "linux",
        feature = "native-legacy-dashboard-report",
        feature = "native-workflow-widget-run"
    ))]
    integer_table_reply: (
        bool,
        Option<legacy_dashboard_report::stock::Answer>,
        Option<legacy_dashboard_report::stock::DisplayGuard>,
    ),
    structure_fk_sidecars: std::collections::HashMap<(u32, String), Option<StructureFkSidecar>>,
    /// Lists redacted profiles and resolves credentials for the connection worker.
    service: Arc<ConnectionService>,
    /// The shared live session.
    session: Arc<Mutex<LiveSession>>,
    /// The host's execution runtime (N5): the use cases the commit, query
    /// and sync paths run through. Exposed for the job flows that follow.
    runtime: Arc<RuntimeConnectionUseCases>,
    backend: Arc<crate::backend::HostSessionBackend>,
    /// The settings use case over the settings file (N8), with the document
    /// cached in memory — reads are memory-speed, writes go through.
    fk_prediction: Mutex<Option<datazen_ui_api::NativeFkPrediction>>,
    settings_document: Arc<Mutex<serde_json::Value>>,
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    time_display: Arc<retained_time_display::Port>,
    #[cfg(all(
        feature = "native-query-regex",
        target_os = "linux",
        target_arch = "x86_64",
        target_pointer_width = "64"
    ))]
    native_regex: Option<live_regex::Supervisor>,
    #[cfg(all(
        feature = "native-query-regex",
        target_os = "linux",
        target_arch = "x86_64",
        target_pointer_width = "64"
    ))]
    regex_marks: Option<live_regex::Supervisor<datazen_ui_api::native_query_regex::MarkRequest>>,
    #[cfg(feature = "native-sql-formatter")]
    native_sql_formatter: Option<live_sql_format::LiveSqlFormatter>,
    #[cfg(feature = "native-sql-formatter")]
    workflow_format: Option<crate::native_sql_format::workflow_port::WorkflowFormatPort>,
    /// The query history use case over the history files (N9): every executed
    /// statement lands in it, success or failure.
    history: datazen::history::HistoryService,
    /// The live session's table schemas, keyed by table (N10): the jobs
    /// own the reads (E1's structure jobs, every page read) and warm this
    /// cache; the adapter answers from it and a miss is an honest sentence
    /// (E3 — the synchronous fetch went away with the sync session).
    schemas: Arc<Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>>,
    /// E3: the one runtime the adapter's remaining synchronous block-on
    /// needs — the workflow fallback's `run_query`. The UI's workflow run
    /// goes through the job channel, so this path is unreachable from the
    /// UI; every driver read the adapter used to make synchronously now
    /// runs on the worker's runtime as a job.
    sync_runtime: tokio::runtime::Runtime,
    /// The static driver registry, for the job flows' driver resolution.
    registry: Arc<DriverRegistry>,
    /// The export/backup jobs (N11), behind the UI's job vocabulary.
    host_jobs: Arc<crate::jobs::HostJobs>,
    /// The data directory exports and backups land under (N11).
    data_dir: PathBuf,
    wapp_review: Mutex<crate::wapp_review::ReviewWorker>,
    wapp_listing: Mutex<crate::wapp_listing::WappListing>,
    wapp_action: Mutex<crate::wapp_action::WappActionWorker>,
    tunnels: crate::live_tunnels::NativeTunnelFile,
    /// The workflow registry use case over the workflow file (N13).
    workflows: Arc<WorkflowRegistry>,
    workflow_edit_store: Arc<crate::dashboards::FileWorkflowStore>,
    ai_profiles: crate::ai_profiles::NativeAiProfileStore,
    ai_memories: crate::ai_memory::NativeAiMemoryStore,
    native_mcp_clients: Arc<crate::native_mcp_client::NativeMcpClientManager>,
    native_ai_chat: Option<native_ai_chat::NativeAiChat>,
    workflow_history: Arc<crate::workflow_run_history::FileWorkflowRunHistory>,
    /// The snippets' file store (T3): reads answer from the loaded file,
    /// writes persist atomically.
    snippets: Arc<crate::snippets::FileSnippets>,
    /// The favorites' file store (T6): the favorites root under the data
    /// directory, the desktop's `.sql` file format.
    favorites: Arc<crate::favorites::FileFavorites>,
    /// Parsed connection imports waiting on their confirm (T7): the handle
    /// in the preview names the entry here.
    import_stash: Mutex<std::collections::HashMap<u64, Vec<datazen_driver_api::ConnectionConfig>>>,
    import_next_handle: std::sync::atomic::AtomicU64,
    /// The dashboard rows' file store (N13); the widget use case runs over
    /// it and the registry.
    report_monitor: Option<Arc<report_monitor::Authority>>,
    dashboard_store: Arc<crate::dashboards::FileDashboardStore>,
    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    dashboard_manual_report: Option<NativeManualReportDraft>,
    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    dashboard_captured_report: Option<NativeCapturedReportDraft>,
    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    dashboard_pending_query: Option<NativePendingQueryDraft>,
    #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
    legacy_title_generation: u64,
    dashboard_widget_title: Option<(
        datazen_ui_api::native_dashboard_widget_edit::LeaseId,
        DashboardTitleLease,
    )>,
    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    workflow_widget_ui_pending: Option<(
        workflow_widget_ui::Target,
        workflow_widget_ui::Operation,
        workflow_widget_ui::Ticket,
        tokio::sync::oneshot::Receiver<workflow_widget_ui::Outcome>,
    )>,
    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    workflow_widget_ui_qualified: Option<workflow_widget_ui::Ticket>,
    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    workflow_widget_physical: Arc<
        Mutex<
            Option<(
                workflow_widget_ui::Ticket,
                Arc<datazen_driver_bundle::file::ProjectionMainProof>,
            )>,
        >,
    >,
    query_dashboard: Arc<query_dashboard::QueryDashboard>,
    /// The profiles handle the runtime was assembled with (N13): the
    /// workflow and widget query paths carry the same config revision the
    /// runtime's sessions were opened with.
    profiles: Arc<crate::backend::HostProfiles>,
    // Last so the adapter's own job senders have already been dropped.
    #[cfg(test)]
    _fixture_worker: fixture_worker::Guard,
}

#[cfg(test)]
#[path = "live/fixture_worker.rs"]
mod fixture_worker;

// The sync reads' own session over the live connection — deleted with the
// sync session itself (E3): the reads it served now run on the worker's
// runtime as jobs (structure, DDL, inbound refs, widget bars), and the
// adapter answers from the caches those jobs fill.

#[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
mod legacy_dashboard_report;

impl LiveAdapter {
    #[cfg(target_os = "macos")]
    pub fn wapp_bridge_dependencies(
        &self,
    ) -> crate::wapp_bridge_runtime::NativeWappBridgeDependencies {
        crate::wapp_bridge_runtime::NativeWappBridgeDependencies {
            runtime: Arc::clone(&self.runtime),
            profiles: Arc::clone(&self.profiles),
            backend: Arc::clone(&self.backend),
            registry: Arc::clone(&self.registry),
            settings_document: Arc::clone(&self.settings_document),
        }
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn request_native_workflow_widget_run(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
    ) -> Option<tokio::sync::oneshot::Receiver<Option<uuid::Uuid>>> {
        let (reply, subscription) = tokio::sync::oneshot::channel();
        self.queue_native_workflow_widget(
            board,
            widget,
            workflow,
            NativeWorkflowWidgetJob::Run(reply),
        )?;
        Some(subscription)
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn request_native_workflow_widget_capability(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
    ) -> Option<tokio::sync::oneshot::Receiver<bool>> {
        let (reply, subscription) = tokio::sync::oneshot::channel();
        self.queue_native_workflow_widget(
            board,
            widget,
            workflow,
            NativeWorkflowWidgetJob::Check(reply),
        )?;
        Some(subscription)
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn queue_native_workflow_widget(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
        operation: NativeWorkflowWidgetJob,
    ) -> Option<()> {
        let anchor = self
            .startup_diagnostics
            .as_ref()?
            .profile
            .try_clone_current()?;
        let (owner, main_id) = self.native_workflow_widget_owner()?;
        let intent = crate::dashboards::workflow_widget_history::RunIntent::prepare(
            anchor,
            &self.data_dir,
            &self.dashboard_store,
            &self.workflow_edit_store,
            board,
            widget,
            workflow,
            &main_id,
        )?;
        intent.admits_recipe(
            &self.data_dir,
            &self.dashboard_store,
            &self.workflow_edit_store,
            &owner.connection,
        )?;
        self.jobs
            .lock()
            .ok()?
            .send(HostJob::RunNativeWorkflowWidget {
                intent,
                owner,
                main_id,
                operation,
            })
            .ok()?;
        Some(())
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn native_workflow_widget_owner(&self) -> Option<(QueuedSqlOwner, String)> {
        let live = self.session.lock().ok()?;
        let provider = local_db::driver();
        if !live.read_only
            || live.database.as_deref() != Some(local_db::CATALOG)
            || !Arc::ptr_eq(live.driver.as_ref()?, &provider)
        {
            return None;
        }
        Some((
            QueuedSqlAdmission::snapshot(&live)?,
            live.opened_file_identity.clone()?,
        ))
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn read_native_workflow_widget_terminal(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
        execution: uuid::Uuid,
    ) -> Option<Vec<i64>> {
        let (owner, main_id) = self.native_workflow_widget_owner()?;
        let anchor = self
            .startup_diagnostics
            .as_ref()?
            .profile
            .try_clone_current()?;
        let intent = crate::dashboards::workflow_widget_history::RunIntent::prepare(
            anchor,
            &self.data_dir,
            &self.dashboard_store,
            &self.workflow_edit_store,
            board,
            widget,
            workflow,
            &main_id,
        )?;
        intent
            .read(
                &self.data_dir,
                &self.dashboard_store,
                &self.workflow_edit_store,
                &owner.connection,
                execution,
                || {
                    self.native_workflow_widget_owner()
                        .is_some_and(|(live, id)| live == owner && id == main_id)
                },
            )
            .map(|table| table.rows)
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn list_native_workflow_widget_terminals(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
    ) -> Option<Vec<crate::dashboards::workflow_widget_history::RunSummary>> {
        let (owner, main_id) = self.native_workflow_widget_owner()?;
        let anchor = self
            .startup_diagnostics
            .as_ref()?
            .profile
            .try_clone_current()?;
        let intent = crate::dashboards::workflow_widget_history::RunIntent::prepare(
            anchor,
            &self.data_dir,
            &self.dashboard_store,
            &self.workflow_edit_store,
            board,
            widget,
            workflow,
            &main_id,
        )?;
        intent.list(
            &self.data_dir,
            &self.dashboard_store,
            &self.workflow_edit_store,
            &owner.connection,
            || {
                self.native_workflow_widget_owner()
                    .is_some_and(|(live, id)| live == owner && id == main_id)
            },
        )
    }

    /// Start the optional loopback listener against this window's approval port.
    pub fn with_native_mcp_listener(mut self) -> Self {
        match crate::native_mcp::start(
            self.data_dir.clone(),
            self.service.clone(),
            self.registry.clone(),
            self.approvals.clone(),
        ) {
            Ok(listener) => self.mcp_listener = listener,
            Err(message) => {
                tracing::warn!(target: "datazen_native_host", message, "Native MCP HTTP listener could not start")
            }
        }
        self
    }

    /// The host's execution runtime (N5): open sessions, execute, read
    /// results back through the use cases over the three host parts.
    pub fn runtime(&self) -> &Arc<RuntimeConnectionUseCases> {
        &self.runtime
    }

    /// The live host's adapter: connections from the file store, sessions
    /// through the drivers the host's registry assembles — the sqlite
    /// factory, linked in by this crate, admitted at construction.
    pub fn new(repository: Arc<dyn ConnectionRepository>) -> Self {
        let data_dir = crate::default_connections_path()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| Path::new(".").to_path_buf());
        Self::with_data_dir(repository, &data_dir)
    }

    /// The same adapter with an explicit data directory: the runtime's
    /// result artifacts land under `data_dir/result-artifacts`.
    pub fn with_file_repository(
        repository: Arc<crate::FileConnectionRepository>,
        data_dir: &Path,
    ) -> Self {
        let mut adapter =
            Self::with_repository_parts(repository.clone(), data_dir, Some(repository.clone()));
        adapter.folders = Some(folder_port::FileFolderPort::new(repository));
        adapter
    }

    /// Attach only to the already-open native file adapter after GUI startup
    /// has qualified the exact existing default profile. Recheck the original
    /// connections snapshot after the separate path-based repository open;
    /// this does not pin arbitrary repository reads or promise protection
    /// against a same-UID transient ABA swap between those checks.
    #[cfg(target_os = "linux")]
    pub fn with_startup_diagnostics(
        mut self,
        anchor: crate::startup_diagnostics_consent::ProfileAnchor,
    ) -> Self {
        #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
        {
            // A consuming reattachment is a new explicit authority decision.
            // Retire the old mailbox and ticket even if the supplied anchor
            // below is rejected. Dropping the worker bars late delivery.
            let request = self.general_locale_request.take();
            if let Some(worker) = self.general_locale_worker.take() {
                if let Some((_, owner, _)) = request {
                    worker.leave(&owner);
                }
            }
        }
        self.startup_diagnostics = if anchor.app_root_matches(&self.data_dir)
            && self.rename_repository.as_ref().is_some_and(|repo| {
                repo.uses_connection_store(&self.data_dir.join("connections.json"))
            })
            && anchor.is_current()
        {
            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
            if let Some(authority) = crate::settings::time_display::authority::TimeDisplayAuthority::from_approved_profile(
                &anchor, &self.data_dir,
            ) {
                if self.time_display.attach(authority) {
                    self.time_display.observe();
                }
            }
            #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
            {
                // Use only the already accepted original launch anchor. A
                // failure never opens a different path or renews authority.
                self.general_locale_worker =
                    native_locale_refresh::worker::GeneralLocaleWorker::launch(&self, &anchor);
            }
            Some(StartupDiagnosticsPort::new(anchor))
        } else {
            None
        };
        self
    }

    pub fn with_profile_archive(
        mut self,
        archive: Option<crate::profile_archive::ProfileArchive>,
    ) -> Self {
        self.profile_archive.attach(archive);
        self
    }

    pub fn with_data_dir(repository: Arc<dyn ConnectionRepository>, data_dir: &Path) -> Self {
        Self::with_repository_parts(repository, data_dir, None)
    }

    fn with_repository_parts(
        repository: Arc<dyn ConnectionRepository>,
        data_dir: &Path,
        file_repository: Option<Arc<crate::FileConnectionRepository>>,
    ) -> Self {
        let (job_tx, mut job_rx) = tokio::sync::mpsc::unbounded_channel::<HostJob>();
        let (answer_tx, answer_rx) = std::sync::mpsc::channel::<HostAnswer>();
        let registry = Arc::new(host_registry());
        // Resolve the admitted driver metadata at startup, not on a form press.
        let drivers = Arc::new(futures_executor::block_on(
            driver_catalog::DriverCatalog::load(&registry),
        ));
        let worker_drivers = Arc::clone(&drivers);
        // N5: the execution runtime over the three host parts, sharing the
        // one repository with the adapter's connection use case.
        let monitor_policy = Arc::new(std::sync::OnceLock::new());
        let (runtime, backend, profiles) = crate::backend::assemble_runtime_with_monitor(
            Arc::clone(&registry),
            Arc::clone(&repository),
            data_dir,
            monitor_policy.clone(),
        );
        let adapter_registry = Arc::clone(&registry);
        let jobs = Arc::new(crate::jobs::HostJobs::new());
        let adapter_data_dir = data_dir.to_path_buf();
        let worker_native_mcp_clients =
            Arc::new(crate::native_mcp_client::NativeMcpClientManager::new());
        let native_mcp_clients = Arc::clone(&worker_native_mcp_clients);
        // The use case is stateless over the repository: the adapter and the
        // worker each hold their own service over the one store.
        let service = Arc::new(ConnectionService::new(repository.clone()));
        // N8: the settings use case over the settings file, with the
        // document cached for memory-speed reads.
        let settings_repository = Arc::new(crate::settings::FileSettingsRepository::open(
            &crate::settings::settings_path(data_dir),
        ));
        let fk_prediction = settings_repository
            .strict_document()
            .ok()
            .and_then(|doc| fk_prediction::snapshot(&doc));
        let settings = datazen::settings::application::SettingsService::new(settings_repository);
        let loaded_settings = futures_executor::block_on(settings.read_app_settings());
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let active_custom_language = loaded_settings
            .as_ref()
            .ok()
            .and_then(|settings| settings.get("ui")?.get("nativeCustomLanguage")?.as_str())
            .and_then(|code| crate::installed_language_packs::read_messages(data_dir, code).ok())
            .map(Arc::new);
        #[cfg(feature = "native-sql-formatter")]
        let native_sql_formatter = if loaded_settings
            .as_ref()
            .is_ok_and(serde_json::Value::is_object)
        {
            live_sql_format::LiveSqlFormatter::launch()
        } else {
            // Don't expose a formatter built on synthetic defaults after a
            // failed authoritative settings read. Normal host UI can still load.
            None
        };
        #[cfg(feature = "native-sql-formatter")]
        let workflow_format_settings_valid = loaded_settings
            .as_ref()
            .is_ok_and(serde_json::Value::is_object);
        let settings_document = Arc::new(Mutex::new(
            loaded_settings.unwrap_or_else(|_| serde_json::json!({})),
        ));
        native_driver_settings::initialize(&settings_document);
        #[cfg(feature = "native-sql-formatter")]
        let workflow_format = file_repository
            .clone()
            .filter(|_| workflow_format_settings_valid)
            .and_then(|repository| {
                crate::native_sql_format::workflow_port::WorkflowFormatPort::launch(
                    repository,
                    Arc::clone(&registry),
                    Arc::clone(&settings_document),
                )
            });
        // N9: the history use case over the two history files.
        let query_history = Arc::new(crate::history::FileQueryHistory::open_for_native_startup(
            &data_dir.join("query-history.json"),
        ));
        #[cfg(unix)]
        let worker_query_history = Arc::clone(&query_history);
        let history = datazen::history::HistoryService::new(
            query_history,
            Arc::new(crate::history::FileMigrationRuns::new(
                &data_dir.join("migration-runs.json"),
            )),
        );
        let worker_history = history.clone();
        // N13: the workflow registry over the workflow file, and the
        // dashboard rows' file store — no builtin workflows ship with the
        // native host; an empty registry is the honest start.
        let workflow_store = Arc::new(
            crate::dashboards::FileWorkflowStore::open(&data_dir.join("workflows.json"))
                .expect("the workflow store opens"),
        );
        let workflows = Arc::new(WorkflowRegistry::new(workflow_store.clone(), Vec::new()));
        let workflow_history = Arc::new(crate::workflow_run_history::FileWorkflowRunHistory::open(
            &data_dir.join("workflow-run-history.json"),
        ));
        let worker_workflow_history = Arc::clone(&workflow_history);
        let dashboard_store = Arc::new(
            crate::dashboards::FileDashboardStore::open(&data_dir.join("dashboards.json"))
                .expect("the dashboard store opens"),
        );
        let report_monitor = report_monitor::Authority::open(
            &data_dir.join("dashboard-monitor.sqlite3"),
            dashboard_store.clone(),
            workflow_store.clone(),
            service.clone(),
            profiles.clone(),
        );
        if let Some(authority) = report_monitor.as_ref() {
            let _ = monitor_policy.set(authority.clone());
        }
        let monitor_host = report_monitor.as_ref().map(|authority| {
            report_monitor::execution::Host::new(
                authority.clone(),
                runtime.clone(),
                settings_document.clone(),
                answer_tx.clone(),
            )
        });
        // T3: the snippets' file store.
        let snippets = Arc::new(
            crate::snippets::FileSnippets::open(&data_dir.join("snippets.json"))
                .expect("the snippets store opens"),
        );
        #[cfg(unix)]
        let worker_snippets = Arc::clone(&snippets);
        // T6: the favorites' file store — a favorites root directory of
        // self-describing .sql files.
        let favorites = Arc::new(
            crate::favorites::FileFavorites::open(&data_dir.join("favorites"))
                .expect("the favorites store opens"),
        );
        #[cfg(target_os = "linux")]
        let worker_favorites = Arc::clone(&favorites);
        // T7: parsed imports waiting on their confirm.
        let import_stash = Mutex::new(std::collections::HashMap::new());
        let sync_runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("the adapter's sync runtime starts");
        let schemas = Arc::new(Mutex::new(std::collections::HashMap::new()));
        let worker_schemas = Arc::clone(&schemas);
        let worker_repository = Arc::clone(&repository);
        let worker_service = Arc::new(ConnectionService::new(repository));
        let session = Arc::new(Mutex::new(LiveSession::default()));
        let worker_session = Arc::clone(&session);
        let editor_transactions = Arc::new(editor_transactions::Transactions::default());
        let worker_transactions = Arc::clone(&editor_transactions);
        let worker_runtime = Arc::clone(&runtime);
        let worker_backend = Arc::clone(&backend);
        let worker_profiles = Arc::clone(&profiles);
        let worker_settings = Arc::clone(&settings_document);
        let worker_registry = Arc::clone(&registry);
        let worker_workflows = Arc::clone(&workflows);
        #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
        let worker_workflow_store = Arc::clone(&workflow_store);
        #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
        let workflow_widget_physical = Arc::new(Mutex::new(None));
        #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
        let worker_workflow_widget_physical = Arc::clone(&workflow_widget_physical);
        let worker_dashboard_store = Arc::clone(&dashboard_store);
        let query_dashboard = Arc::new(query_dashboard::QueryDashboard::default());
        let worker_query_dashboard = Arc::clone(&query_dashboard);
        let worker_data_dir = data_dir.to_path_buf();
        let saved_delete_supported = cfg!(unix) && file_repository.is_some();
        let connected_delete_owner = Arc::new(Mutex::new(None));
        #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
        let time_display = Arc::new(retained_time_display::Port::new(Arc::clone(
            &connected_delete_owner,
        )));
        #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
        let worker_time_display = Arc::clone(&time_display);
        #[cfg(unix)]
        let worker_delete_owner = Arc::clone(&connected_delete_owner);
        #[cfg(unix)]
        let worker_delete_repository = file_repository.clone();
        #[cfg(unix)]
        let mut saved_delete = file_repository
            .clone()
            .map(crate::saved_delete_controller::SavedDeleteController::new);
        let _worker = thread::Builder::new()
            .name("datazen-live-jobs".into())
            .spawn(move || {
                // One runtime for the worker's whole life; every job's async
                // use case runs inside it. Nothing here touches the UI
                // thread.
                let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build()
                {
                    Ok(runtime) => runtime,
                    Err(error) => {
                        // Without a runtime no job can run; say so per job
                        // instead of dying silently.
                        while let Some(job) = job_rx.blocking_recv() {
                            let answer = match job {
                                #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
                                HostJob::RunNativeWorkflowWidget { operation, .. } => {
                                    match operation {
                                        NativeWorkflowWidgetJob::Interactive { reply, .. } => {
                                            let _ = reply.send(workflow_widget_ui::Outcome::Unavailable);
                                        }
                                        NativeWorkflowWidgetJob::Check(reply) => { let _ = reply.send(false); }
                                        NativeWorkflowWidgetJob::Run(reply) => { let _ = reply.send(None); }
                                    }
                                    continue;
                                }
                                #[cfg(unix)]
                                HostJob::QueryRetention(_, _, reply) => {
                                    let _ = reply.send(Err(datazen_ui_api::native_query_retention::Error::Unavailable));
                                    continue;
                                }
                                #[cfg(target_os = "linux")]
                                HostJob::CombinedRetention(_, _, reply) => {
                                    let _ = reply.send(Err(datazen_ui_api::native_combined_retention::Error::Unavailable));
                                    continue;
                                }
                                HostJob::SavedDelete(_, reply) => {
                                    let _ = reply.send(datazen_ui_api::native_saved_delete::Outcome::Unavailable);
                                    continue;
                                }
                                HostJob::CancelSavedDelete(_) => continue,
                                #[cfg(unix)]
                                HostJob::SavedObjectFilter(_, reply) => {
                                    let _ = reply.send(datazen_ui_api::native_saved_object_filter::Outcome::Unavailable);
                                    continue;
                                }
                                #[cfg(unix)]
                                HostJob::LegacySnippets(_, reply) => {
                                    let _ = reply.send(Err(datazen_ui_api::native_legacy_snippets::Error::Unavailable));
                                    continue;
                                }
                                HostJob::GridExport { work, .. } => {
                                    work.unavailable();
                                    continue;
                                }
                                HostJob::NavigatorBatchExport(work) => {
                                    work.unavailable();
                                    continue;
                                }
                                HostJob::NavigatorObjects(_, reply) => {
                                    let _ = reply.send(Err(navigator_objects::UNAVAILABLE.into()));
                                    continue;
                                }
                                HostJob::SqlCommand(command) => {
                                    command(sql_jobs::Worker::Unavailable);
                                    continue;
                                }
                                HostJob::DetachedSync(job) => {
                                    job.unavailable();
                                    continue;
                                }
                                HostJob::NativeMcpClient { epoch, action } => Deliver(AdapterDelivery::NativeMcpClient {
                                    epoch,
                                    action,
                                    result: Err("The MCP client worker could not start.".into()),
                                }),
                                HostJob::NativePrompts { epoch, .. } => Deliver(AdapterDelivery::NativePrompts {
                                    epoch, result: Err(live_prompts::UNAVAILABLE.into()),
                                }),
                                HostJob::ReadFileSchemaCatalog { epoch, side, .. } => Deliver(AdapterDelivery::FileSchemaCatalogRead {
                                    epoch, side, result: Err(live_transfer::schema_catalog_reselect()),
                                }),
                                HostJob::ReadNamedFileTransferTable { epoch, side, .. }
                                | HostJob::ReadNativeTransfer { epoch, side, .. } => Deliver(AdapterDelivery::NativeTransferRead {
                                    epoch, side, result: Err("The transfer worker could not start.".into()),
                                }),
                                HostJob::ReviewNativeTransfer { epoch, .. } => Deliver(AdapterDelivery::NativeTransferReviewed { epoch, result: Err("The transfer worker could not start.".into()) }),
                                HostJob::ReadNativeMigrationHistory { epoch, operation } => Deliver(AdapterDelivery::NativeMigrationHistoryRead {
                                    epoch, operation, result: Err("Could not read migration run history.".into()),
                                }),
                                HostJob::NativeMigrationProfiles { epoch, kind, .. } => Deliver(AdapterDelivery::NativeMigrationProfiles {
                                    epoch, kind, result: Err(migration_profiles::Error::Unavailable),
                                }),
                                HostJob::RecoverNativeSyncHistory { epoch, .. } => Deliver(AdapterDelivery::NativeSyncHistoryRecovered {
                                    epoch, result: Err(datazen_ui_api::native_transfer::NativeSyncHistoryError::Unavailable),
                                }),
                                HostJob::RunNativeTransfer { epoch, .. } => Deliver(AdapterDelivery::NativeTransferFinished {
                                    epoch, result: Err("The transfer worker could not start.".into()),
                                }),
                                HostJob::ReviewNativeCsv { epoch, .. } => Deliver(AdapterDelivery::NativeCsvReviewed {
                                    epoch, result: Err("The CSV preview worker could not start.".into()),
                                }),
                                HostJob::AppendNativeCsv { epoch, .. } => Deliver(AdapterDelivery::NativeCsvAppended {
                                    epoch, result: Err("The CSV import worker could not start.".into()),
                                }),
                                HostJob::PreviewNativeSync { epoch, .. } => Deliver(AdapterDelivery::NativeSyncPreviewed {
                                    epoch, result: Err("The data sync preview worker could not start.".into()),
                                }),
                                HostJob::CompareNativeSchema { epoch, .. } => Deliver(AdapterDelivery::NativeSchemaCompared {
                                    epoch, result: Err("The schema comparison worker could not start.".into()),
                                }),
                                HostJob::ReadQueryTool { request, reply } => {
                                    let _ = reply.send(QueryToolReadReply {
                                        request,
                                        result: Err(QueryToolReadError::Unavailable),
                                    });
                                    continue;
                                }
                                HostJob::CloseSql { reply, .. } => {
                                    let _ = reply.send(datazen_ui_api::native_sql_close::Outcome::Unavailable);
                                    continue;
                                }
                                HostJob::CloseKv { .. } | HostJob::RetireEditedConnection { .. } => continue,
                                HostJob::ProbeConnection { request_id, .. } => Deliver(AdapterDelivery::ConnectionProbed {
                                    request_id, result: Err(ConnectionProbeError::Unavailable),
                                }),
                                HostJob::ProbeKv { epoch, .. } => Deliver(AdapterDelivery::KvProbed {
                                    epoch, result: Err(KvProbeError::Unavailable),
                                }),
                                HostJob::NativeKvAllSearch { request, reply, .. } => {
                                    let _ = reply.send(datazen_ui_api::NativeKvAllSearchDelivery {
                                        request, result: Err(datazen_ui_api::NativeKvStringSearchError::Unavailable),
                                    });
                                    continue;
                                }
                                HostJob::NativeKvStringSearch { request, reply, .. } => {
                                    let _ = reply.send(datazen_ui_api::NativeKvStringSearchDelivery {
                                        request, result: Err(datazen_ui_api::NativeKvStringSearchError::Unavailable),
                                    });
                                    continue;
                                }
                                HostJob::ReadKv(_, request) => Deliver(AdapterDelivery::KvRead {
                                    request,
                                    result: Err("the job runtime did not start".into()),
                                }),
                                HostJob::OpenConnection { generation, id } => Deliver(AdapterDelivery::ConnectionOpened {
                                    generation,
                                    id,
                                    catalog: Err(format!("the job runtime did not start: {error}")),
                                }),
                                HostJob::RefreshQueryCompletion { serial, connection_id, .. } => Deliver(AdapterDelivery::QueryCompletionRefreshed {
                                    serial,
                                    connection_id,
                                    result: Err(format!("the job runtime did not start: {error}")),
                                }),
                                HostJob::PreviewTableRead { epoch, .. } => Deliver(AdapterDelivery::TableReadPreview {
                                    epoch, result: Err(format!("the job runtime did not start: {error}")),
                                }),
                                HostJob::ReadTable { generation, .. } => Deliver(AdapterDelivery::NativeTablePage {
                                    generation,
                                    page: Err(format!("the job runtime did not start: {error}")),
                                }),
                                HostJob::TableTransaction { generation, .. } => Deliver(AdapterDelivery::NativeTableTransaction {
                                    generation,
                                    snapshot: datazen_ui_api::native_table_transaction::Snapshot {
                                        state: datazen_ui_api::native_table_transaction::State::Unknown,
                                        lost: false,
                                        error: Some("The table transaction worker did not start.".into()),
                                    },
                                }),
                                #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                                HostJob::ReadRetainedTableTimeDisplay(request) => HostAnswer::RetainedTableTimeDisplay {
                                    request, result: Err(TimeDisplayReadRefusal::ReadFailed),
                                },
                                #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                                HostJob::AcceptRetainedTableTimeDisplay(ack) => {
                                    worker_time_display.finish(&ack);
                                    Deliver(AdapterDelivery::NativeTableTimeDisplayCommitted { ack, committed: false })
                                }
                                HostJob::ReadBoundTable { generation, target, .. } => Deliver(AdapterDelivery::BoundTable {
                                    generation, target, result: Err("The table worker could not start.".into()),
                                }),
                                HostJob::ReadColumnStats { revision, .. } => Deliver(AdapterDelivery::ColumnStats {
                                    revision, result: Err(bound_structure::STALE.into()),
                                }),
                                HostJob::ReadQueryCompletionColumns { serial, target, .. } => Deliver(AdapterDelivery::QueryCompletionColumns {
                                    serial, target, result: Err("The metadata worker could not start.".into()),
                                }),
                                HostJob::ReadBoundStructure { generation, target, .. } => Deliver(AdapterDelivery::BoundStructure {
                                    generation, target, result: Err("The structure worker could not start.".into()),
                                }),
                                HostJob::ReadErCatalog { request, reply, .. } => {
                                    use datazen_ui_api::native_er_catalog::{Error, Reply};
                                    let _ = reply.send(Reply { request, result: Err(Error::Unavailable) });
                                    continue;
                                }
                                HostJob::DescribeCreateTable { reply, .. } => {
                                    let _ = reply.send(Err("The structure worker could not start.".into()));
                                    continue;
                                }
                                HostJob::SubmitCreateTable { reply, .. } => {
                                    let _ = reply.send(Err("The structure worker could not start.".into()));
                                    continue;
                                }
                                HostJob::PreviewCreateTable { reply, .. } => {
                                    let _ = reply.send(Err("The structure worker could not start.".into()));
                                    continue;
                                }
                                HostJob::ChangeStructure { reply, .. } => {
                                    let _ = reply.send(Err("The structure worker could not start.".into()));
                                    continue;
                                }
                                HostJob::ReadStructure { generation, table, .. } => HostAnswer::Structure {
                                    generation,
                                    table,
                                    fk_actions: None,
                                    structure: Err(format!(
                                        "the job runtime did not start: {error}"
                                    )),
                                },
                                HostJob::RefreshNativeDashboardQuery(request) =>
                                    Deliver(AdapterDelivery::NativeDashboardQueryRefreshed {
                                        request,
                                        result: Err(datazen_ui_api::NativeDashboardCaptureError::Unavailable),
                                    }),
                                #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
                                HostJob::RunNativeLegacyDashboardReport(job) => HostAnswer::NativeLegacyDashboardReportRan(
                                    legacy_dashboard_report::Answer {job,result:Err(datazen_ui_api::native_legacy_dashboard_report::RunError::Unavailable)}),
                                #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report", feature = "native-workflow-widget-run"))]
                                HostJob::RunNativeIntegerTable(packet) => HostAnswer::NativeIntegerTableRan(
                                    legacy_dashboard_report::stock::Answer::unavailable(packet)),
                                HostJob::WidgetBars { generation, id, .. } |
                                HostJob::RefreshNativeDashboardSql { generation, id } => HostAnswer::WidgetBars {
                                    generation,
                                    id,
                                    bars: Err(format!("the job runtime did not start: {error}")),
                                    alert_fired: false,
                                },
                                HostJob::InboundRefs { generation, .. } => Deliver(AdapterDelivery::InboundRefsRead {
                                    generation,
                                    table: String::new(),
                                    refs: Err(format!("the job runtime did not start: {error}")),
                                }),
                                HostJob::CommitCells { generation, .. } => Deliver(AdapterDelivery::CommitCount {
                                    generation,
                                    count: Err(format!("the job runtime did not start: {error}")),
                                }),
                                HostJob::PreviewCells { nonce, .. } => Deliver(AdapterDelivery::CellPreviewRead {
                                    nonce,
                                    result: Err("The preview worker did not start.".into()),
                                }),
                                HostJob::DeleteHistoryRow { request, .. } => Deliver(AdapterDelivery::HistoryRowDeleted { request, result: Err("History worker unavailable".into()) }),
                                HostJob::SaveHistorySql { export_id, .. } => Deliver(AdapterDelivery::HistorySqlSaved {
                                    export_id, result: Err("History export worker unavailable".into()),
                                }),
                                HostJob::SaveWorkflowCsv { export_id, .. } =>
                                    Deliver(AdapterDelivery::WorkflowCsvSaved {
                                        export_id,
                                        result: Err("The result export worker did not start.".into()),
                                    }),
                                HostJob::ReleaseNativeQueryResult { .. } => continue,
                                HostJob::CommitNativeQueryEdits(request) => Deliver(AdapterDelivery::NativeQueryEditsCommitted {
                                    result_id: request.result_id, outcome: datazen_ui_api::NativeQueryEditsOutcome {
                                        error: Some("The query write worker did not start.".into()),
                                        ..Default::default()
                                    },
                                }),
                                #[cfg(unix)]
                                HostJob::ProbeNativeTunnel { epoch, .. } => Deliver(AdapterDelivery::NativeTunnelProbeFinished {
                                    epoch, result: Err(datazen_ui_api::NativeTunnelProbeError::Unavailable),
                                }),
                                HostJob::SaveNativeChart { owner, .. } =>
                                    Deliver(AdapterDelivery::NativeChartSaved {
                                        owner,
                                        result: Err("The chart export worker did not start.".into()),
                                    }),
                                HostJob::SavePublishedQueryArtifact { result_id, .. } =>
                                    Deliver(AdapterDelivery::PublishedQueryArtifactSaved {
                                        result_id,
                                        result: Err("The result export worker did not start.".into()),
                                    }),
                                HostJob::SaveNativeQueryExport { result_id, .. } =>
                                    Deliver(AdapterDelivery::NativeQueryExportSaved {
                                        result_id,
                                        result: Err("The result export worker did not start.".into()),
                                    }),
                                HostJob::ReadQueryHistory { generation, .. } =>
                                    Deliver(AdapterDelivery::QueryHistoryRead {
                                        generation,
                                        result: Err("The query history worker did not start.".into()),
                                    }),
                                HostJob::SearchToolbarQueryHistory { generation, .. } =>
                                    Deliver(AdapterDelivery::ToolbarQueryHistorySearched {
                                        generation,
                                        result: Err(datazen_ui_api::ToolbarQueryHistorySearchError::Unavailable),
                                    }),
                                HostJob::ReadToolbarFavorites { generation, .. } =>
                                    Deliver(AdapterDelivery::ToolbarFavoritesRead {
                                        generation,
                                        result: Err(datazen_ui_api::ToolbarFavoritesError::Unavailable),
                                    }),
                                HostJob::ToolbarHistoryClear { owner, .. } =>
                                    Deliver(AdapterDelivery::ToolbarHistoryClear {
                                        epoch: owner.epoch,
                                        result: Err(datazen_ui_api::toolbar_query_history_clear::ToolbarHistoryClearError::Unavailable),
                                    }),
                                HostJob::ReadGlobalQueryHistory { epoch, .. } =>
                                    Deliver(AdapterDelivery::GlobalQueryHistoryRead {
                                        epoch,
                                        result: Err("The query history worker did not start.".into()),
                                    }),
                                HostJob::ExplainQuery { generation, .. } => HostAnswer::QueryExplained {
                                    generation,
                                    result: Err("The query plan could not be prepared.".into()),
                                },
                                HostJob::EndEditorTransaction { confirmation, .. } => {
                                    if let Some(request) = confirmation { let _ = request.reply.send(false); }
                                    continue;
                                }
                                HostJob::RollbackEditorTransaction { reply, .. } => {
                                    let _ = reply.send(false);
                                    continue;
                                }
                                HostJob::RunQuery { generation, script: true, .. } => HostAnswer::QueryScriptPages {
                                    generation,
                                    pages: Err("the query worker did not start".into()),
                                },
                                HostJob::RunQuery { generation, script: false, .. } => HostAnswer::QueryPage {
                                    generation,
                                    page: Err(format!("the job runtime did not start: {error}")),
                                    execution_stats: None,
                                    artifact: None,
                                    published: None,
                                    native_block_reason: None,
                                },
                                HostJob::ValueSearch { generation, .. } => {
                                    Deliver(AdapterDelivery::ValueSearched {
                                        generation,
                                        hits: Err(format!(
                                            "the job runtime did not start: {error}"
                                        )),
                                    })
                                }
                                HostJob::RunWorkflow { generation, .. } => {
                                    Deliver(AdapterDelivery::NativeWorkflowRun {
                                        generation,
                                        results: Err(format!(
                                            "the job runtime did not start: {error}"
                                        )),
                                    })
                                }
                            };
                            if answer_tx.send(answer).is_err() {
                                break;
                            }
                        }
                        return;
                    }
                };
                let mut index_attachment_revision = None;
                #[cfg(unix)]
                let mut opened_profile: Option<(datazen_ui_api::native_sql_close::Owner,
                    Arc<crate::store::saved_delete::SavedDeleteTicket>)> = None;
                #[cfg(unix)]
                let mut opened_other_delete_profile = None;
                #[cfg(unix)]
                let mut object_filter = crate::saved_object_filter_controller::Controller::default();
                #[cfg(unix)]
                let mut query_retention = crate::history::query_retention_worker::Controller::default();
                #[cfg(unix)]
                let mut toolbar_history_clear = toolbar_clear::Controller::default();
                #[cfg(target_os = "linux")]
                let mut combined_retention = crate::history::combined_retention_worker::Controller::default();
                let mut grid_export_receipt = None;
                #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                let mut retained_time_read = retained_time_display::Worker::default();
                let mut migration_jobs_lock = live_data_sync::jobs_lock(&worker_data_dir);
                let migration_jobs_owner = migration_jobs_lock.as_mut().and_then(|lock| lock.try_write().ok());
                let migration_jobs = migration_jobs_owner.as_ref().and_then(|_| {
                    runtime.block_on(live_data_sync::jobs_host(&worker_data_dir)).ok()
                });
                let migration_ports = live_data_sync::ExecutionPorts {
                    runtime: &worker_runtime,
                    connections: &worker_service,
                    jobs: migration_jobs.as_ref(),
                    history: &worker_history,
                };
                let mut result_leases = live_result_write::Leases::default();
                let mut retained = retained_kv::Sessions::default();
                let mut recent = kv_recent::Recent::default();
                #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
                let mut workflow_projection_proof: Option<(workflow_widget_ui::Ticket,
                    QueuedSqlOwner, Arc<datazen_driver_bundle::file::ProjectionMainProof>)> = None;
                // Independent of the active page; the worker keeps its Tokio
                // runtime live even while waiting for UI jobs.
                let monitor_engine = monitor_host.as_ref().map(|host| host.start(&runtime));
                while let Some(job) = runtime.block_on(job_rx.recv()) {
                    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
                    if workflow_projection_proof.as_ref().is_some_and(|(_, owner, proof)| {
                        !proof.still_current() || worker_session.lock().ok().and_then(|live|
                            QueuedSqlAdmission::snapshot(&live)).as_ref() != Some(owner)
                    }) {
                        workflow_projection_proof = None;
                        if let Ok(mut clear) = worker_workflow_widget_physical.lock() { *clear = None; }
                    }
                    let current = live_result_write::attachment(&worker_session);
                    runtime.block_on(result_leases.prune(&worker_runtime, current.as_deref()));
                    let attached_generation = worker_session.lock().ok()
                        .filter(|live| live.is_open()).map(|live| live.generation);
                    runtime.block_on(worker_transactions.prune(&worker_runtime, attached_generation));
                    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                    retained_time_read.prune(&worker_time_display, &worker_session);
                    let answer = match job {
                        HostJob::NativeMcpClient { epoch, action } => {
                            let result = runtime.block_on(crate::native_mcp_client::perform_action(
                                &worker_native_mcp_clients,
                                &worker_data_dir,
                                &action,
                            ));
                            Deliver(AdapterDelivery::NativeMcpClient { epoch, action, result })
                        }
                        HostJob::ReadQueryTool { request, reply } => {
                            let result = runtime.block_on(live_query_tool_metadata::read(&worker_session, &request));
                            let _ = reply.send(QueryToolReadReply { request, result });
                            continue;
                        }
                        #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
                        HostJob::RunNativeWorkflowWidget { intent, owner, main_id, operation } => {
                            let read_session = || {
                                let live = worker_session.lock().ok()?;
                                if QueuedSqlAdmission::snapshot(&live).as_ref() != Some(&owner)
                                    || !live.read_only || live.database.as_deref() != Some(local_db::CATALOG)
                                    || live.opened_file_identity.as_ref() != Some(&main_id)
                                { return None; }
                                Some((live.driver.clone()?, live.handle.clone()?))
                            };
                            match operation {
                                NativeWorkflowWidgetJob::Interactive { operation, ticket, reply } => {
                                    use workflow_widget_ui::{Operation, Outcome};
                                    let result = read_session().and_then(|(driver, handle)| {
                                        if intent.ticket(owner.generation, &owner.handle_id, &owner.pool_id) != ticket {
                                            return None;
                                        }
                                        let current = || read_session().is_some();
                                        let definition_store = &worker_workflow_store;
                                        let dashboard_store = &worker_dashboard_store;
                                        let data = &worker_data_dir;
                                        let connection = &owner.connection;
                                        match operation {
                                            Operation::Check => {
                                                workflow_projection_proof = None;
                                                *worker_workflow_widget_physical.lock().ok()? = None;
                                                let physical = runtime.block_on(intent.preflight(data, dashboard_store, definition_store,
                                                    connection, &driver, &handle, current))?;
                                                let scoped = worker_session.lock().ok().and_then(|live| QueuedSqlAdmission::snapshot(&live))?;
                                                if scoped != owner { return None; }
                                                let latest = if intent.pending_report {
                                                    let current = || current() && physical.still_current();
                                                    match intent.list(data,dashboard_store,definition_store,connection,current)?.first() {
                                                        Some(row) => {
                                                            let exact=row.execution;
                                                            let table=intent.read(data,dashboard_store,definition_store,connection,exact,current)?;
                                                            Some((exact.to_string(),table))
                                                        }
                                                        None => None,
                                                    }
                                                } else {None};
                                                let physical = Arc::new(physical);
                                                *worker_workflow_widget_physical.lock().ok()? = Some((ticket, physical.clone()));
                                                workflow_projection_proof = Some((ticket, scoped, physical));
                                                if intent.pending_report {Some(Outcome::QualifiedPending {ticket,latest})}
                                                else {Some(Outcome::Qualified(ticket))}
                                            }
                                            Operation::Run(proof) if proof == ticket => {
                                                let (qualified, _, physical) = workflow_projection_proof.as_ref()?;
                                                if qualified != &ticket || !physical.still_current() { return None; }
                                                let execution = runtime.block_on(intent.run(data, dashboard_store,
                                                    definition_store, connection, &driver, &handle, physical, current))?;
                                                let table = intent.read(data, dashboard_store, definition_store,
                                                    connection, execution, current)?;
                                                physical.still_current().then_some(Outcome::Completed { execution: execution.to_string(), table })
                                            }
                                            Operation::History(proof) if proof == ticket => {
                                                let (qualified, _, physical) = workflow_projection_proof.as_ref()?;
                                                if qualified != &ticket || !physical.still_current() { return None; }
                                                let list = intent.list(data, dashboard_store, definition_store, connection, current)?;
                                                physical.still_current().then_some(Outcome::History(list.into_iter().map(|r| workflow_widget_ui::RunSummary {
                                                    execution: r.execution.to_string(),
                                                    completed_at_ms: r.completed_at_ms, row_count: r.row_count,
                                                }).collect()))
                                            }
                                            Operation::Detail(proof, id) if proof == ticket => {
                                                let (qualified, _, physical) = workflow_projection_proof.as_ref()?;
                                                if qualified != &ticket || !physical.still_current() { return None; }
                                                let execution = uuid::Uuid::parse_str(&id).ok()?;
                                                if execution.to_string() != id { return None; }
                                                let table = intent.read(data, dashboard_store, definition_store,
                                                    connection, execution, current)?;
                                                physical.still_current().then_some(Outcome::Detail { execution: id, table })
                                            }
                                            _ => None,
                                        }
                                    }).unwrap_or(Outcome::Unavailable);
                                    let _ = reply.send(result);
                                }
                                NativeWorkflowWidgetJob::Check(reply) => {
                                    let qualified = read_session().and_then(|(driver, handle)| runtime.block_on(intent.preflight(
                                        &worker_data_dir, &worker_dashboard_store, &worker_workflow_store,
                                        &owner.connection, &driver, &handle, || read_session().is_some(),
                                    ))).is_some();
                                    let _ = reply.send(qualified);
                                }
                                NativeWorkflowWidgetJob::Run(reply) => {
                                    let result = read_session().and_then(|(driver, handle)| {
                                        let (qualified, _, physical) = workflow_projection_proof.as_ref()?;
                                        if &intent.ticket(owner.generation, &owner.handle_id, &owner.pool_id) != qualified {
                                            return None;
                                        }
                                        runtime.block_on(intent.run(
                                            &worker_data_dir, &worker_dashboard_store, &worker_workflow_store,
                                            &owner.connection, &driver, &handle, physical, || read_session().is_some(),
                                        ))
                                    });
                                    let _ = reply.send(result);
                                }
                            }
                            continue;
                        }
                        HostJob::RollbackEditorTransaction { tab, pin, reply } => {
                            let current = worker_session.lock().is_ok_and(|live| {
                                live.generation == pin.generation
                                    && live.allows_editor_query_database(&pin.target)
                            });
                            let rolled_back = current && runtime.block_on(worker_transactions.rollback(
                                &worker_runtime,
                                tab,
                                pin,
                            ));
                            let _ = reply.send(rolled_back);
                            continue;
                        }
                        HostJob::EndEditorTransaction { tab, confirmation } => {
                            if let Some(request) = confirmation {
                                let current = worker_session.lock().is_ok_and(|live| {
                                    live.generation == request.pin.generation
                                        && live.allows_editor_query_database(&request.pin.target)
                                        && live.allows_editor_query_database(&request.target)
                                });
                                let switched = current && runtime.block_on(worker_transactions.switch(
                                    &worker_runtime, tab, request.pin, request.target,
                                ));
                                let _ = request.reply.send(switched);
                            } else {
                                runtime.block_on(worker_transactions.release(&worker_runtime, tab));
                            }
                            continue;
                        }
                        #[cfg(unix)]
                        HostJob::QueryRetention(owner, request, reply) => {
                            let _ = reply.send(query_retention.handle(&worker_query_history, owner, request));
                            continue;
                        }
                        #[cfg(target_os = "linux")]
                        HostJob::CombinedRetention(owner, request, reply) => {
                            let _ = reply.send(combined_retention.handle(&worker_query_history, &worker_workflow_history, owner, request));
                            continue;
                        }
                        HostJob::SavedDelete(request, reply) => {
                            use datazen_ui_api::native_saved_delete::Outcome;
                            #[cfg(unix)]
                            let outcome = saved_delete.as_mut().map_or(Outcome::Unavailable, |controller| {
                                // The main live attachment is owned by this FIFO; no
                                // open/close/worker job can overtake this check and commit.
                                use datazen_ui_api::native_saved_delete::Request;
                                match request {
                                    Request::PrepareConnected { owner, id, expected_name, live } => {
                                        if !worker_session.lock().is_ok_and(|session| saved_delete_owner(&session).as_ref()==Some(&live)) {
                                            Outcome::Stale
                                        } else if let Some((bound, opened)) = opened_profile.as_ref().or(opened_other_delete_profile.as_ref()) {
                                            if bound != &live { Outcome::Stale }
                                            else {
                                                let updated = recent.delete_ticket();
                                                controller.prepare_connected(owner, id, expected_name, live, updated.as_ref().unwrap_or(opened))
                                            }
                                        } else {
                                            Outcome::Stale
                                        }
                                    }
                                    Request::ConfirmConnected { owner, id, live } => {
                                        let exact = live.clone();
                                        let profile_id = id.clone();
                                        let outcome = runtime.block_on(controller.confirm_connected(owner, id, live,
                                            || close_saved_delete_owner(&worker_session, &worker_schemas, &exact)));
                                        if matches!(&outcome, Outcome::ConnectedFinished {
                                            close: datazen_ui_api::native_sql_close::Outcome::Closed
                                                | datazen_ui_api::native_sql_close::Outcome::DetachedCleanupUnconfirmed,
                                            ..
                                        }) {
                                            runtime.block_on(worker_runtime.close_sessions_for_connection(
                                                crate::host_request_context(),
                                                &datazen::shared::id::ConnectionId::new(profile_id),
                                            ));
                                        }
                                        outcome
                                    }
                                    disconnected => controller.run(disconnected, |id| worker_session.lock().is_ok_and(|session| {
                                        session.connection.as_deref() != Some(id)
                                    })),
                                }
                            });
                            #[cfg(not(unix))]
                            let outcome = { drop(request); Outcome::Unavailable };
                            if let Outcome::Removed { id } = &outcome {
                                if runtime.block_on(retained.invalidate(&worker_session, id)).is_err() {
                                    tracing::warn!("Could not retire the removed {} connection", "key-value");
                                }
                                runtime.block_on(worker_runtime.close_sessions_for_connection(
                                    crate::host_request_context(),
                                    &datazen::shared::id::ConnectionId::new(id.clone()),
                                ));
                            }
                            let _ = reply.send(outcome);
                            continue;
                        }
                        HostJob::CancelSavedDelete(owner) => {
                            #[cfg(unix)]
                            if let Some(controller) = &mut saved_delete {
                                controller.cancel(owner);
                            }
                            #[cfg(not(unix))]
                            let _ = owner;
                            continue;
                        }
                        #[cfg(unix)]
                        HostJob::SavedObjectFilter(request, reply) => {
                            use datazen_ui_api::native_saved_object_filter::Outcome;
                            let (owner, target) = request.scope();
                            let target = target.clone();
                            let current = worker_session.lock().map(|live| object_filter_session(&live));
                            let outcome = match (worker_delete_repository.as_deref(), current) {
                                (Some(repo), Ok(current)) => {
                                    let outcome = object_filter.run(repo, &mut opened_profile, current.as_ref(), request);
                                    if let Outcome::Saved(prefs) = &outcome {
                                        if target.session.as_ref().is_some_and(|session| session.connection_id == target.id) {
                                            if let Ok(mut live) = worker_session.lock() {
                                                if object_filter_session(&live) == current {
                                                    live.object_filter = Some(prefs.clone());
                                                }
                                            }
                                        }
                                    }
                                    outcome
                                }
                                _ => Outcome::Unavailable,
                            };
                            object_filter.deliver(owner, &target, reply, outcome);
                            continue;
                        }
                        #[cfg(unix)]
                        HostJob::LegacySnippets(request, reply) => {
                            let _ = reply.send(worker_snippets.run_legacy_request(request));
                            continue;
                        }
                        HostJob::GridExport {
                            work,
                            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                            owner,
                        } => {
                            let receipt = grid_export_receipt.as_ref();
                            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                            let receipt = retained_time_read.receipt(&owner).or(receipt);
                            runtime.block_on(work.run(&worker_session, receipt));
                            continue;
                        }
                        HostJob::NavigatorBatchExport(work) => {
                            runtime.block_on(work.run(&worker_session));
                            continue;
                        }
                        HostJob::NavigatorObjects(request, reply) => {
                            let _ = reply.send(runtime.block_on(navigator_objects::read(&worker_session, request)));
                            continue;
                        }
                        HostJob::SqlCommand(command) => {
                            command(sql_jobs::Worker::Ready(&runtime, &worker_session));
                            continue;
                        }
                        HostJob::DetachedSync(job) => {
                            runtime.block_on(job.run(&worker_service, &worker_registry, &worker_history, &worker_data_dir, Some(&migration_ports)));
                            continue;
                        }
                        HostJob::NativePrompts { epoch, request } => Deliver(AdapterDelivery::NativePrompts {
                            epoch,
                            result: runtime.block_on(live_prompts::run(&worker_data_dir, &worker_registry, request)),
                        }),
                        HostJob::CloseSql { request, reply } => {
                            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                            retained_time_read.clear();
                            let owns_attachment = worker_session.lock().is_ok_and(|session| {
                                saved_sql_close_owner(&session).as_ref() == Some(&request.owner)
                            });
                            if owns_attachment {
                                runtime.block_on(live_table_transaction::retire_connection(
                                    &worker_runtime,
                                    &worker_session,
                                    &request.owner.connection_id,
                                ));
                            }
                            let outcome = runtime.block_on(close_owned_sql(
                                &worker_session, &worker_schemas, &request.owner,
                            ));
                            let _ = reply.send(outcome);
                            continue;
                        }
                        HostJob::CloseKv { connection_id, session_generation } => {
                            runtime.block_on(retained.close(
                                &worker_session, &connection_id, session_generation,
                            ));
                            continue;
                        }
                        HostJob::RetireEditedConnection { id } => {
                            runtime.block_on(live_table_transaction::retire_connection(
                                &worker_runtime,
                                &worker_session,
                                &id,
                            ));
                            let detached = runtime.block_on(retire_edited_connection(
                                &worker_session, &worker_schemas, &mut retained, &id,
                            ));
                            if detached {
                                index_attachment_revision = None;
                                #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                                retained_time_read.clear();
                            }
                            runtime.block_on(worker_runtime.close_sessions_for_connection(
                                crate::host_request_context(),
                                &datazen::shared::id::ConnectionId::new(id),
                            ));
                            continue;
                        }
                        HostJob::ProbeConnection { request_id, config } => {
                            let result = runtime.block_on(probe_connection(
                                &worker_data_dir, &registry, config, ProbeRoute::Standard,
                            ));
                            Deliver(AdapterDelivery::ConnectionProbed { request_id, result })
                        }
                        HostJob::ProbeKv { epoch, config } => {
                            let result = runtime.block_on(probe_connection(
                                &worker_data_dir, &registry, config, ProbeRoute::DirectKv,
                            )).map_err(|error| match error {
                                ConnectionProbeError::Unavailable => KvProbeError::NotLinked,
                                ConnectionProbeError::TimedOut => KvProbeError::TimedOut,
                                _ => KvProbeError::Failed,
                            });
                            Deliver(AdapterDelivery::KvProbed { epoch, result })
                        }
                        HostJob::NativeKvAllSearch { activation, request, work, reply } => {
                            let result = if Some(activation) == retained_kv::activation(&worker_session, &request.owner.connection_id, request.owner.session_generation) {
                                runtime.block_on(native_kv_string_search::run_all(&worker_session, &request, work))
                            } else { Err(datazen_ui_api::NativeKvStringSearchError::Stale) };
                            let _ = reply.send(datazen_ui_api::NativeKvAllSearchDelivery { request, result });
                            continue;
                        }
                        HostJob::NativeKvStringSearch { activation, request, work, reply } => {
                            let result = if Some(activation) == retained_kv::activation(&worker_session, &request.owner.connection_id, request.owner.session_generation) {
                                runtime.block_on(native_kv_string_search::run(&worker_session, &request, work))
                            } else { Err(datazen_ui_api::NativeKvStringSearchError::Stale) };
                            let _ = reply.send(datazen_ui_api::NativeKvStringSearchDelivery { request, result });
                            continue;
                        }
                        HostJob::ReadKv(activation, request) => {
                            use datazen_ui_api::native_kv::KvReadKind;
                            let result = match activation {
                                Some(activation) if Some(activation) == retained_kv::activation(
                                    &worker_session, &request.connection_id, request.session_generation,
                                ) => match &request.kind {
                                    KvReadKind::OverviewRecent(op) => Ok(KvReply::OverviewRecent(
                                        recent.execute(&request, activation, op),
                                    )),
                                    KvReadKind::OverviewDetail { key } => {
                                        recent.begin_detail();
                                        let result = runtime.block_on(native_kv::read(&worker_session, &request));
                                        if let Ok(KvReply::Detail(detail)) = &result {
                                            recent.observe(&worker_session, &request, activation, key, detail);
                                        }
                                        result
                                    }
                                    KvReadKind::Detail { .. } => {
                                        recent.begin_detail();
                                        runtime.block_on(native_kv::read(&worker_session, &request))
                                    }
                                    _ => runtime.block_on(native_kv::read(&worker_session, &request)),
                                },
                                _ => Err(format!("This {} request belongs to an earlier activation.", "key-value")),
                            };
                            Deliver(AdapterDelivery::KvRead { request, result })
                        }
                        HostJob::RefreshQueryCompletion { serial, connection_id, session } => {
                            let result = runtime.block_on(query_catalog_refresh::refresh(
                                &worker_session,
                                &worker_schemas,
                                &session,
                                &connection_id,
                            ));
                            Deliver(AdapterDelivery::QueryCompletionRefreshed {
                                serial,
                                connection_id,
                                result,
                            })
                        }
                        HostJob::OpenConnection { generation, id } => {
                            index_attachment_revision = None;
                            let index_revision = worker_profiles.revision_of(&id);
                            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                            retained_time_read.clear();
                            let id_for_answer = id.clone();
                            #[cfg(unix)]
                            let bound_config = worker_delete_repository.as_ref().and_then(|repo| {
                                let (ticket, config) = repo.open_with_saved_revision(
                                    &crate::host_connection_scope(), &id,
                                ).ok().flatten()?;
                                let driver = runtime.block_on(registry.get(&config.database_type))?;
                                (driver.driver_category() == datazen_driver_api::DriverCategory::Sql
                                    || (datazen_driver_api::driver_is_key_value(&driver.driver_type()) && !repo.kv_recent_default_eligible()))
                                    .then_some((ticket, config))
                            });
                            #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
                            let bound_config = worker_delete_repository.as_ref().and_then(|repo| {
                                let (ticket, config) = repo.report_open_with_saved_revision(
                                    &crate::host_connection_scope(), &id).ok().flatten()?;
                                let driver = runtime.block_on(registry.get(&config.database_type))?;
                                driver.supports_retained_report().then_some((ticket, config))
                            }).or(bound_config);
                            #[cfg(unix)]
                            let (catalog, opened, recent_storage) = match bound_config {
                                Some((ticket, config)) => (
                                    runtime.block_on(open_connection_config(
                                        Some(&worker_runtime),
                                        &worker_data_dir, &registry, &worker_session, &worker_schemas, &mut retained, &id, generation, config,
                                    )),
                                    Some(Arc::new(ticket)),
                                    kv_recent::Storage::SessionOnly,
                                ),
                                None => {
                                    let eligible = worker_delete_repository.as_ref()
                                        .filter(|repo| repo.kv_recent_default_eligible());
                                    match eligible.and_then(|repo| repo.read_kv_recent_profile(&id).ok()
                                        .map(|(config, revision, ticket)| (Arc::clone(repo), config, revision, ticket))) {
                                        Some((repo, config, revision, ticket)) => (
                                            runtime.block_on(open_connection_config(
                                                Some(&worker_runtime),
                                                &worker_data_dir, &registry, &worker_session, &worker_schemas, &mut retained, &id, generation, config,
                                            )),
                                            Some(ticket),
                                            kv_recent::Storage::Opened {
                                                repo, revision,
                                            },
                                        ),
                                        None => (
                                            runtime.block_on(open_connection(
                                                Some(&worker_runtime),
                                                &worker_service, &worker_data_dir, &registry, &worker_session, &worker_schemas, &mut retained, &id, generation,
                                            )),
                                            None,
                                            if eligible.is_some() { kv_recent::Storage::Unavailable } else { kv_recent::Storage::SessionOnly },
                                        ),
                                    }
                                }
                            };
                            #[cfg(not(unix))]
                            let catalog = runtime.block_on(open_connection(
                                Some(&worker_runtime),
                                &worker_service, &worker_data_dir, &registry, &worker_session, &worker_schemas, &mut retained, &id, generation,
                            ));
                            if catalog.is_ok() && index_revision == worker_profiles.revision_of(&id_for_answer) {
                                index_attachment_revision = Some((id_for_answer.clone(), generation, index_revision));
                            }
                            #[cfg(unix)]
                            if catalog.is_ok() {
                                recent.activated(recent_storage);
                                // The handle was connected with the config read from
                                // this very ticket. A post-open check only detects
                                // invalidation; it does not infer provenance by path.
                                let attachment = worker_session.lock().ok().and_then(|session| {
                                    if session.generation != generation {
                                        return None;
                                    }
                                    let owner = saved_delete_owner(&session)?;
                                    Some((owner, file_close_owner(&session).is_some()))
                                });
                                #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
                                if let Ok(mut session) = worker_session.lock() {
                                    session.opened_report_profile = opened.as_ref().filter(|ticket| {
                                        session.retained_report_source.is_some()
                                            && QueuedSqlAdmission::snapshot(&session).is_some_and(|owner|
                                                owner.generation == generation && owner.connection == id_for_answer)
                                            && worker_delete_repository.as_ref().is_some_and(|repo|
                                                repo.report_open_ticket_current(&crate::host_connection_scope(), ticket)
                                                    .unwrap_or(false))
                                    }).cloned();
                                }
                                let bound = opened.zip(attachment).and_then(|(ticket, (owner, file_source))| {
                                    let repo = worker_delete_repository.as_ref()?;
                                    let identical = repo.saved_delete_ticket_current(&crate::host_connection_scope(), &ticket).ok()?;
                                    (identical && owner.connection_id == id_for_answer).then_some((owner, ticket, file_source))
                                });
                                opened_profile = None;
                                opened_other_delete_profile = None;
                                if let Some((owner, ticket, file_source)) = bound {
                                    if file_source {
                                        opened_profile = Some((owner, ticket));
                                    } else {
                                        opened_other_delete_profile = Some((owner, ticket));
                                    }
                                }
                                if let Ok(mut advertised) = worker_delete_owner.lock() {
                                    *advertised = opened_profile.as_ref().or(opened_other_delete_profile.as_ref())
                                        .map(|(owner, _)| owner.clone());
                                }
                            }
                            #[cfg(unix)]
                            {
                                let current = worker_session.lock().ok().and_then(|live| object_filter_session(&live));
                                object_filter.retire_if_changed(current.as_ref());
                            }
                            Deliver(AdapterDelivery::ConnectionOpened { generation, id: id_for_answer, catalog })
                        }
                        HostJob::ValueSearch { generation, value, mode, session } => {
                            let hits = if session.allows(&worker_session) {
                                runtime.block_on(value_search_scan(
                                    &worker_session,
                                    &value,
                                    &mode,
                                ))
                            } else {
                                Err("The SQL connection changed before value search started.".into())
                            };
                            Deliver(AdapterDelivery::ValueSearched { generation, hits })
                        }
                        HostJob::RunWorkflow { generation, target, session, variables } => {
                            // Live opens and these saved runs share this FIFO. Check before
                            // resolving definitions, beginning steps or writing run history.
                            let results = if session.allows(&worker_session) {
                                runtime.block_on(run_workflow_engine(
                                    &worker_workflows,
                                    &worker_repository,
                                    &worker_session,
                                    &worker_workflow_history,
                                    &target,
                                    variables,
                                ))
                            } else {
                                Err("The SQL connection changed before the workflow started. Run it again from the intended connection.".into())
                            };
                            Deliver(AdapterDelivery::NativeWorkflowRun { generation, results })
                        }
                        HostJob::PreviewTableRead { epoch, session, table, page, page_size,
                            default_order, count_strategy, sort, filter, structured, raw_preview } => {
                            let result = if session.allows(&worker_session) {
                                runtime.block_on(preview_live_table(&worker_session, &table, page, page_size,
                                    default_order, count_strategy, sort, filter, structured, raw_preview))
                            } else { Err("The SQL connection changed. Reopen the table.".into()) };
                            Deliver(AdapterDelivery::TableReadPreview { epoch, result })
                        }
                        HostJob::ReadTable {
                            generation, table, session, page, page_size, default_order, count_strategy,
                            sort, filter, structured,
                        } => {
                            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                            let mut observed_schema = None;
                            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                            let qualify_stock = page == 0
                                && sort.is_none() && filter.is_none() && structured.is_empty()
                                && opened_profile.is_some() && worker_time_display.authority().is_some();
                            let page_result = if session.allows(&worker_session) {
                                runtime.block_on(read_table(
                                    &worker_runtime,
                                    &worker_session,
                                    &worker_schemas,
                                    &mut grid_export_receipt, generation, session,
                                    &table,
                                    None,
                                    page,
                                    page_size,
                                    default_order,
                                    count_strategy,
                                    sort,
                                    filter,
                                    structured,
                                    None,
                                    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                                    qualify_stock.then_some(&mut observed_schema),
                                ))
                            } else {
                                Err("The SQL connection changed before this read started. Reopen the table and try again.".into())
                            };
                            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                            retained_time_read.note_stock(
                                opened_profile.as_ref(), observed_schema, page_result.as_ref().ok(),
                                generation, (default_order, count_strategy),
                            );
                            Deliver(AdapterDelivery::NativeTablePage { generation, page: page_result })
                        }
                        HostJob::TableTransaction {
                            generation,
                            table,
                            session,
                            operation,
                        } => Deliver(AdapterDelivery::NativeTableTransaction {
                            generation,
                            snapshot: runtime.block_on(live_table_transaction::run(
                                &worker_runtime,
                                &worker_session,
                                &session,
                                &table,
                                operation,
                            )),
                        }),
                        #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                        HostJob::ReadRetainedTableTimeDisplay(request) => {
                            let result = runtime.block_on(retained_time_read.read(
                                &worker_time_display, &worker_session, worker_delete_repository.as_deref(),
                                opened_profile.as_ref(), &request, &worker_settings,
                            ));
                            HostAnswer::RetainedTableTimeDisplay { request, result }
                        }
                        #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                        HostJob::AcceptRetainedTableTimeDisplay(ack) => {
                            let committed = retained_time_read.promote(
                                &worker_time_display, &worker_session, worker_delete_repository.as_deref(),
                                opened_profile.as_ref(), &ack, &worker_settings,
                            );
                            Deliver(AdapterDelivery::NativeTableTimeDisplayCommitted { ack, committed })
                        }
                        HostJob::ReadBoundTable { generation, session, target, page, page_size, sort, filter, structured, value_search } => {
                            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                            retained_time_read.clear();
                            let result = if session.allows(&worker_session) {
                                runtime.block_on(read_table(&worker_runtime, &worker_session, &worker_schemas,
                                    &mut grid_export_receipt, generation, session, &target.table,
                                    Some(&target), page, page_size, NativeTableDefaultOrder::default(), None, sort, filter, structured, value_search,
                                    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                                    None,
                                ))
                            } else {
                                Err("The SQL connection changed before this read started. Reopen the table and try again.".into())
                            };
                            Deliver(AdapterDelivery::BoundTable { generation, target, result })
                        }
                        HostJob::ReadColumnStats { revision, session, target, column } => {
                            let result = runtime.block_on(column_stats::read(&worker_session, &session, &target, &column));
                            Deliver(AdapterDelivery::ColumnStats { revision, result })
                        }
                        HostJob::ReadQueryCompletionColumns { serial, session, target } => {
                            let result = runtime.block_on(bound_structure::read_query_columns(&worker_session, &session, &target));
                            Deliver(AdapterDelivery::QueryCompletionColumns { serial, target, result })
                        }
                        HostJob::ReadBoundStructure { generation, session, target } => {
                            let result = if session.allows(&worker_session) {
                                runtime.block_on(bound_structure::read(&worker_session, &target))
                            } else {
                                Err("The SQL connection changed before this read started. Reopen the table and try again.".into())
                            };
                            Deliver(AdapterDelivery::BoundStructure { generation, target, result })
                        }
                        HostJob::ReadErCatalog { request, reply, queued_at } => {
                            use datazen_ui_api::native_er_catalog::Reply;
                            let result = runtime.block_on(er_catalog::read(&worker_session, &request, queued_at));
                            let _ = reply.send(Reply { request, result });
                            continue;
                        }
                        HostJob::DescribeCreateTable { session, target, reply } => {
                            let result = runtime.block_on(create_table::describe(&worker_session, &session, target));
                            let _ = reply.send(result);
                            continue;
                        }
                        HostJob::SubmitCreateTable { session, request, reviewed, revision, reply } => {
                            let target = &request.target;
                            let result = if index_attachment_revision.as_ref()
                                == Some(&(target.current.connection_id.clone(), target.live_generation, revision))
                            {
                                runtime.block_on(create_table::submit(
                                    &worker_session, &session, &worker_runtime, request, reviewed, revision,
                                ))
                            } else {
                                Err("The connection profile changed. Review the table again.".into())
                            };
                            let _ = reply.send(result);
                            continue;
                        }
                        HostJob::PreviewCreateTable { session, request, reply } => {
                            let result = runtime.block_on(create_table::preview(&worker_session, &session, request));
                            let _ = reply.send(result);
                            continue;
                        }
                        HostJob::ChangeStructure { session, target, revision, change, reply } => {
                            let safe = worker_settings.lock().map_or(true, |settings| native_safe_mode(&settings));
                            let attached = index_attachment_revision.as_ref()
                                == Some(&(target.connection.clone(), target.session, revision));
                            let refresh_index_metadata = attached
                                && matches!(&change, column_change::Change::Index(_))
                                && session.allows(&worker_session);
                            let result = if attached {
                                match change {
                                    column_change::Change::Index(change) => runtime.block_on(index_change::apply(
                                        &worker_session, &session, &worker_runtime, &target, revision, change, safe,
                                    )),
                                    column_change::Change::Column(change) => runtime.block_on(column_change::apply(
                                        &worker_session, &session, &worker_runtime, &target, revision, change, safe,
                                    )),
                                }
                            } else {
                                Err("The connection profile changed. Reopen the table and review the action.".into())
                            };
                            // A failed index operation can reveal external DDL. Retry must
                            // read the current catalog instead of reusing the page's schema.
                            if result.is_ok() || refresh_index_metadata {
                                if let Ok(mut schemas) = worker_schemas.lock() {
                                    schemas.remove(&target.table);
                                }
                            }
                            if result.is_ok() {
                                grid_export_receipt = None;
                            }
                            let _ = reply.send(result);
                            continue;
                        }
                        HostJob::ReadStructure { generation, session, table } => {
                            let result = if session.allows(&worker_session) {
                                runtime.block_on(read_structure(
                                    &worker_session,
                                    &worker_schemas,
                                    &table,
                                    generation,
                                ))
                            } else {
                                Err("The SQL connection changed before this read started. Reopen the table and try again.".into())
                            };
                            let (structure, fk_actions) = match result {
                                Ok((structure, actions)) => (Ok(structure), actions),
                                Err(error) => (Err(error), None),
                            };
                            HostAnswer::Structure { generation, table, structure, fk_actions }
                        }
                        HostJob::RefreshNativeDashboardQuery(request) => {
                            let previous = worker_dashboard_store.latest_query_alert(&request).map(|run| run.0);
                            let result = runtime.block_on(query_dashboard::refresh(
                                &worker_drivers,
                                &worker_runtime, &worker_profiles, &worker_service,
                                &worker_workflows, &worker_dashboard_store, &request,
                            ));
                            if let Some(host) = monitor_host.as_ref() {
                                if let Some((_, status, alert)) = worker_dashboard_store.latest_query_alert(&request)
                                    .filter(|run| Some(&run.0) != previous.as_ref()) {
                                    runtime.block_on(host.observe_interactive(&request.board_id, &request.widget_id,
                                        &request.workflow_id, status, alert));
                                }
                            }
                            Deliver(AdapterDelivery::NativeDashboardQueryRefreshed { request, result })
                        }
                        #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
                        HostJob::RunNativeLegacyDashboardReport(job) => HostAnswer::NativeLegacyDashboardReportRan(
                            runtime.block_on(legacy_dashboard_report::run(job,&worker_data_dir,&worker_session,&worker_profiles))),
                        #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report", feature = "native-workflow-widget-run"))]
                        HostJob::RunNativeIntegerTable(packet) => HostAnswer::NativeIntegerTableRan(runtime.block_on(
                            legacy_dashboard_report::stock::run(packet, &worker_data_dir, &worker_session, &worker_profiles))),
                        HostJob::RefreshNativeDashboardSql { generation, id } => {
                            let bars = runtime.block_on(query_dashboard::refresh_saved_sql(
                                &worker_drivers,
                                &worker_runtime, &worker_profiles, &worker_service, &worker_workflows, &worker_dashboard_store, id,
                            ));
                            if let (Some(host), Ok(run)) = (monitor_host.as_ref(), &bars) {
                                runtime.block_on(host.observe_interactive(&run.board_id, &run.widget_id,
                                    &run.workflow_id, datazen::dashboard::domain::types::WidgetRunStatus::Ok, run.alert));
                            }
                            let alert_fired = bars.as_ref().is_ok_and(|result| result.alert.is_some_and(|(fired, _)| fired));
                            HostAnswer::WidgetBars { generation, id, bars: bars.map(|result| result.bars), alert_fired }
                        }
                        HostJob::WidgetBars { generation, id, session } => {
                            let bars = if session.allows(&worker_session) {
                                runtime.block_on(widget_bars(
                                    &worker_runtime,
                                    &worker_backend,
                                    &worker_profiles,
                                    &worker_session,
                                    &worker_workflows,
                                    &worker_dashboard_store,
                                    &session,
                                    id,
                                ))
                            } else {
                                Err("The SQL connection changed before the widget could run.".into())
                            };
                            HostAnswer::WidgetBars { generation, id, bars, alert_fired: false }
                        }
                        HostJob::InboundRefs { generation, table, session } => {
                            let refs = if session.allows(&worker_session) {
                                runtime.block_on(inbound_references(&worker_session, &table))
                            } else {
                                Err("The SQL connection changed before inbound references could be read.".into())
                            };
                            Deliver(AdapterDelivery::InboundRefsRead { generation, table, refs })
                        }
                        HostJob::CommitCells { generation, session, batch, review } => {
                            let count = if session.allows(&worker_session) {
                                runtime.block_on(commit_edits(
                                    &worker_runtime, &worker_profiles, &worker_session, &session, batch, review,
                                ))
                            } else {
                                Err("The SQL connection changed before the changes could be saved.".into())
                            };
                            Deliver(AdapterDelivery::CommitCount { generation, count })
                        }
                        HostJob::PreviewCells { nonce, session, batch } => {
                            let result = if session.allows(&worker_session) {
                                runtime.block_on(preview_edit_batch(
                                    &worker_profiles, &worker_session, &session, &batch,
                                ))
                            } else {
                                Err("The SQL connection changed before the changes could be previewed.".into())
                            };
                            Deliver(AdapterDelivery::CellPreviewRead { nonce, result })
                        }
                        HostJob::DeleteHistoryRow { request, id } => {
                            let result = runtime.block_on(worker_history.delete_query_history(&id)).map_err(|e| e.to_string());
                            Deliver(AdapterDelivery::HistoryRowDeleted { request, result })
                        }
                        HostJob::SaveHistorySql { export_id, body, destination } => {
                            let result = crate::jobs::save_history_sql(&destination, &body).map_err(|e| e.to_string());
                            Deliver(AdapterDelivery::HistorySqlSaved { export_id, result })
                        }
                        HostJob::SaveWorkflowCsv { export_id, table, destination } => {
                            let result = live_query_export::save_workflow_rows(
                                &table.columns, table.rows, &destination,
                            );
                            Deliver(AdapterDelivery::WorkflowCsvSaved { export_id, result })
                        }
                        HostJob::ReleaseNativeQueryResult { execution_id } => {
                            runtime.block_on(result_leases.release(&worker_runtime, &execution_id));
                            continue;
                        }
                        HostJob::CommitNativeQueryEdits(request) => {
                            let result_id = request.result_id;
                            let safe = worker_settings.lock().map_or(true, |settings| native_safe_mode(&settings));
                            let outcome = if safe {
                                datazen_ui_api::NativeQueryEditsOutcome {
                                    error: Some("Safe Mode is enabled.".into()),
                                    ..Default::default()
                                }
                            } else {
                                runtime.block_on(result_leases.commit(
                                    &worker_runtime, &worker_profiles, &worker_registry, &worker_session, request,
                                ))
                            };
                            Deliver(AdapterDelivery::NativeQueryEditsCommitted { result_id, outcome })
                        }
                        #[cfg(unix)]
                        HostJob::ProbeNativeTunnel { epoch, selection, host, port } => {
                            let data_dir = worker_data_dir.clone();
                            let answer_tx = answer_tx.clone();
                            runtime.spawn(async move {
                                let result = crate::live_tunnels::probe::run(&data_dir, selection, host, port).await;
                                let _ = answer_tx.send(Deliver(AdapterDelivery::NativeTunnelProbeFinished { epoch, result }));
                            });
                            continue;
                        }
                        HostJob::SaveNativeChart { owner, png, svg, destination } => {
                            let result = live_chart_export::save(&svg, png, &destination);
                            Deliver(AdapterDelivery::NativeChartSaved { owner, result })
                        }
                        HostJob::SavePublishedQueryArtifact { partial_confirmed, result_id, artifact_id, destination } => {
                            let result = runtime.block_on(worker_runtime.save_published_artifact(
                                crate::host_request_context(),
                                datazen::shared::id::ArtifactId::new(artifact_id),
                                destination,
                                partial_confirmed,
                            ))
                            .map(|receipt| (receipt.artifact_id.as_str().to_owned(), receipt.byte_length))
                            .map_err(|_| "The published result could not be exported.".to_owned());
                            Deliver(AdapterDelivery::PublishedQueryArtifactSaved { result_id, result })
                        }
                        HostJob::SaveNativeQueryExport { result_id, request, destination } => {
                            let edits = result_leases.edits(&request.source.execution_id);
                            let result = runtime.block_on(live_query_export::save(
                                &worker_runtime,
                                request,
                                edits,
                                &destination,
                            ));
                            Deliver(AdapterDelivery::NativeQueryExportSaved { result_id, result })
                        }
                        HostJob::ReadQueryHistory { generation, connection_id } => {
                            let database = worker_session.lock().ok().and_then(|session| {
                                (session.connection.as_deref() == Some(connection_id.as_str()))
                                    .then(|| session.database.clone())
                                    .flatten()
                            });
                            let result = runtime.block_on(crate::history::read_native_query_history(
                                &worker_history, &connection_id, database,
                            ));
                            Deliver(AdapterDelivery::QueryHistoryRead { generation, result })
                        }
                        HostJob::SearchToolbarQueryHistory { generation, request, owner } => {
                            #[cfg(target_os = "linux")]
                            let result = (|| {
                                use crate::history::toolbar_search::ToolbarHistorySearch;
                                use datazen_ui_api::ToolbarQueryHistorySearchError::{InvalidSearch, SessionChanged};
                                let request = request.ok_or(InvalidSearch)?;
                                let current_database = toolbar_history_session_database(
                                    &worker_session, &request.connection_id, owner.as_ref(),
                                )?;
                                // The database is only a filter on cached records. Do not
                                // hold a session guard across the read; verify ownership again.
                                let result = worker_query_history.toolbar_history_page(&ToolbarHistorySearch {
                                    connection_id: &request.connection_id,
                                    scope: request.scope,
                                    selected_database: request.selected_database.as_deref()
                                        .or(current_database.as_deref()),
                                    search: &request.search,
                                });
                                let after = toolbar_history_session_database(
                                    &worker_session, &request.connection_id, owner.as_ref(),
                                )?;
                                if request.selected_database.is_none() && after != current_database {
                                    return Err(SessionChanged);
                                }
                                result
                            })();
                            #[cfg(not(target_os = "linux"))]
                            let result = {
                                let _ = (request, owner);
                                Err(datazen_ui_api::ToolbarQueryHistorySearchError::Unavailable)
                            };
                            Deliver(AdapterDelivery::ToolbarQueryHistorySearched { generation, result })
                        }
                        HostJob::ReadToolbarFavorites { generation, owner, store } => {
                            #[cfg(target_os = "linux")]
                            let result = (|| {
                                use crate::favorites::toolbar_snapshot::ReadError;
                                use datazen_ui_api::ToolbarFavoritesError as Error;
                                let owner = owner.ok_or(Error::SessionChanged)?;
                                if toolbar_favorites_owner(&worker_session).as_ref() != Some(&owner) {
                                    return Err(Error::SessionChanged);
                                }
                                if !Arc::ptr_eq(&worker_favorites, &store) {
                                    return Err(Error::RootChanged);
                                }
                                // Only this worker opens the immutable configured store root.
                                // Its scanner checks the anchored node again before publishing.
                                let read = store.toolbar_snapshot(&owner.connection_id);
                                if toolbar_favorites_owner(&worker_session).as_ref() != Some(&owner) {
                                    return Err(Error::SessionChanged);
                                }
                                if !Arc::ptr_eq(&worker_favorites, &store) {
                                    return Err(Error::RootChanged);
                                }
                                let (root_instance, rows) = read.map_err(|error| match error {
                                    ReadError::Unavailable => Error::Unavailable,
                                    ReadError::Invalid => Error::Invalid,
                                    ReadError::Bounds => Error::Bounds,
                                    ReadError::Changed => Error::Changed,
                                    ReadError::RootChanged => Error::RootChanged,
                                })?;
                                Ok(datazen_ui_api::ToolbarFavoritesSnapshot {
                                    owner,
                                    root_instance,
                                    rows,
                                })
                            })();
                            #[cfg(not(target_os = "linux"))]
                            let result = {
                                let _ = (owner, store);
                                Err(datazen_ui_api::ToolbarFavoritesError::Unavailable)
                            };
                            Deliver(AdapterDelivery::ToolbarFavoritesRead { generation, result })
                        }
                        HostJob::ToolbarHistoryClear { owner, action } => {
                            let epoch = owner.epoch;
                            #[cfg(unix)]
                            let result = toolbar_history_clear.handle(
                                &worker_query_history, &worker_session, owner, action,
                            );
                            #[cfg(not(unix))]
                            let result = {
                                let _ = (owner, action);
                                Err(datazen_ui_api::toolbar_query_history_clear::ToolbarHistoryClearError::Unavailable)
                            };
                            Deliver(AdapterDelivery::ToolbarHistoryClear { epoch, result })
                        }
                        HostJob::ReadGlobalQueryHistory { epoch, request } => {
                            let result = runtime.block_on(crate::history::read_global_query_history(
                                &worker_history, request,
                            ));
                            Deliver(AdapterDelivery::GlobalQueryHistoryRead { epoch, result })
                        }
                        HostJob::ReadFileSchemaCatalog { epoch, side, choice, expected_file } => {
                            let result = runtime.block_on(live_transfer::schema_catalog(
                                &worker_service, &worker_registry, choice, expected_file.as_deref(),
                            ));
                            Deliver(AdapterDelivery::FileSchemaCatalogRead { epoch, side, result })
                        }
                        HostJob::ReadNamedFileTransferTable { epoch, side, choice, expected_identity } => {
                            let result = runtime.block_on(live_transfer::named_file_catalog(
                                &worker_service, &worker_registry, choice, &expected_identity,
                            ));
                            Deliver(AdapterDelivery::NativeTransferRead { epoch, side, result })
                        }
                        HostJob::ReadNativeTransfer { epoch, side, choice, allow_sql } => {
                            let result = runtime.block_on(live_transfer::catalog(&worker_service, &worker_registry, choice, allow_sql, side, live_sql_transfer::TargetScope::Database));
                            Deliver(AdapterDelivery::NativeTransferRead { epoch, side, result })
                        }
                        HostJob::ReviewNativeCsv { epoch, choice } => {
                            let result = csv_opened_identity(&worker_session, &choice).and_then(|identity| {
                                runtime.block_on(live_csv_import::review(&worker_service, choice, identity.as_deref()))
                            });
                            Deliver(AdapterDelivery::NativeCsvReviewed { epoch, result })
                        }
                        HostJob::AppendNativeCsv { epoch, review, write } => {
                            let result = csv_opened_identity(&worker_session, &review.choice).and_then(|identity| {
                                runtime.block_on(live_csv_import::append(&worker_service, review, write, identity.as_deref()))
                            });
                            Deliver(AdapterDelivery::NativeCsvAppended { epoch, result })
                        }
                        HostJob::PreviewNativeSync { epoch, request } => {
                            let result = runtime.block_on(live_sync::preview(&worker_service, &worker_registry, request));
                            Deliver(AdapterDelivery::NativeSyncPreviewed { epoch, result })
                        }
                        HostJob::CompareNativeSchema { epoch, request } => {
                            let result = runtime.block_on(live_transfer::compare_schema(&worker_service, &worker_registry, request));
                            Deliver(AdapterDelivery::NativeSchemaCompared { epoch, result })
                        }
                        HostJob::ReviewNativeTransfer { epoch, request } => {
                            let result = runtime.block_on(live_transfer::review(&worker_service, &worker_registry, request));
                            Deliver(AdapterDelivery::NativeTransferReviewed { epoch, result })
                        }
                        HostJob::ReadNativeMigrationHistory { epoch, operation } => {
                            let result = runtime.block_on(crate::history::migration_run_support::read_native_migration_history(&worker_history, operation));
                            Deliver(AdapterDelivery::NativeMigrationHistoryRead { epoch, operation, result })
                        }
                        HostJob::NativeMigrationProfiles { epoch, kind, request } => {
                            let result = runtime.block_on(live_migration_profiles::run(
                                &worker_data_dir, &worker_service, None, kind, request,
                            ));
                            Deliver(AdapterDelivery::NativeMigrationProfiles { epoch, kind, result })
                        }
                        HostJob::RecoverNativeSyncHistory { epoch, run } => {
                            let result = runtime.block_on(live_sync_recovery::prepare(
                                &worker_history, &worker_service, &worker_registry, &worker_data_dir, run, None,
                            ));
                            Deliver(AdapterDelivery::NativeSyncHistoryRecovered { epoch, result })
                        }
                        HostJob::RunNativeTransfer { epoch, request } => {
                            let result = runtime.block_on(live_transfer::run(&worker_service, &worker_registry, &worker_history, request));
                            Deliver(AdapterDelivery::NativeTransferFinished { epoch, result })
                        }
                        HostJob::ExplainQuery { generation, sql, stop, target, session } => {
                            let result = if session.allows(&worker_session) {
                                runtime.block_on(live_query_command::explain_query_observed(
                                    &worker_runtime, &worker_profiles, &worker_session, &sql,
                                    target.as_ref(), &stop,
                                    |terminal| {
                                        let answer = if terminal {
                                            Deliver(AdapterDelivery::QueryTerminal { generation })
                                        } else {
                                            Deliver(AdapterDelivery::QueryStopRejected { generation })
                                        };
                                        let _ = answer_tx.send(answer);
                                    },
                                ))
                            } else {
                                Err("The SQL connection changed before the query plan started.".into())
                            };
                            HostAnswer::QueryExplained { generation, result }
                        }
                        HostJob::RunQuery { generation, session, sql, history_sql, stop, script, scope, configured_limit } => {
                            let target = scope.as_ref().map(|query| &query.target);
                            use std::sync::atomic::Ordering;
                            let auto_commit = worker_settings.lock().ok()
                                .and_then(|settings| settings.get("autoCommit").and_then(serde_json::Value::as_bool))
                                .unwrap_or(true);
                            let error = if stop.load(Ordering::Acquire) {
                                Some("The query was cancelled before execution.")
                            } else if !session.allows(&worker_session) || scope.as_ref().is_some_and(|query| {
                                !worker_session.lock().is_ok_and(|live| query.allows(&live))
                            }) {
                                Some("The selected query session is no longer current.")
                            } else {
                                None
                            };
                            if let Some(error) = error {
                                // A job refused before submission has no live execution
                                // to settle. A pending close can finish for this exact
                                // generation without a synthetic execution receipt.
                                if answer_tx.send(Deliver(AdapterDelivery::QueryTerminal { generation })).is_err() {
                                    break;
                                }
                                let answer = if script {
                                    HostAnswer::QueryScriptPages { generation, pages: Err(error.into()) }
                                } else {
                                    HostAnswer::QueryPage {
                                        generation, page: Err(error.into()), execution_stats: None, artifact: None, published: None, native_block_reason: None,
                                    }
                                };
                                if answer_tx.send(answer).is_err() { break; }
                                // An unsubmitted query has no execution history or artifact.
                                continue;
                            }
                            let started = std::time::Instant::now();
                            let mut host_read_only_refused = false;
                            let mut published = None;
                            let block_owner = scope.as_ref().filter(|_| !script).and_then(ScopedQuery::block_reason);
                            let output = runtime.block_on(async {
                                let editor = scope.as_ref().and_then(|query| Some((query.editor_tab?, query)));
                                let pin = if let Some((tab, query)) = editor {
                                    worker_transactions.for_query(
                                        &worker_runtime, tab, query.session_generation, &query.target, &sql, auto_commit,
                                    ).await?
                                } else {
                                    None
                                };
                                let output = run_query_observed(
                                    &worker_runtime,
                                    &worker_profiles,
                                    &worker_session,
                                    &sql,
                                    script,
                                    target,
                                    configured_limit,
                                    pin.as_ref().map(|pin| &pin.handle),
                                    None,
                                    &stop,
                                    Some(live_query_command::QueryReadOnlyObservation {
                                        backend: &worker_backend,
                                        owned: block_owner.is_some(),
                                        refused: &mut host_read_only_refused,
                                    }),
                                    Some(&mut published),
                                    |terminal| {
                                        let answer = if terminal {
                                            Deliver(AdapterDelivery::QueryTerminal { generation })
                                        } else {
                                            Deliver(AdapterDelivery::QueryStopRejected { generation })
                                        };
                                        let _ = answer_tx.send(answer);
                                    },
                                ).await;
                                if let Some(((tab, _), pin)) = editor.zip(pin.as_ref()) {
                                    worker_transactions
                                        .after_query(&worker_runtime, tab, pin, &sql, output.is_ok())
                                        .await;
                                }
                                output
                            });
                            // N9: the executed statement lands in the history
                            // — success and failure alike, with its own
                            // timing. A failed history write never costs the
                            // query its answer (the use case logs it).
                            let (connection, database) = {
                                let session =
                                    worker_session.lock().expect("the live session lock");
                                if let Some(target) = target {
                                    (target.connection_id.clone(), target.database.clone())
                                } else {
                                    (
                                        session.connection.clone().unwrap_or_default(),
                                        session.database.clone().unwrap_or_default(),
                                    )
                                }
                            };
                            let elapsed_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
                            let (pages, mut artifact) = match output {
                                Ok((pages, artifact)) => (Ok(pages), artifact),
                                Err(error) => (Err(error), None),
                            };
                            let mut writable_keys = Vec::new();
                            if let Some(write) = artifact.as_mut().and_then(|artifact| artifact.write.take()) {
                                if let Some(owner) = current {
                                    writable_keys.clone_from(&write.keys);
                                    result_leases.remember(owner, write);
                                } else {
                                    runtime.block_on(live_query_command::close_result_session(
                                        &worker_runtime, write.binding.handle,
                                    ));
                                }
                            }
                            let execution_stats = if script {
                                None
                            } else {
                                pages.as_ref().ok().and_then(|pages| pages.first()).map(|result| {
                                    QueryExecutionStats {
                                        affected_rows: result.affected_rows,
                                        elapsed_ms,
                                        truncated_to: result.truncated_to,
                                        native_chart_ready: artifact.is_some()
                                            && result.truncated_to.is_none()
                                            && result.chartable_values,
                                    }
                                })
                            };
                            runtime.block_on(worker_history.add_query_history(
                                datazen::history::QueryHistoryEntry {
                                    id: uuid::Uuid::new_v4().to_string(),
                                    connection_id: connection,
                                    database,
                                    schema: None,
                                    sql: history_sql.unwrap_or_else(|| sql.clone()),
                                    executed_at: chrono::Utc::now(),
                                    execution_time_ms: elapsed_ms,
                                    rows_affected: execution_stats.and_then(|stats| stats.affected_rows),
                                    success: pages.is_ok(),
                                    error_message: pages.as_ref().err().cloned(),
                                },
                            ));
                            if script {
                                HostAnswer::QueryScriptPages {
                                    generation,
                                    pages: pages.map(|pages| pages.into_iter().enumerate().map(|(index, result)| {
                                        let artifact = artifact.as_ref()
                                            .filter(|_| result.truncated_to.is_none() && result.page.page.total_rows > 0)
                                            .map(|artifact| NativeQueryArtifact {
                                                execution_id: artifact.execution_id.clone(),
                                                artifact_id: artifact.artifact_id.clone(),
                                                statement_index: index as u32,
                                                columns: result.page.page.columns.clone(),
                                                row_count: result.page.page.total_rows,
                                                writable_keys: Vec::new(),
                                            });
                                        if let Some((source, sql)) = artifact.as_ref().zip(result.observed_sql.as_deref()) {
                                            worker_query_dashboard.remember(source, sql);
                                        }
                                        NativeQueryScriptPage { page: result.page, artifact, published: published.clone() }
                                    }).collect()),
                                }
                            } else {
                                let page = first_query_page(pages);
                                // A display cap can leave one additional probe row
                                // in an otherwise complete retained artifact.
                                let fully_displayed = execution_stats
                                    .is_none_or(|stats| stats.truncated_to.is_none());
                                let dashboard_eligible = artifact.as_ref().is_some_and(|artifact| artifact.dashboard_eligible);
                                let artifact = artifact.filter(|_| fully_displayed).zip(page.as_ref().ok())
                                    .filter(|(_, result)| !result.page.columns.is_empty())
                                    .map(|(artifact, result)| NativeQueryArtifact {
                                        execution_id: artifact.execution_id,
                                        artifact_id: artifact.artifact_id,
                                        statement_index: 0,
                                        columns: result.page.columns.clone(),
                                        row_count: result.page.total_rows,
                                        writable_keys,
                                    });
                                if let Some(source) = artifact.as_ref().filter(|source| dashboard_eligible && source.row_count > 0) {
                                    worker_query_dashboard.remember(source, &sql);
                                }
                                let native_block_reason = block_owner.filter(|reason| {
                                    host_read_only_refused && page.is_err()
                                        && !stop.load(Ordering::Acquire)
                                        && session.allows(&worker_session)
                                        && worker_session.lock().is_ok_and(|live| {
                                            query_block_owner_matches(&live, reason)
                                        })
                                });
                                HostAnswer::QueryPage { generation, page, execution_stats, artifact, published, native_block_reason }
                            }
                        }
                    };
                    let attached_generation = worker_session.lock().ok()
                        .filter(|live| live.is_open()).map(|live| live.generation);
                    runtime.block_on(worker_transactions.prune(&worker_runtime, attached_generation));
                    if answer_tx.send(answer).is_err() {
                        break;
                    }
                }
                runtime.block_on(retained.shutdown(&worker_session));
                runtime.block_on(worker_transactions.prune(&worker_runtime, None));
                runtime.block_on(worker_native_mcp_clients.disconnect_all());
                if let Some(engine) = monitor_engine { engine.stop(); }
            })
            .expect("the live job worker starts");
        Self {
            editor_transactions,
            #[cfg(target_os = "linux")]
            startup_diagnostics: None,
            #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
            general_locale_worker: None,
            #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
            general_locale_request: None,
            folders: None,
            connection_share_export: Default::default(),
            connection_share_import: Default::default(),
            mcp_listener: None,
            approvals: Default::default(),
            profile_archive: Default::default(),
            rename_repository: file_repository,
            dashboard_sql_add_draft: None,
            basic_dashboard_sql_preflight: None,
            edit_review: None,
            rename_review: None,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            language_pack_install: Default::default(),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            active_custom_language,
            drivers,
            query_stops: Default::default(),
            #[cfg(test)]
            _fixture_worker: fixture_worker::Guard::new(_worker, &job_tx),
            jobs: Mutex::new(job_tx),
            #[cfg(unix)]
            query_retention_reply: None,
            #[cfg(target_os = "linux")]
            combined_retention_reply: None,
            saved_delete_supported,
            connected_delete_closing: false,
            connected_delete_owner,
            saved_delete_reply: None,
            #[cfg(unix)]
            saved_object_filter_reply: None,
            #[cfg(unix)]
            legacy_snippet_reply: None,
            sql_close: None,
            answers: Mutex::new(answer_rx),
            #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
            legacy_report_generation: 0,
            #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
            legacy_report_pending: false,
            #[cfg(all(
                target_os = "linux",
                feature = "native-legacy-dashboard-report",
                feature = "native-workflow-widget-run"
            ))]
            integer_table_reply: (false, None, None),
            structure_fk_sidecars: std::collections::HashMap::new(),
            service,
            session,
            runtime,
            backend,
            fk_prediction: Mutex::new(fk_prediction),
            settings_document,
            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
            time_display,
            #[cfg(feature = "native-sql-formatter")]
            native_sql_formatter,
            #[cfg(feature = "native-sql-formatter")]
            workflow_format,
            #[cfg(all(
                feature = "native-query-regex",
                target_os = "linux",
                target_arch = "x86_64",
                target_pointer_width = "64"
            ))]
            native_regex: live_regex::Supervisor::new("query-find-supervisor"),
            #[cfg(all(
                feature = "native-query-regex",
                target_os = "linux",
                target_arch = "x86_64",
                target_pointer_width = "64"
            ))]
            regex_marks: None,
            history,
            schemas,
            sync_runtime,
            registry: adapter_registry,
            host_jobs: jobs,
            data_dir: adapter_data_dir,
            wapp_review: Default::default(),
            wapp_listing: Default::default(),
            wapp_action: Default::default(),
            tunnels: crate::live_tunnels::NativeTunnelFile::new(data_dir),
            workflows,
            workflow_edit_store: workflow_store,
            ai_profiles: crate::ai_profiles::NativeAiProfileStore::new(data_dir),
            ai_memories: crate::ai_memory::NativeAiMemoryStore::new(data_dir),
            native_mcp_clients,
            native_ai_chat: None,
            workflow_history,
            snippets,
            favorites,
            import_stash,
            import_next_handle: std::sync::atomic::AtomicU64::new(1),
            report_monitor,
            dashboard_store,
            #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
            dashboard_manual_report: None,
            #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
            dashboard_captured_report: None,
            #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
            dashboard_pending_query: None,
            #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
            legacy_title_generation: 0,
            dashboard_widget_title: None,
            #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
            workflow_widget_ui_pending: None,
            #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
            workflow_widget_ui_qualified: None,
            #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
            workflow_widget_physical,
            query_dashboard,
            profiles,
        }
    }

    /// The live session, for the hosts that follow (N4 reads, N5 commits).
    pub(crate) fn session(&self) -> &Arc<Mutex<LiveSession>> {
        &self.session
    }

    /// Copy one table's rows from one connection to another (N12): the
    /// source read goes through the read use case, the target writes go
    /// through the shared insert builder and the execution use case — no
    /// host-side SQL of its own. The target table must already exist (the
    /// same contract the desktop's sync asks the user to confirm).
    pub async fn sync_table(
        &self,
        runtime: &Arc<RuntimeConnectionUseCases>,
        source_connection: &str,
        table: &str,
        target_connection: &str,
    ) -> Result<u64, String> {
        let source_config = self.plain_config(source_connection)?;
        let target_config = self.plain_config(target_connection)?;
        let source_driver = self
            .registry
            .get(&source_config.database_type)
            .await
            .ok_or_else(|| format!("no driver for '{}'", source_config.database_type))?;
        let target_driver = self
            .registry
            .get(&target_config.database_type)
            .await
            .ok_or_else(|| format!("no driver for '{}'", target_config.database_type))?;

        // The source read: one session, the read use case over it.
        let source_session = Arc::new(Mutex::new(LiveSession {
            driver: Some(Arc::clone(&source_driver)),
            handle: Some(
                source_driver
                    .connect(&source_config)
                    .await
                    .map_err(|error| error.to_string())?,
            ),
            database: source_config.database.clone(),
            connection: Some(source_connection.to_owned()),
            read_only: source_config.read_only,
            ..Default::default()
        }));
        let runner = SessionRunner {
            pinned: None,
            session: Arc::clone(&source_session),
            inline: None,
        };
        let context = crate::host_request_context().clone();
        let binding = TargetBinding {
            target: ExecutionTarget::new(
                ConnectionId::new(source_connection.to_owned()),
                datazen::connection::domain::NamespaceTarget::new(
                    source_config.database.clone(),
                    None,
                    None,
                    Vec::new(),
                ),
            ),
            revision: Counter::new(1),
            manual_handle: None,
        };
        let mut landed = 0u64;
        let mut page = 0u32;
        loop {
            let request = TableReadRequest {
                manual_handle: None,
                context: RowChangeTableContext {
                    connection_id: source_connection.to_owned(),
                    db_session_id: "datazen-native".into(),
                    driver_type: source_driver.driver_type(),
                    database: source_config.database.clone(),
                    schema: None,
                    table: table.to_owned(),
                },
                page,
                page_size: 500,
                filters: None,
                sorts: None,
                skip_count: None,
                filter_logic: None,
                raw_where: None,
                count_strategy: None,
                default_order_columns: None,
                after_key: None,
                require_keyset: None,
                cursor_depth: None,
            };
            let read = read_table_page(
                source_driver.as_ref(),
                request,
                Counter::new(1),
                context.clone(),
                &runner,
            )
            .await
            .map_err(|error| error.to_string())?;
            if read.rows.is_empty() {
                break;
            }
            let column_names: Vec<String> = read
                .columns
                .iter()
                .map(|column| column.name.clone())
                .collect();
            let target_binding = TargetBinding {
                target: ExecutionTarget::new(
                    ConnectionId::new(target_connection.to_owned()),
                    datazen::connection::domain::NamespaceTarget::new(
                        target_config.database.clone(),
                        None,
                        None,
                        Vec::new(),
                    ),
                ),
                revision: Counter::new(1),
                manual_handle: None,
            };
            let dialect = datazen_driver_api::LegacySqlDialect::new(target_driver.as_ref());
            for row in &read.rows {
                let cells: Vec<(&str, Option<Cell>)> = column_names
                    .iter()
                    .zip(row.iter())
                    .map(|(name, cell)| (name.as_str(), cell.clone()))
                    .collect();
                let statement = datazen_driver_api::sql_builder::build_insert_statement(
                    &dialect,
                    target_driver.max_bound_parameters(),
                    table,
                    &cells,
                )
                .map_err(|error| error.to_string())?;
                let token = runtime
                    .issue_submission_token(
                        &context,
                        datazen::execution::IdempotentOperation::ExecuteAtTarget,
                        None,
                    )
                    .await
                    .map_err(|error| error.to_string())?;
                let receipt = runtime
                    .execute_at_target(
                        &context,
                        datazen::execution::application::requests::ExecuteAtTargetRequest {
                            target: target_binding.target.clone(),
                            expected_config_revision: Counter::new(1),
                            call: datazen::execution::application::requests::CommandCall {
                                command: "execute".into(),
                                input: serde_json::json!({
                                    "sql": statement.sql,
                                    "boundParameters": statement.parameters,
                                }),
                            },
                            idempotency_key: token.idempotency_key,
                        },
                    )
                    .await
                    .map_err(|error| error.to_string())?;
                let view = loop {
                    let view = runtime
                        .get_execution(&context, receipt.execution_id.clone())
                        .await
                        .map_err(|error| error.to_string())?;
                    if view.state.is_terminal() {
                        break view;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(2)).await;
                };
                if view.state != datazen::execution::ExecutionState::Succeeded {
                    return Err(match view.error_code {
                        Some(code) => format!("the insert failed: {code:?}"),
                        None => "the insert failed".to_string(),
                    });
                }
                landed += 1;
            }
            if read.rows.len() < 500 {
                break;
            }
            page += 1;
        }
        Ok(landed)
    }

    /// Compare one table's schema between two connections (N12): the schema
    /// diff use case over both endpoints, in its raw-comparison form (the
    /// cross-dialect adapters are not assembled in this host; sqlite-to-sqlite
    /// needs none). The missing-on-target columns are the sync's ADD list.
    pub async fn compare_table(
        &self,
        source_connection: &str,
        source_table: &str,
        target_connection: &str,
        target_table: &str,
    ) -> Result<datazen::migration::schema_diff::api::TableSchemaComparison, String> {
        let source_config = self.plain_config(source_connection)?;
        let target_config = self.plain_config(target_connection)?;
        let source_driver = self
            .registry
            .get(&source_config.database_type)
            .await
            .ok_or_else(|| format!("no driver for '{}'", source_config.database_type))?;
        let target_driver = self
            .registry
            .get(&target_config.database_type)
            .await
            .ok_or_else(|| format!("no driver for '{}'", target_config.database_type))?;
        let source = datazen::migration::schema_diff::api::SchemaDiffEndpoint {
            driver: source_driver.clone(),
            handle: source_driver
                .connect(&source_config)
                .await
                .map_err(|error| error.to_string())?,
            config: source_config,
        };
        let target = datazen::migration::schema_diff::api::SchemaDiffEndpoint {
            driver: target_driver.clone(),
            handle: target_driver
                .connect(&target_config)
                .await
                .map_err(|error| error.to_string())?,
            config: target_config,
        };
        let comparison = datazen::migration::schema_diff::api::compare_table_schemas(
            &source,
            &target,
            source_table,
            target_table,
            None,
            None,
            &NoAdapters,
            &NoPreview,
        )
        .await
        .map_err(|error| error.to_string())?;
        Ok(comparison)
    }

    /// The connection's plaintext config from the file store.
    fn plain_config(
        &self,
        connection: &str,
    ) -> Result<datazen_driver_api::ConnectionConfig, String> {
        let scope = crate::host_connection_scope();
        let config = futures_executor::block_on(self.service.get(&scope, connection))
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("no connection '{connection}' in the store"))?;
        crate::live_tunnels::require_direct_native_connection(&config)?;
        Ok(config)
    }

    /// The table's schema from the worker-maintained cache (E3): the jobs
    /// own the reads — every structure job and page read warms it — and a
    /// miss is an honest sentence. The synchronous fetch that used to live
    /// here went away with the sync session: a remote schema read is
    /// unbounded IO and never the frame loop's to wait for.
    fn cached(&self, table: &str) -> Result<datazen_driver_api::TableSchema, String> {
        self.schemas
            .lock()
            .expect("the schema lock")
            .get(table)
            .cloned()
            .ok_or_else(|| {
                format!(
                    "the structure of '{table}' is not loaded — open the table and the job reads it"
                )
            })
    }
}

/// Open a connection and read its catalog: resolve the driver through the
/// registry, connect with the store's plaintext config, read databases and
/// tables through the driver's catalog contract, and keep the session for
/// the reads and commits that follow. The schema layer follows the
/// registry's own rule (metadata's derivation): the driver's schema names
/// when it has them, else one node named for the database — sqlite has no
/// schema level, so its tables sit under one.
async fn open_connection(
    table_runtime: Option<&Arc<RuntimeConnectionUseCases>>,
    service: &ConnectionService,
    data_dir: &Path,
    registry: &DriverRegistry,
    session: &Arc<Mutex<LiveSession>>,
    schemas: &Arc<Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>>,
    retained: &mut retained_kv::Sessions,
    id: &str,
    generation: u32,
) -> Result<Catalog, String> {
    let scope = crate::host_connection_scope();
    let loaded = service.get(&scope, id).await;
    let mut config = match loaded {
        Ok(Some(config)) => config,
        other => {
            retained.invalidate(session, id).await?;
            return Err(other
                .err()
                .map(|e| e.to_string())
                .unwrap_or_else(|| format!("no connection '{id}' in the store")));
        }
    };
    if let Some(database) = config.database.as_deref().and_then(|configured| {
        let live = session.lock().ok()?;
        native_drop::reconnect_database(&live, id, configured)
    }) {
        config.database = Some(database);
    }
    open_connection_config(
        table_runtime,
        data_dir,
        registry,
        session,
        schemas,
        retained,
        id,
        generation,
        config,
    )
    .await
}

async fn open_connection_config(
    table_runtime: Option<&Arc<RuntimeConnectionUseCases>>,
    data_dir: &Path,
    registry: &DriverRegistry,
    session: &Arc<Mutex<LiveSession>>,
    schemas: &Arc<Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>>,
    retained: &mut retained_kv::Sessions,
    id: &str,
    generation: u32,
    config: datazen_driver_api::ConnectionConfig,
) -> Result<Catalog, String> {
    let kv_config = retained_kv::fingerprint(&config)?;
    if retained.prepare(session, id, generation, kv_config).await? {
        schemas
            .lock()
            .map_err(|_| "the schema cache is unavailable")?
            .clear();
        return Ok(Catalog {
            databases: Vec::new(),
        });
    }
    let object_filter = datazen_ui_api::native_saved_object_filter::BoundedPrefs::new(
        datazen_ui_api::object_filter_from_options(config.options.as_ref()),
    );
    let driver = registry
        .get(&config.database_type)
        .await
        .ok_or_else(|| format!("no driver for '{}'", config.database_type))?;
    let kv_route = datazen_driver_api::driver_is_key_value(&config.database_type)
        .then(|| native_kv::configured_route(&config))
        .transpose()?;
    let (effective, tunnel) =
        crate::live_tunnels::route::open(data_dir, config.clone(), driver.as_ref()).await?;
    let handle = driver.connect(&effective).await.map_err(|error| {
        if tunnel.is_some() {
            "The database connection through the tunnel failed.".into()
        } else {
            error.to_string()
        }
    })?;
    if let Some(route) = kv_route {
        let databases = route.databases(driver.as_ref(), &handle).await;
        let mut kv_state = native_kv::KvSessionState::new(route.database, databases, route.cluster);
        kv_state.typed_create_standalone = route.standalone;
        kv_state.string_search_standalone = route.standalone;
        if let Some(runtime) = table_runtime {
            live_table_transaction::retire(runtime, session).await;
        }
        retained
            .install(
                session,
                LiveSession {
                    _tunnel: tunnel,
                    kv_config,
                    generation,
                    kv_epoch: Some(generation),
                    kv_state,
                    driver: Some(driver),
                    handle: Some(handle),
                    database: Some(route.catalog_name()),
                    connection: Some(id.to_owned()),
                    read_only: config.read_only,
                    object_filter,
                    ..Default::default()
                },
            )
            .await?;
        schemas
            .lock()
            .map_err(|_| "the schema cache is unavailable")?
            .clear();
        // Key discovery runs lazily outside the SQL catalog.
        return Ok(Catalog {
            databases: Vec::new(),
        });
    }
    let catalog_error = |error: datazen_driver_api::DriverError| {
        if tunnel.is_some() {
            "The database catalog could not be loaded through the tunnel.".into()
        } else {
            error.to_string()
        }
    };
    let databases = match driver.get_databases(&handle).await {
        Ok(databases) => databases,
        Err(error) => {
            let _ = driver.disconnect(handle).await;
            return Err(catalog_error(error));
        }
    };

    let mut nodes = Vec::new();
    let mut table_targets = LiveTableTargets::default();
    for database in &databases {
        let tables = match driver.get_tables(&handle, database, None).await {
            Ok(tables) => tables,
            Err(error) => {
                let _ = driver.disconnect(handle).await;
                return Err(catalog_error(error));
            }
        };
        for table in &tables {
            table_targets.remember(database, table);
        }
        let mut schemas: Vec<String> = driver
            .get_schemas(&handle, database)
            .await
            .ok()
            .flatten()
            .unwrap_or_else(|| {
                let mut names: Vec<String> = tables
                    .iter()
                    .filter_map(|table| table.schema.clone())
                    .collect();
                names.sort();
                names.dedup();
                names
            });
        if schemas.is_empty() {
            schemas.push(database.clone());
        }
        let single = schemas.len() == 1;
        let schema_nodes = schemas
            .into_iter()
            .map(|schema| {
                let mut node = SchemaNode {
                    name: schema,
                    tables: Vec::new(),
                    views: Vec::new(),
                };
                for table in tables.iter().filter(|table| {
                    !table.name.is_empty()
                        && table
                            .schema
                            .as_ref()
                            .map_or(single, |name| *name == node.name)
                }) {
                    let names = match table.table_type {
                        TableType::View | TableType::MaterializedView => &mut node.views,
                        TableType::Table | TableType::SystemTable => &mut node.tables,
                    };
                    names.push(table.name.clone());
                    table_targets.remember_export_relation(database, &node.name, table);
                }
                node
            })
            .collect();
        nodes.push(DatabaseNode {
            name: database.clone(),
            schemas: schema_nodes,
        });
    }

    // A new session invalidates the old one's cached schemas.
    schemas.lock().expect("the schema lock").clear();
    // The session is the adapter's for the reads and commits that follow:
    // swap it in whole, replacing any earlier one.
    let database = config
        .database
        .as_ref()
        .filter(|name| databases.contains(name))
        .cloned()
        .or_else(|| databases.first().cloned());
    let dashboard_save_database_verified = dashboard_save_namespace_is_verified(
        config.database.as_deref(),
        database.as_deref(),
        &databases,
    );
    let workspace_sql_file_services = if !config.read_only
        && live_restore::restore_capability(registry, &config.database_type)
            .await
            .is_some()
    {
        databases
            .iter()
            .filter_map(|database| {
                let mut target = config.clone();
                target.database = Some(database.clone());
                target.schema = datazen::services::schema_scope::metadata_schema(
                    driver.as_ref(),
                    None,
                    None,
                    target.schema.as_deref(),
                );
                let identity = datazen::services::migration_endpoint::checked_identify(
                    &target,
                    driver.as_ref(),
                )
                .ok()?;
                Some((database.clone(), identity.service_key))
            })
            .collect()
    } else {
        Default::default()
    };
    #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
    let retained_report_source = match database.as_deref() {
        Some(namespace) if config.read_only && driver.supports_retained_report() => driver
            .retain_report_source(&handle, namespace)
            .await
            .ok()
            .map(Arc::from),
        _ => None,
    };
    let opened_file_identity = if local_db::supports(&config.database_type) {
        local_db::backup::source_identity(driver.as_ref(), &handle, local_db::CATALOG)
            .await
            .ok()
    } else {
        None
    };
    let query_databases = if config
        .database
        .as_deref()
        .is_none_or(|name| name.trim().is_empty())
        && databases.len() > 1
        && driver
            .schema_object_sql()
            .is_some_and(|provider| provider.supports_cross_database_objects())
    {
        database
            .as_ref()
            .map(|current| datazen_ui_api::QueryDatabaseContext {
                current: datazen_ui_api::NativeQueryDatabase {
                    connection_id: id.to_owned(),
                    database: current.clone(),
                },
                // These are the same database names whose live catalog calls
                // succeeded above, not names inferred from user input.
                choices: databases.clone(),
            })
    } else {
        None
    };
    if let Some(runtime) = table_runtime {
        live_table_transaction::retire(runtime, session).await;
    }
    retained
        .install(
            session,
            LiveSession {
                _tunnel: tunnel,
                generation,
                driver: Some(driver),
                handle: Some(handle),
                database,
                dashboard_save_database_verified,
                workspace_sql_file_services,
                dashboard_databases: databases,
                opened_file_identity,
                #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
                retained_report_source,
                query_databases,
                table_targets,
                connection: Some(id.to_owned()),
                read_only: config.read_only,
                object_filter,
                ..Default::default()
            },
        )
        .await?;
    Ok(Catalog { databases: nodes })
}

#[cfg(unix)]
fn object_filter_session(
    live: &LiveSession,
) -> Option<datazen_ui_api::native_saved_object_filter::Session> {
    Some(datazen_ui_api::native_saved_object_filter::Session {
        connection_id: live.connection.clone()?,
        generation: live.generation,
    })
}

fn file_close_owner(live: &LiveSession) -> Option<datazen_ui_api::native_sql_close::Owner> {
    if !local_db::supports(&live.driver.as_ref()?.driver_type()) {
        return None;
    }
    saved_sql_close_owner(live)
}

fn saved_sql_close_owner(live: &LiveSession) -> Option<datazen_ui_api::native_sql_close::Owner> {
    let owner = QueuedSqlAdmission::snapshot(live)?;
    let connection_id = owner.connection.clone();
    let session_generation = owner.generation;
    let host_token = QueuedSqlAdmission::ExactSql(Some(owner))
        .attachment_digest(b"datazen-native-sql-close-v1")?;
    Some(datazen_ui_api::native_sql_close::Owner {
        connection_id,
        session_generation,
        host_token,
    })
}

/// This runs on the owning worker's FIFO, after earlier admitted work and
/// before any later job can obtain the main attachment.
async fn close_owned_sql(
    live: &Mutex<LiveSession>,
    schemas: &Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>,
    owner: &datazen_ui_api::native_sql_close::Owner,
) -> datazen_ui_api::native_sql_close::Outcome {
    use datazen_ui_api::native_sql_close::Outcome;

    let (driver, handle, _tunnel) = {
        let Ok(mut session) = live.lock() else {
            return Outcome::Unavailable;
        };
        if saved_sql_close_owner(&session).as_ref() != Some(owner) {
            return Outcome::Stale;
        }
        let previous = std::mem::take(&mut *session);
        let (Some(driver), Some(handle)) = (previous.driver, previous.handle) else {
            return Outcome::DetachedCleanupUnconfirmed;
        };
        (driver, handle, previous._tunnel)
    };
    let cleared = schemas.lock().is_ok_and(|mut cache| {
        cache.clear();
        true
    });
    if driver.disconnect(handle).await.is_ok() && cleared {
        Outcome::Closed
    } else {
        Outcome::DetachedCleanupUnconfirmed
    }
}

/// Runs after the profile write, on the same FIFO as opens and live requests.
async fn retire_edited_connection(
    live: &Arc<Mutex<LiveSession>>,
    schemas: &Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>,
    retained: &mut retained_kv::Sessions,
    id: &str,
) -> bool {
    let was_foreground = live
        .lock()
        .is_ok_and(|session| session.connection.as_deref() == Some(id));
    if retained.invalidate(live, id).await.is_err() {
        tracing::warn!("Could not retire the saved {} connection", "key-value");
    }
    let previous = live.lock().ok().and_then(|mut session| {
        (session.connection.as_deref() == Some(id)).then(|| std::mem::take(&mut *session))
    });
    if let Some(previous) = previous {
        if let (Some(driver), Some(handle)) = (previous.driver, previous.handle) {
            if driver.disconnect(handle).await.is_err() {
                tracing::warn!("Could not close a retired connection");
            }
        }
    }
    if was_foreground {
        if let Ok(mut schemas) = schemas.lock() {
            schemas.clear();
        }
    }
    was_foreground
}

/// The schema-diff adapter host in its raw form (N12): no cross-dialect
/// adapters are assembled, so the comparison falls back to the raw snapshot
/// diff — exactly the sqlite-to-sqlite case, which needs none.
struct NoAdapters;

impl datazen::migration::schema_diff::api::SchemaDiffAdapterHost for NoAdapters {
    fn resolve_plan_pair(
        &self,
        source_type: &str,
        target_type: &str,
    ) -> Result<datazen::migration::schema_diff::api::PlanSyncAdapters, String> {
        Err(format!(
            "no cross-dialect plan adapters in the native host: {source_type} -> {target_type}"
        ))
    }

    fn comparison_adapters(
        &self,
        _source_type: &str,
        _target_type: &str,
    ) -> Option<datazen::migration::schema_diff::api::ComparisonSyncAdapters> {
        None
    }
}

/// The preview host's raw form: no full-type reads, no DDL previews — the
/// raw comparison path never asks.
struct NoPreview;

#[async_trait::async_trait]
impl datazen::migration::schema_diff::api::ComparisonPreviewHost for NoPreview {
    async fn full_column_types(
        &self,
        _adapter: &dyn datazen_driver_api::sync::SyncSourceAdapter,
        _driver: &dyn DatabaseDriver,
        _handle: &ConnectionHandle,
        _table: &str,
    ) -> Option<std::collections::HashMap<String, String>> {
        None
    }

    fn create_table_ddl(
        &self,
        _ir_table: &datazen_driver_api::sync::IRTable,
        _target: &dyn datazen_driver_api::sync::SyncTargetAdapter,
    ) -> String {
        String::new()
    }
}

/// Prefer the already-resolved inline handle for an ordinary typed read.
/// The legacy driver command still uses the runtime artifact shape.
struct SessionRunner<'a> {
    session: Arc<Mutex<LiveSession>>,
    pinned: Option<(Arc<dyn DatabaseDriver>, ConnectionHandle)>,
    inline: Option<(&'a dyn DatabaseDriver, &'a ConnectionHandle)>,
}

#[async_trait::async_trait]
impl TargetCommandRunner for SessionRunner<'_> {
    fn inline_table_session(&self) -> Option<(&dyn DatabaseDriver, &ConnectionHandle)> {
        self.inline
    }

    async fn run(
        &self,
        _context: &RequestContext,
        _binding: &TargetBinding,
        command: &str,
        input: serde_json::Value,
    ) -> Result<Vec<serde_json::Value>, ApiError> {
        let (driver, handle) = if let Some(binding) = &self.pinned {
            binding.clone()
        } else {
            let session = self.session.lock().map_err(|_| session_closed())?;
            (
                session.driver.clone().ok_or_else(session_closed)?,
                session.handle.clone().ok_or_else(session_closed)?,
            )
        };
        let result = driver
            .execute_command(&handle, command, input)
            .await
            .map_err(|error| ApiError::new(ApiErrorCode::ServiceUnavailable, error.to_string()))?;
        Ok(vec![serde_json::json!({
            "kind": "commandResult",
            "data": result.data,
        })])
    }
}

fn session_closed() -> ApiError {
    ApiError::new(
        ApiErrorCode::ServiceUnavailable,
        "the live session is not open".to_string(),
    )
}

/// Fresh preview only for the current ordinary file-backed table.
#[allow(clippy::too_many_arguments)]
async fn preview_live_table(
    session: &Arc<Mutex<LiveSession>>,
    table: &str,
    page: u32,
    page_size: u32,
    default_order: NativeTableDefaultOrder,
    count_strategy: Option<datazen_driver_api::CountStrategy>,
    sort: Option<ColumnSort>,
    filter: Option<ColumnFilter>,
    structured: Vec<datazen_ui_api::FilterCondition>,
    raw_preview: Option<String>,
) -> Result<datazen_ui_api::NativeAppliedTablePlan, String> {
    let (driver, handle, target, connection) = {
        let s = session
            .lock()
            .map_err(|_| "The table session is unavailable.")?;
        let driver = s.driver.clone().ok_or("The table session is closed.")?;
        if !s.is_open() || !local_db::supports(&driver.driver_type()) {
            return Err(format!(
                "The {} table session is unavailable.",
                local_db::NAME
            ));
        }
        (
            driver,
            s.handle.clone().ok_or("The table session is closed.")?,
            s.table_targets.resolve(table)?,
            s.connection.clone().ok_or("Missing connection.")?,
        )
    };
    let runner = SessionRunner {
        pinned: Some((Arc::clone(&driver), handle)),
        session: Arc::clone(session),
        inline: None,
    };
    if let Some(fragment) = raw_preview.as_deref() {
        if !driver.supports_raw_where_filter() || filter.is_some() || !structured.is_empty() {
            return Err(
                "The raw preview is unavailable for this table or filter combination.".into(),
            );
        }
        datazen::table_browsing::executor::raw_where::validate_native_preview_predicate(
            driver.as_ref(),
            fragment,
        )?;
    }
    let request = datazen::table_browsing::api::TableReadPreviewRequest {
        manual_handle: None,
        context: RowChangeTableContext {
            connection_id: connection,
            db_session_id: "datazen-native".into(),
            driver_type: driver.driver_type(),
            database: Some(target.database.clone()),
            schema: target.schema.clone(),
            table: table.into(),
        },
        page,
        page_size,
        sorts: sort.map(|s| {
            vec![SortCondition {
                column: s.column,
                descending: s.descending,
            }]
        }),
        filters: structured_conditions(filter, structured)?,
        filter_logic: None,
        raw_where: raw_preview,
        count_strategy,
        default_order_columns: None,
        after_key: None,
        require_keyset: None,
        cursor_depth: None,
        unbounded: None,
    };
    let plan = datazen::table_browsing::api::preview_table_read_with_order(
        driver.as_ref(),
        request,
        Counter::new(1),
        crate::host_request_context().clone(),
        &runner,
        default_order,
    )
    .await
    .map_err(|e| e.to_string())?;
    let sql_target = datazen_driver_api::sql_target::SqlTarget::new(
        Some(target.database.as_str()),
        target.schema.as_deref(),
    );
    let qualified = |sql: &str| driver.qualified_sql(sql, sql_target);
    Ok(datazen_ui_api::NativeAppliedTablePlan {
        data_sql: qualified(&plan.data_sql),
        count_sql: plan.count_sql.as_deref().map(qualified),
        exact_count_sql: qualified(&plan.exact_count_sql),
        count_kind: match plan.count_kind {
            datazen_driver_api::CountStrategy::Exact => datazen_ui_api::NativeTablePlanCount::Exact,
            datazen_driver_api::CountStrategy::Estimated => {
                datazen_ui_api::NativeTablePlanCount::Estimated
            }
            datazen_driver_api::CountStrategy::Unsupported => {
                datazen_ui_api::NativeTablePlanCount::Unsupported
            }
        },
    })
}

/// One page of a table through the existing read use case, over the live
/// session (N4). The paging, sorting and filtering are served by the SQL the
/// use case assembles — nothing here re-implements a read. The `Contains`
/// filter and the single sort arrive in the UI's vocabulary and map to the
/// use case's own conditions.
#[allow(clippy::too_many_arguments)]
async fn read_table(
    runtime: &Arc<RuntimeConnectionUseCases>,
    session: &Arc<Mutex<LiveSession>>,
    schemas: &Arc<Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>>,
    export_receipt: &mut Option<grid_export::Receipt>,
    generation: u32,
    admission: QueuedSqlAdmission,
    table: &str,
    bound: Option<&datazen_ui_api::NativeStructureTarget>,
    page: u32,
    page_size: u32,
    default_order: NativeTableDefaultOrder,
    count_strategy: Option<datazen_driver_api::CountStrategy>,
    sort: Option<ColumnSort>,
    filter: Option<ColumnFilter>,
    structured: Vec<datazen_ui_api::FilterCondition>,
    value_search: Option<datazen_ui_api::native_navigator_objects::ValuePredicate>,
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    observed_schema: Option<&mut Option<datazen_driver_api::TableSchema>>,
) -> Result<NativeTablePage, String> {
    let (driver, handle, target, connection, read_only, session_generation) = {
        let session = session.lock().expect("the live session lock");
        if !session.is_open() {
            return Err("the live session is not open".into());
        }
        (
            session.driver.clone().expect("checked"),
            session.handle.clone().expect("checked"),
            if let Some(owner) = bound {
                bound_structure::resolve(owner, &session).ok_or(bound_structure::STALE)?
            } else {
                session.table_targets.resolve(table)?
            },
            session.connection.clone().unwrap_or_default(),
            session.read_only,
            session.generation,
        )
    };
    let driver_type = driver.driver_type();
    let file_source = local_db::supports(&driver_type);
    let server_source = datazen_driver_api::driver_server_profile(&driver_type).is_some();
    let manual = bound
        .is_none()
        .then(|| {
            live_table_transaction::manual_for_read(
                session,
                table,
                &target.database,
                target.schema.as_deref(),
            )
        })
        .flatten();
    let session_runner = SessionRunner {
        pinned: bound.map(|_| (Arc::clone(&driver), handle.clone())),
        session: Arc::clone(session),
        inline: bound.is_none().then_some((driver.as_ref(), &handle)),
    };
    let runtime_runner = manual.as_ref().map(|manual| {
        live_table_transaction::RuntimeRunner::new(Arc::clone(runtime), manual.clone())
    });
    let runner: &dyn TargetCommandRunner = runtime_runner
        .as_ref()
        .map_or(&session_runner, |runner| runner);
    let context = crate::host_request_context().clone();
    let binding = TargetBinding {
        target: ExecutionTarget::new(
            ConnectionId::new(connection),
            datazen::connection::domain::NamespaceTarget::new(
                Some(target.database.clone()),
                None,
                target.schema.clone(),
                Vec::new(),
            ),
        ),
        // The host opened the session itself and holds it; no second writer
        // can race the revision, so one stable value serves every read.
        revision: Counter::new(1),
        manual_handle: manual.as_ref().map(|manual| manual.handle.clone()),
    };
    let sorts = sort.clone().map(|sort| {
        vec![SortCondition {
            column: sort.column,
            descending: sort.descending,
        }]
    });
    // The filter editor previews the accepted page, including its initial unfiltered read.
    // A Navigator value search is a distinct owner and must never supply that preview.
    let retain_applied_plan = bound.is_none() && value_search.is_none() && file_source;
    // Original binary bytes are available under the same ownership constraints.
    let allow_binary_preview = retain_applied_plan;
    let keep_cell_types = bound.is_none() || server_source;
    let filters = if let Some(search) = value_search {
        Some(navigator_values::filters(search))
    } else {
        if !structured.is_empty() {
            let exact_key = server_source
                && structured.iter().all(|condition| {
                    condition.operator == datazen_ui_api::FilterOperator::Eq
                        && condition.connector != Some(datazen_ui_api::FilterConnector::Or)
                        && condition.value.as_ref().is_some_and(|value| {
                            value.is_string() || value.is_number() || value.is_boolean()
                        })
                });
            let allowed = if exact_key {
                true
            } else if let Some(owner) = bound {
                let current = session.lock().map_err(|_| bound_structure::STALE)?;
                bound_structure::is_view(owner, &current)
            } else {
                file_source
            };
            if !allowed {
                return Err("Structured filters are unavailable for this relation.".into());
            }
        }
        structured_conditions(filter.clone(), structured)?
    };
    let request = TableReadRequest {
        manual_handle: manual.as_ref().map(|manual| manual.handle.clone()),
        context: RowChangeTableContext {
            connection_id: binding.target.connection_id.to_string(),
            db_session_id: "datazen-native".into(),
            driver_type,
            database: Some(target.database.clone()),
            schema: target.schema.clone(),
            table: table.to_owned(),
        },
        page,
        page_size,
        filters,
        sorts,
        skip_count: None,
        filter_logic: None,
        raw_where: None,
        count_strategy,
        default_order_columns: None,
        after_key: None,
        require_keyset: None,
        cursor_depth: None,
    };
    let export_context = request.context.clone();
    let export_filters = request.filters.clone();
    let export_sorts = request.sorts.clone();
    let read = read_native_table_page_with_plan(
        driver.as_ref(),
        request,
        binding.revision,
        context,
        runner,
        default_order,
        retain_applied_plan,
    )
    .await
    .map_err(|error| error.to_string())?;
    let reuse_schema = bound.is_none() && read.schema_matches_page;
    // Retained time-display uses an independent catalog observation after
    // the read as part of the stock seed, not merely a warm UI cache.
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    let reuse_schema = reuse_schema && observed_schema.is_none();
    let row_count = native_table_row_count(read.total_rows, read.total_rows_kind);
    // Native never sends a cursor. The core labels a seek-capable first
    // page "Keyset", but that initial query has no predicate and offset 0.
    // Its next request is still an offset request with the same page size.
    let bounded_offset = read.paging.as_ref().is_none_or(|info| {
        info.mode == datazen_driver_api::keyset::PagingMode::Offset || read.page == 0
    }) && driver.supports_offset()
        && !driver
            .pagination_syntax(u64::from(read.page_size), u64::from(read.page_size))
            .clause
            .is_empty();
    // The driver's primary-key answer (N6): edits are addressed by name.
    let primary_key = read
        .schema
        .columns
        .iter()
        .filter(|column| column.is_primary_key)
        .map(|column| column.name.clone())
        .collect::<Vec<_>>();
    let owner = datazen_ui_api::native_grid_export::Page {
        connection: export_context.connection_id.clone(),
        session: session_generation,
        generation,
        table: table.to_owned(),
        bound: bound.cloned(),
    };
    let (columns, column_types): (Vec<_>, Vec<_>) = if reuse_schema {
        let names = read.schema.columns.iter()
            .map(|column| (column.name.clone(), column.data_type.clone()))
            .unzip();
        table_schema_receipt::warm(session, schemas, &admission, &owner, &target, read.schema)?;
        names
    } else {
        if let Some(owner) = bound {
            let session = session.lock().map_err(|_| bound_structure::STALE)?;
            if bound_structure::resolve(owner, &session).as_ref() != Some(&target) {
                return Err(bound_structure::STALE.into());
            }
        } else if let Ok(schema) = driver
            .get_table_schema(&handle, table, &target.database, target.schema.as_deref())
            .await
        {
            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
            if let Some(observed) = observed_schema {
                *observed = Some(schema.clone());
            }
            schemas.lock().expect("the schema lock").insert(table.to_owned(), schema);
        }
        read.schema.columns.into_iter()
            .map(|column| (column.name, column.data_type))
            .unzip()
    };
    // Keep source type provenance before the existing UI text conversion.
    let cell_copy_kinds = if keep_cell_types {
        native_cell_presentation(&read.rows, allow_binary_preview)
    } else {
        Vec::new()
    };
    let rows = read.rows.iter()
        .map(|row| row.iter().map(|cell| table_cell_text(cell.as_ref())).collect())
        .collect();
    *export_receipt = Some(grid_export::Receipt {
        owner,
        admission,
        context: export_context,
        filters: export_filters,
        sorts: export_sorts,
        order: default_order,
        headers: columns.clone(),
        primary_key: primary_key.first().cloned(),
        provenance: read.provenance,
        rows: read.rows,
    });
    Ok(NativeTablePage {
        applied_plan: read.applied_plan.map(|plan| datazen_ui_api::NativeAppliedTablePlan {
            data_sql: plan.data_sql,
            count_sql: plan.count_sql,
            exact_count_sql: plan.exact_count_sql,
            count_kind: match plan.count_kind {
                datazen_driver_api::CountStrategy::Exact => {
                    datazen_ui_api::NativeTablePlanCount::Exact
                }
                datazen_driver_api::CountStrategy::Estimated => {
                    datazen_ui_api::NativeTablePlanCount::Estimated
                }
                datazen_driver_api::CountStrategy::Unsupported => {
                    datazen_ui_api::NativeTablePlanCount::Unsupported
                }
            },
        }),
        cell_copy_kinds,
        column_types,
        page: TablePage {
            table: table.to_owned(),
            columns,
            rows,
            page: read.page,
            page_size: read.page_size,
            // The native consumer uses row_count above. Keep the legacy
            // exact field for consumers that can only read a TablePage.
            total_rows: match row_count {
                NativeTableRowCount::Exact(total) => u32::try_from(total).unwrap_or(u32::MAX),
                _ => 0,
            },
            sort,
            filter,
            primary_key,
            read_only: if read_only {
                Some("Connection is read only.".to_owned())
            } else {
                bound.map(|_| "This qualified table is open for read-only inspection.".to_owned())
            },
        },
        row_count,
        bounded_offset,
    })
}

fn native_table_row_count(
    value: Option<i64>,
    kind: Option<datazen_driver_api::CountStrategy>,
) -> NativeTableRowCount {
    use datazen_driver_api::CountStrategy;
    match (kind, value.and_then(|total| u64::try_from(total).ok())) {
        (Some(CountStrategy::Exact), Some(total)) => NativeTableRowCount::Exact(total),
        (Some(CountStrategy::Estimated), Some(total)) => NativeTableRowCount::Estimated(total),
        // Native reads don't request reuse and have no cached count. Missing
        // or contradictory metadata is not evidence of an exact total.
        _ => NativeTableRowCount::Unknown,
    }
}

/// One table's structure, four reads in one job (E1): the schema — columns,
/// indexes, foreign keys — and the DDL, over the live session the worker
/// owns. The same two driver calls the adapter's synchronous reads used to
/// make (N10), now on the runtime that owns the session's pool, so a
/// remote driver costs the frame loop one delivery, never a blocking read.
/// The schema lands in the shared cache the page turns already warm; the
/// DDL segment degrades to empty — the DDL view's own empty state —
/// because a driver without a DDL command is not a failed structure read.
async fn read_structure(
    session: &Arc<Mutex<LiveSession>>,
    schemas: &Arc<Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>>,
    table: &str,
    generation: u32,
) -> Result<(TableStructure, Option<StructureFkSidecar>), String> {
    let (driver, handle, target, scope) = {
        let session = session.lock().expect("the live session lock");
        if !session.is_open() {
            return Err("the live session is not open".into());
        }
        let target = session.table_targets.resolve(table)?;
        let scope = session
            .table_targets
            .ordinary_structure_schema(table, &target)
            .zip(navigator_objects::attachment(&session))
            .map(
                |(schema, attachment)| datazen_ui_api::NativeForeignKeyActionsRequest {
                    generation,
                    target: datazen_ui_api::NativeStructureTarget {
                        connection: attachment.connection.clone(),
                        session: attachment.generation,
                        database: target.database.clone(),
                        schema,
                        table: table.to_owned(),
                    },
                    attachment,
                },
            );
        (
            session.driver.clone().expect("checked"),
            session.handle.clone().expect("checked"),
            target,
            scope,
        )
    };
    // The schema: the shared cache first, the driver on a miss — the same
    // miss path `read_table` warms beside every page read. The guard drops
    // before the match: the miss arm takes the lock again to insert.
    let cached = schemas.lock().expect("the schema lock").get(table).cloned();
    let schema = match cached {
        Some(schema) => schema,
        None => {
            let schema = driver
                .get_table_schema(&handle, table, &target.database, target.schema.as_deref())
                .await
                .map_err(|error| error.to_string())?;
            if schema.columns.is_empty() {
                // A schema with no columns is a table the catalog does not
                // have — the driver's honest answer for an unknown name.
                return Err(format!("the catalog has no table '{table}'"));
            }
            schemas
                .lock()
                .expect("the schema lock")
                .insert(table.to_owned(), schema.clone());
            schema
        }
    };
    let fk_actions = scope.map(|scope| {
        let actions = schema
            .foreign_keys
            .iter()
            .map(|key| datazen_ui_api::NativeForeignKeyActions {
                key: foreign_key_spec(key),
                on_update: known_fk_action(&key.on_update),
                on_delete: known_fk_action(&key.on_delete),
            })
            .collect();
        (scope, actions)
    });
    let structure =
        structure_with_ddl(driver, handle, table, target.clone(), schema, "table").await;
    let fk_actions = fk_actions.filter(|(scope, _)| {
        let Ok(current) = session.lock() else {
            return false;
        };
        navigator_objects::attachment(&current).as_ref() == Some(&scope.attachment)
            && current.table_targets.resolve(table).ok().as_ref() == Some(&target)
            && current
                .table_targets
                .ordinary_structure_schema(table, &target)
                .as_deref()
                == Some(scope.target.schema.as_str())
    });
    Ok((structure, fk_actions))
}

fn known_fk_action(raw: &str) -> Option<String> {
    let rule = raw.trim();
    [
        "NO ACTION",
        "RESTRICT",
        "CASCADE",
        "SET NULL",
        "SET DEFAULT",
    ]
    .iter()
    .any(|action| rule.eq_ignore_ascii_case(action))
    .then(|| rule.to_owned())
}

#[cfg(test)]
#[test]
fn structure_fk_actions_leave_missing_and_unrecognized_rules_unknown() {
    for unknown in ["", " ", "UNKNOWN", "NO_ACTION", "-"] {
        assert_eq!(known_fk_action(unknown), None);
    }
    assert_eq!(known_fk_action("CASCADE").as_deref(), Some("CASCADE"));
    assert_eq!(known_fk_action("NO ACTION").as_deref(), Some("NO ACTION"));
    assert_eq!(known_fk_action("SET NULL").as_deref(), Some("SET NULL"));
}

fn index_spec(index: &datazen_driver_api::IndexInfo) -> datazen_ui_api::IndexSpec {
    datazen_ui_api::IndexSpec {
        name: index.name.clone(),
        columns: index.columns.clone(),
        unique: index.is_unique,
        index_type: (!index.index_type.trim().is_empty()).then(|| index.index_type.clone()),
        primary: Some(index.is_primary),
    }
}

fn foreign_key_spec(key: &datazen_driver_api::ForeignKeyInfo) -> datazen_ui_api::ForeignKeySpec {
    datazen_ui_api::ForeignKeySpec {
        name: key.name.clone(),
        columns: key.columns.clone(),
        target_table: key.referenced_table.clone(),
        target_columns: key.referenced_columns.clone(),
    }
}

async fn structure_with_ddl(
    driver: Arc<dyn DatabaseDriver>,
    handle: ConnectionHandle,
    table: &str,
    target: live_table_targets::TableTarget,
    schema: datazen_driver_api::TableSchema,
    kind: &str,
) -> TableStructure {
    let ddl = read_relation_ddl(driver.as_ref(), &handle, table, &target, kind).await;
    TableStructure {
        ddl,
        columns: schema
            .columns
            .iter()
            .map(|column| datazen_ui_api::ColumnSpec {
                name: column.name.clone(),
                sql_type: column.data_type.clone(),
                nullable: column.nullable,
            })
            .collect(),
        column_details: schema
            .columns
            .iter()
            .map(|column| datazen_ui_api::StructureColumnDetail {
                name: column.name.clone(),
                default_value: column.default_value.clone(),
                comment: column.comment.clone(),
                auto_increment: column.is_auto_increment,
            })
            .collect(),
        column_error: None,
        primary_keys: schema.effective_primary_keys(),
        indexes: schema.indexes.iter().map(index_spec).collect(),
        primary_index_names: schema
            .indexes
            .iter()
            .filter(|index| index.is_primary)
            .map(|index| index.name.clone())
            .collect(),
        foreign_keys: schema.foreign_keys.iter().map(foreign_key_spec).collect(),
    }
}

async fn read_relation_ddl(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    table: &str,
    target: &live_table_targets::TableTarget,
    kind: &str,
) -> String {
    let mut input = serde_json::json!({
        "kind": kind, "name": table, "database": target.database, "schema": target.schema,
    });
    if kind == "view" {
        input["fullDefinition"] = serde_json::Value::Bool(true);
    }
    driver
        .execute_command(handle, "get_object_ddl", input)
        .await
        .ok()
        .and_then(|result| result.data["ddl"].as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// One widget's chart bars (E2): the widget's hidden workflow carries its
/// query; the query runs through the execution use case over the live
/// session — the same path the editor's statements take — on the worker's
/// runtime, and the first two columns are the chart's label and value.
/// N13's synchronous form ran the same two reads on the adapter's runtime;
/// a remote driver made them unbounded, so they moved onto the job
/// channel whole.
/// Only the old Dashboard path uses this constraint. It preserves the
/// ordinary query executor on a matching source; it never binds an old
/// report to whatever connection happens to be active.
struct LegacyWidgetSource<'a> {
    queued: &'a QueuedSqlAdmission,
    connection: Option<&'a str>,
    database: Option<&'a str>,
    query_connection: Option<&'a str>,
    query_database: Option<&'a str>,
}

impl LegacyWidgetSource<'_> {
    fn target_database(&self, live: &LiveSession) -> Result<Option<String>, String> {
        let QueuedSqlAdmission::ExactSql(Some(queued)) = self.queued else {
            return Err("Open the report's saved SQL connection before running it.".into());
        };
        if QueuedSqlAdmission::snapshot(live).as_ref() != Some(queued) {
            return Err("The SQL connection changed before the widget could run.".into());
        }
        let Some(saved) = self.connection.filter(|id| !id.trim().is_empty()) else {
            return Err("This report has no saved SQL connection. Choose a connection and save the report again.".into());
        };
        if saved != queued.connection || self.query_connection.is_some_and(|id| id != saved) {
            return Err("Open the report's saved SQL connection before running it.".into());
        }
        let available = |name: &str| {
            !name.trim().is_empty()
                && (live.database.as_deref() == Some(name)
                    || live
                        .dashboard_databases
                        .iter()
                        .any(|database| database == name))
        };
        if self
            .database
            .zip(self.query_database)
            .is_some_and(|(workflow, step)| workflow != step)
            || [self.database, self.query_database]
                .into_iter()
                .flatten()
                .any(|name| !available(name))
        {
            return Err("Select the report's saved SQL database before running it.".into());
        }
        // Older reports without a database keep the current namespace of
        // their confirmed profile. Explicitly saved reports keep their own.
        Ok(self
            .query_database
            .or(self.database)
            .map(str::to_owned)
            .or_else(|| live.database.clone()))
    }
}

async fn widget_bars(
    runtime: &Arc<RuntimeConnectionUseCases>,
    backend: &crate::backend::HostSessionBackend,
    profiles: &Arc<crate::backend::HostProfiles>,
    session: &Arc<Mutex<LiveSession>>,
    workflows: &Arc<WorkflowRegistry>,
    dashboard_store: &Arc<crate::dashboards::FileDashboardStore>,
    queued: &QueuedSqlAdmission,
    id: u64,
) -> Result<Vec<(String, u32)>, String> {
    let scope = crate::dashboards::host_scope();
    let board_id = dashboard_store.legacy_chart_board(id)?;
    let dashboard = dashboard_rules::get_dashboard(&scope, dashboard_store.as_ref(), &board_id)
        .map_err(|error| error.to_string())?;
    let mut widgets = dashboard
        .widgets
        .iter()
        .filter(|widget| crate::dashboards::widget_ui_id(&widget.id) == id);
    let widget = widgets.next().ok_or_else(|| format!("no widget {id}"))?;
    if widgets.next().is_some() {
        return Err("The dashboard report identity is ambiguous.".into());
    }
    // The Basic legacy entry path can queue every report, including
    // disabled cards. Only the trusted native catalog authorizes execution.
    if !widget.enabled {
        return Err("This dashboard report is disabled.".into());
    }
    let definition = workflows
        .get(&scope, &widget.workflow_id)
        .await
        .ok_or("the widget's workflow is missing")?;
    if board_id != crate::dashboards::DEFAULT_DASHBOARD_ID
        && !crate::dashboards::stock_sql_add::is_generated_sql_definition(&definition)
    {
        return Err("This dashboard report has no runnable SQL recipe.".into());
    }
    let (sql, query_connection, query_database) = definition
        .steps
        .iter()
        .find_map(|step| match step {
            WorkflowStep::Query {
                sql,
                connection,
                database,
                ..
            } => Some((sql, connection.as_deref(), database.as_deref())),
            _ => None,
        })
        .ok_or("the widget's workflow has no query step")?;
    let source = LegacyWidgetSource {
        queued,
        connection: definition.connection.as_deref(),
        database: definition.database.as_deref(),
        query_connection,
        query_database,
    };
    let page = run_query(runtime, backend, profiles, session, sql, Some(&source)).await?;
    if page.columns.len() < 2 {
        return Err("the widget's query needs two columns: label and value".into());
    }
    Ok(page
        .rows
        .iter()
        .filter_map(|row| {
            let label = row.first()?.clone();
            let value = row
                .get(1)
                .and_then(|text| text.trim().parse().ok())
                .unwrap_or(0);
            Some((label, value))
        })
        .collect())
}

/// One table's inbound references (E3): the shared scan over the live
/// session the worker owns — the same `list_inbound_foreign_keys` use case
/// T5 ran on the adapter's own connection, now on the runtime that owns
/// the session's pool, so the catalog walk never blocks the frame loop.
async fn inbound_references(
    session: &Arc<Mutex<LiveSession>>,
    table: &str,
) -> Result<Vec<InboundRef>, String> {
    let (driver, handle, database) = {
        let session = session.lock().expect("the live session lock");
        if !session.is_open() {
            return Err("the live session is not open".into());
        }
        (
            session.driver.clone().expect("checked"),
            session.handle.clone().expect("checked"),
            session.database.clone().unwrap_or_default(),
        )
    };
    struct LiveNavigationSource {
        driver: Arc<dyn DatabaseDriver>,
        handle: ConnectionHandle,
        database: String,
    }

    #[async_trait::async_trait]
    impl datazen::services::ports::ForeignKeyNavigationSource for LiveNavigationSource {
        async fn bind_session(
            &self,
            _: &str,
        ) -> Result<
            datazen::services::ports::FkSessionBinding,
            datazen::services::ports::FkSessionError,
        > {
            Ok(datazen::services::ports::FkSessionBinding {
                driver: Arc::clone(&self.driver),
                handle: self.handle.clone(),
                database: Some(self.database.clone()),
                schema: None,
                // The worker's session holds for as long as the connection
                // does; nothing to lease.
                guard: Box::new(()),
            })
        }
    }

    let source = LiveNavigationSource {
        driver,
        handle,
        database,
    };
    let request = datazen::services::referenced_by::ListInboundForeignKeysRequest {
        // The envelope requires a session label; the host's one session
        // is the live one.
        db_session_id: "live".into(),
        database: None,
        schema: None,
        table: table.to_owned(),
        qualified_table: None,
    };
    let catalog = datazen::services::referenced_by::list_inbound_foreign_keys(&source, &request)
        .await
        .map_err(|error| error.to_string())?;
    // Flatten the pairings: one row per (referencing column, referenced
    // column), the shape the UI's list and filters speak.
    let mut refs = Vec::new();
    for reference in &catalog.references {
        for (column, referenced) in reference.columns.iter().zip(&reference.referenced_columns) {
            refs.push(InboundRef {
                table: reference.table.clone(),
                column: column.clone(),
                referenced_column: referenced.clone(),
                constraint: reference.constraint_name.clone(),
            });
        }
    }
    Ok(refs)
}

fn native_cell_presentation(
    rows: &[Vec<Option<Cell>>],
    allow_binary: bool,
) -> Vec<Vec<datazen_ui_api::NativeCellCopyKind>> {
    use datazen_ui_api::{
        NativeCellCopyKind::{BinaryPreview, Null, Scalar, Text, Unsupported},
        NATIVE_BINARY_PREVIEW_CELL_BYTES, NATIVE_BINARY_PREVIEW_PAGE_BYTES,
        NATIVE_BINARY_PREVIEW_PAGE_CELLS,
    };
    let mut bytes_left = NATIVE_BINARY_PREVIEW_PAGE_BYTES;
    let mut cells_left = NATIVE_BINARY_PREVIEW_PAGE_CELLS;
    rows.iter()
        .map(|row| {
            row.iter()
                .map(|cell| match cell {
                    Some(Cell::Null) => Null,
                    Some(Cell::String(_)) => Text,
                    Some(Cell::Integer(_) | Cell::Bool(_)) => Scalar,
                    Some(Cell::Float(value)) if value.is_finite() => Scalar,
                    Some(Cell::Json(json)) if json.is_string() => Text,
                    Some(Cell::Json(json)) if json.is_boolean() || json.is_number() => Scalar,
                    // Only actual bytes qualify, never an array-shaped document.
                    Some(Cell::Bytes(bytes))
                        if allow_binary
                            && cells_left > 0
                            && bytes.len() <= NATIVE_BINARY_PREVIEW_CELL_BYTES
                            && bytes.len() <= bytes_left =>
                    {
                        cells_left -= 1;
                        bytes_left -= bytes.len();
                        BinaryPreview(Arc::from(bytes.as_slice()))
                    }
                    _ => Unsupported,
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod native_binary_preview_tests;

/// One driver cell as the grid's text: null is the empty string, bytes land
/// as their lossy text, everything else its own display form.
fn cell_to_text(cell: Option<Cell>) -> String {
    match cell {
        Some(Cell::String(text) | Cell::Timestamp(text)) => text,
        cell => cell_text(cell.as_ref()),
    }
}

/// Preserve the ordinary grid's scalar display without treating a JSON
/// document as bytes. The SQL editor's own projection remains unchanged.
fn table_cell_text(cell: Option<&Cell>) -> String {
    use serde_json::Value as Json;
    match cell {
        Some(Cell::Json(Json::String(text))) => text.clone(),
        Some(Cell::Json(Json::Null)) => String::new(),
        Some(Cell::Json(Json::Number(number))) if number.is_f64() => number
            .as_f64()
            .map_or_else(|| number.to_string(), |value| value.to_string()),
        _ => cell_text(cell),
    }
}

fn cell_text(cell: Option<&Cell>) -> String {
    match cell {
        None | Some(Cell::Null) => String::new(),
        Some(Cell::Bool(value)) => value.to_string(),
        Some(Cell::Integer(value)) => value.to_string(),
        Some(Cell::Float(value)) => value.to_string(),
        Some(Cell::String(value) | Cell::Timestamp(value)) => value.clone(),
        Some(Cell::Bytes(bytes)) => String::from_utf8_lossy(bytes).into_owned(),
        Some(Cell::Json(value)) => value.to_string(),
    }
}

/// The host's column source for the commit use case: the live session's
/// driver answers `get_columns` — the same catalog the read path used, so
/// the plan is built against the schema the page was read through.
struct SessionColumns {
    session: Arc<Mutex<LiveSession>>,
}

#[async_trait::async_trait]
impl TableColumnSource for SessionColumns {
    async fn table_columns(
        &self,
        table: &RowChangeTableContext,
    ) -> Result<CachedColumns, datazen::table_editing::TableEditingError> {
        let (driver, handle) = {
            let session = self.session.lock().expect("the live session lock");
            if !session.is_open() {
                return Err(datazen::table_editing::TableEditingError::Validation(
                    "the live session is not open".into(),
                ));
            }
            (
                session.driver.clone().expect("checked"),
                session.handle.clone().expect("checked"),
            )
        };
        let database = table.database.clone().ok_or_else(|| {
            datazen::table_editing::TableEditingError::Validation("table database required".into())
        })?;
        let (columns, primary_keys) = driver
            .get_columns(&handle, &table.table, &database, table.schema.as_deref())
            .await
            .map_err(|error| {
                datazen::table_editing::TableEditingError::Validation(error.to_string())
            })?;
        Ok(CachedColumns {
            table_name: table.table.clone(),
            columns,
            primary_keys,
            cached_at: std::time::Instant::now(),
        })
    }
}

/// The commit path's artifact reader: the runtime's own `read_artifact_chunk`,
/// projected onto the port the commit use case takes.
struct RuntimeChunks {
    runtime: Arc<RuntimeConnectionUseCases>,
}

#[async_trait::async_trait]
impl ArtifactChunkReader for RuntimeChunks {
    async fn read_chunk(
        &self,
        ctx: &RequestContext,
        artifact: &datazen::shared::id::ArtifactId,
        index: Counter,
    ) -> Result<datazen::execution::ResultChunk, ApiError> {
        self.runtime
            .read_artifact_chunk(ctx, artifact.clone(), index)
            .await
    }
}

/// Apply one commit batch through the existing edit use cases (N6):
/// `preview_changes` builds the plan against the live schema — the identity
/// checks and the fingerprint are the use case's, not a host re-implementation
/// — and `commit_changes` executes it over the runtime in owned-session mode.
/// A failure keeps the grid's dirty marks (the UI's side of the contract); the
/// count that comes back is the rows that landed.
type NativeEditPlan = datazen::table_editing::change_set::RowChangePlan;

async fn build_edit_plan(
    profiles: &Arc<crate::backend::HostProfiles>,
    session: &Arc<Mutex<LiveSession>>,
    batch: &datazen_ui_api::CellEditBatch,
) -> Result<
    (
        Arc<dyn DatabaseDriver>,
        ConnectionFacts,
        SessionColumns,
        NativeEditPlan,
    ),
    String,
> {
    let (driver, connection, target, read_only) = {
        let session = session.lock().expect("the live session lock");
        if !session.is_open() {
            return Err("the live session is not open".into());
        }
        (
            session.driver.clone().expect("checked"),
            session.connection.clone().unwrap_or_default(),
            session.table_targets.resolve(&batch.table)?,
            session.read_only,
        )
    };
    let driver_type = driver.driver_type();
    let context = RowChangeTableContext {
        connection_id: connection.clone(),
        db_session_id: "datazen-native".into(),
        driver_type,
        database: Some(target.database),
        schema: target.schema,
        table: batch.table.clone(),
    };
    let facts = ConnectionFacts {
        database_type: driver.driver_type(),
        read_only,
        database: context.database.clone(),
        schema: context.schema.clone(),
        config_revision: profiles.revision_of(&connection),
    };
    let columns = SessionColumns {
        session: Arc::clone(session),
    };
    if batch.rows.iter().any(|row| {
        row.delete_originals.as_ref().is_some_and(|originals| {
            originals.is_empty() || !row.changes.is_empty() || !row.binary_changes.is_empty()
        })
    }) {
        return Err(
            "A staged deletion requires original values and cannot include column writes.".into(),
        );
    }
    if batch.rows.iter().any(|row| {
        row.binary_changes.iter().any(|change| {
            change.replacement.len() > datazen_ui_api::NATIVE_BINARY_CELL_FILE_BYTES
                || row
                    .changes
                    .iter()
                    .any(|(column, _, _)| column == &change.column)
        })
    }) {
        return Err("Invalid staged binary replacement.".into());
    }
    let changes: Vec<PendingRowChange> = batch
        .rows
        .iter()
        .map(|row| PendingRowChange {
            row_identity: row
                .identity
                .iter()
                .map(|(column, value)| (column.clone(), Some(Cell::String(value.clone()))))
                .collect(),
            original_values: match &row.delete_originals {
                Some(originals) => originals
                    .iter()
                    .map(|(column, value)| (column.clone(), value.clone().map(Cell::String)))
                    .collect(),
                None => row
                    .changes
                    .iter()
                    .map(|(column, original, _)| {
                        (column.clone(), original.clone().map(Cell::String))
                    })
                    .chain(row.binary_changes.iter().filter_map(|change| {
                        let value = match &change.original {
                            datazen_ui_api::BinaryCellOriginal::Null => None,
                            datazen_ui_api::BinaryCellOriginal::Bytes(bytes) => {
                                Some(Cell::Bytes(bytes.to_vec()))
                            }
                            datazen_ui_api::BinaryCellOriginal::Unavailable => return None,
                        };
                        Some((change.column.clone(), value))
                    }))
                    .collect(),
            },
            current_values: row
                .changes
                .iter()
                .map(|(column, _, value)| (column.clone(), value.clone().map(Cell::String)))
                .chain(row.binary_changes.iter().map(|change| {
                    (
                        change.column.clone(),
                        Some(Cell::Bytes(change.replacement.to_vec())),
                    )
                }))
                .collect(),
            changed_columns: row
                .changes
                .iter()
                .map(|(column, _, _)| column.clone())
                .chain(
                    row.binary_changes
                        .iter()
                        .map(|change| change.column.clone()),
                )
                .collect(),
            delete_marked: row.delete_originals.is_some(),
            insert_marked: false,
            expression_values: Default::default(),
        })
        .collect();
    let plan = preview_changes(
        driver.as_ref(),
        context.clone(),
        &changes,
        &columns,
        facts.config_revision,
    )
    .await
    .map_err(|error| error.to_string())?;
    Ok((driver, facts, columns, plan))
}

async fn preview_edit_batch(
    profiles: &Arc<crate::backend::HostProfiles>,
    session: &Arc<Mutex<LiveSession>>,
    owner: &QueuedSqlAdmission,
    batch: &datazen_ui_api::CellEditBatch,
) -> Result<datazen_ui_api::CellEditPreview, String> {
    let prefix = owner.edit_review_prefix()?;
    let (_, facts, _, plan) = build_edit_plan(profiles, session, batch).await?;
    Ok(datazen_ui_api::CellEditPreview {
        review: datazen_ui_api::CellEditReview {
            fingerprint: format!("{prefix}{}", plan.fingerprint),
            config_revision: facts.config_revision,
        },
        plan_fingerprint: plan.fingerprint,
        updates: plan
            .updates
            .into_iter()
            .map(|entry| (entry.sql_template, entry.parameter_summary))
            .collect(),
        deletes: plan
            .deletes
            .into_iter()
            .map(|entry| (entry.sql_template, entry.parameter_summary))
            .collect(),
        warnings: plan
            .warnings
            .into_iter()
            .map(|entry| (entry.code, entry.message))
            .collect(),
    })
}

async fn commit_edits(
    runtime: &Arc<RuntimeConnectionUseCases>,
    profiles: &Arc<crate::backend::HostProfiles>,
    session: &Arc<Mutex<LiveSession>>,
    owner: &QueuedSqlAdmission,
    batch: datazen_ui_api::CellEditBatch,
    review: Option<datazen_ui_api::CellEditReview>,
) -> Result<u32, String> {
    if review.is_none() && batch.rows.iter().any(|row| row.delete_originals.is_some()) {
        return Err("Review the staged deletion before committing.".into());
    }
    // A planner can inspect the driver/catalog, so reject another review
    // owner before resolving either. A new plan is not an old approval.
    let checked = match review.as_ref() {
        Some(review) => {
            let prefix = owner.edit_review_prefix()?;
            let plan_fingerprint = review
                .fingerprint
                .strip_prefix(prefix.as_str())
                .ok_or("The reviewed connection changed. Preview the changes again.")?;
            Some((plan_fingerprint, review.config_revision))
        }
        None => None,
    };
    let (driver, facts, columns, plan) = build_edit_plan(profiles, session, &batch).await?;
    if checked.is_some_and(|(fingerprint, revision)| {
        fingerprint != plan.fingerprint.as_str() || revision != facts.config_revision
    }) {
        return Err("The reviewed changes or connection changed. Preview again.".into());
    }
    let manual_handle =
        live_table_transaction::manual_for_commit(runtime, session, &batch.table).await?;
    let request = CommitPendingChangesRequest {
        db_session_id: "datazen-native".into(),
        fingerprint: plan.fingerprint.clone(),
        plan,
    };
    let artifacts = Arc::new(RuntimeChunks {
        runtime: Arc::clone(runtime),
    });
    let use_cases =
        Arc::clone(runtime) as Arc<dyn datazen::execution::application::ConnectionUseCases>;
    let ctx = crate::host_request_context().clone();
    let response = commit_changes(
        driver.as_ref(),
        request,
        &facts,
        &columns,
        manual_handle,
        use_cases,
        artifacts,
        ctx,
    )
    .await
    .map_err(|error| error.to_string())?;
    Ok(response.affected_rows as u32)
}

/// Run one workflow through the shared engine over the live session (T8):
/// the definitions the registry holds, the four-method host above, and the
/// step report mapped into the UI's vocabulary.
async fn run_workflow_engine(
    workflows: &Arc<WorkflowRegistry>,
    repository: &Arc<dyn ConnectionRepository>,
    session: &Arc<Mutex<LiveSession>>,
    history: &crate::workflow_run_history::FileWorkflowRunHistory,
    target: &WorkflowRunTarget,
    mut variables: std::collections::BTreeMap<String, serde_json::Value>,
) -> Result<datazen_ui_api::NativeWorkflowRun, String> {
    use datazen::workflow::domain::model::StepStatus;
    use datazen::workflow::engine::executor::WorkflowExecutor;
    use datazen_ui_api::{StepStatus as UiStatus, WorkflowExecutionResult};

    let scope = crate::dashboards::host_scope();
    let definition = match target {
        WorkflowRunTarget::LegacyName(name) => workflows
            .list_definitions(&scope)
            .await
            .into_iter()
            .find(|definition| definition.name == *name)
            .ok_or_else(|| format!("no workflow {name}"))?,
        WorkflowRunTarget::SavedId(id) => {
            // Resolve only a unique visible record by stable ID. A hidden or
            // duplicate ID is not a second meaning for the selected workflow.
            use datazen::workflow::domain::model::WorkflowVisibility;
            let store = workflows.store();
            let mut records = store
                .list_workflows(&scope, WorkflowVisibility::User)?
                .into_iter()
                .filter(|record| record.id == *id);
            records
                .next()
                .ok_or("The selected workflow is no longer available.")?;
            if records.next().is_some()
                || store
                    .list_workflows(&scope, WorkflowVisibility::DashboardHidden)?
                    .iter()
                    .any(|other| other.id == *id)
            {
                return Err("Several workflow records have that ID; no workflow was run.".into());
            }
            workflows
                .get(&scope, id)
                .await
                .filter(|definition| definition.id == *id)
                .ok_or("The selected workflow is no longer available.")?
        }
    };
    let connection = {
        let session = session.lock().expect("the live session lock");
        if !session.is_open() {
            return Err("the live session is not open".into());
        }
        session.connection.clone()
    };
    let host = LiveWorkflowHost {
        session: Arc::clone(session),
        repository: Arc::clone(repository),
    };
    // Only currently declared parameters can bind into the production context.
    let bindings = definition
        .variables
        .iter()
        .filter_map(|definition| {
            variables
                .remove(&definition.name)
                .map(|value| (definition.name.clone(), value))
        })
        .collect();
    let result = WorkflowExecutor::execute(
        &definition,
        &host,
        connection.as_deref(),
        &serde_json::Value::Object(bindings),
    )
    .await
    .map_err(|error| error)?;
    // A failed step still has a real engine report. This port preserves it
    // alongside the previous compact summaries; neither triggers a second run.
    let summaries = result
        .steps
        .iter()
        .map(|step| WorkflowStepResult {
            step: step
                .sql_executed
                .clone()
                .unwrap_or_else(|| step.step_id.clone()),
            ok: step.status == StepStatus::Success,
            summary: match (&step.error, &step.result) {
                (Some(error), _) => error.clone(),
                (None, Some(value)) => {
                    if let Some(rows) = value.get("rows_count").and_then(|rows| rows.as_u64()) {
                        format!("{rows} rows")
                    } else {
                        value.to_string()
                    }
                }
                (None, None) => format!("{:?}", step.status),
            },
        })
        .collect();
    let steps = result
        .steps
        .into_iter()
        .map(|step| datazen_ui_api::StepExecutionResult {
            step_id: step.step_id,
            step_type: step.step_type,
            status: match step.status {
                StepStatus::Success => UiStatus::Success,
                StepStatus::Failed => UiStatus::Failed,
                StepStatus::Skipped => UiStatus::Skipped,
                StepStatus::TimedOut => UiStatus::TimedOut,
            },
            result: step.result,
            execution_time_ms: step.execution_time_ms,
            error: step.error,
            connection_name: step.connection_name,
            sql_executed: step.sql_executed,
        })
        .collect();
    let report = WorkflowExecutionResult {
        success: result.success,
        final_output: result.final_output,
        steps,
        total_time_ms: result.total_time_ms,
        error: result.error,
    };
    // The SQL may already have committed. Don't turn a history write failure
    // into a retryable operation failure or run the workflow twice.
    let workflow_id = definition.id;
    let history_run_id = match history.record(workflow_id.clone(), definition.name, report.clone())
    {
        Ok(id) => Some(id),
        Err(error) => {
            eprintln!("Could not record native workflow history: {error}");
            None
        }
    };
    Ok(datazen_ui_api::NativeWorkflowRun {
        summaries,
        report,
        workflow_id,
        history_run_id,
    })
}

async fn value_search_scan(
    session: &Arc<Mutex<LiveSession>>,
    value: &str,
    mode: &str,
) -> Result<Vec<ValueSearchHit>, String> {
    use datazen::services::value_search::{
        search_table_values, SearchMode, SearchTableValuesRequest,
    };
    let (driver, handle, database) = {
        let session = session.lock().expect("the live session lock");
        if !session.is_open() {
            return Err("the live session is not open".into());
        }
        let database = session
            .database
            .clone()
            .unwrap_or_else(|| local_db::CATALOG.into());
        (
            session.driver.clone().expect("the session driver"),
            session.handle.clone().expect("the session handle"),
            database,
        )
    };
    let mode = match mode {
        "contains" => SearchMode::Contains,
        "notContains" => SearchMode::NotContains,
        "exact" => SearchMode::Exact,
        "prefix" => SearchMode::Prefix,
        "suffix" => SearchMode::Suffix,
        other => return Err(format!("unknown value search mode '{other}'")),
    };
    let tables = driver
        .get_tables(&handle, &database, None)
        .await
        .map_err(|error| error.to_string())?;
    let mut hits = Vec::new();
    for table in &tables {
        let schema = driver
            .get_table_schema(&handle, &table.name, &database, None)
            .await
            .map_err(|error| error.to_string())?;
        for column in &schema.columns {
            let request = SearchTableValuesRequest {
                db_session_id: String::new(),
                table: table.name.clone(),
                columns: vec![column.name.clone()],
                value: value.to_owned(),
                mode: mode.clone(),
                database: Some(database.clone()),
                schema: table.schema.clone(),
            };
            let result = search_table_values(
                driver.as_ref(),
                &handle,
                &database,
                table.schema.as_deref(),
                &request,
            )
            .await
            .map_err(|error| error.to_string())?;
            if result.matches > 0 {
                hits.push(ValueSearchHit {
                    table: table.name.clone(),
                    column: column.name.clone(),
                    matches: result.matches,
                });
            }
        }
    }
    Ok(hits)
}

async fn run_query(
    runtime: &Arc<RuntimeConnectionUseCases>,
    backend: &crate::backend::HostSessionBackend,
    profiles: &Arc<crate::backend::HostProfiles>,
    session: &Arc<Mutex<LiveSession>>,
    sql: &str,
    source: Option<&LegacyWidgetSource<'_>>,
) -> Result<TablePage, String> {
    let stop = std::sync::atomic::AtomicBool::new(false);
    let mut unused_refusal = false;
    first_query_page(
        run_query_observed(
            runtime,
            profiles,
            session,
            sql,
            false,
            None,
            None,
            None,
            source,
            &stop,
            Some(live_query_command::QueryReadOnlyObservation {
                backend,
                owned: false,
                refused: &mut unused_refusal,
            }),
            None,
            |_| {},
        )
        .await
        .map(|(pages, _)| pages),
    )
    .map(|result| result.page)
}

fn first_query_page(
    result: Result<Vec<query_script::CollectedPage>, String>,
) -> Result<NativeQueryPage, String> {
    result?
        .into_iter()
        .next()
        .map(|result| result.page)
        .ok_or_else(|| "no query result page".into())
}

async fn run_query_observed(
    runtime: &Arc<RuntimeConnectionUseCases>,
    profiles: &Arc<crate::backend::HostProfiles>,
    session: &Arc<Mutex<LiveSession>>,
    sql: &str,
    script: bool,
    target: Option<&datazen_ui_api::NativeQueryDatabase>,
    configured_limit: Option<u32>,
    editor_handle: Option<&datazen::execution::SessionHandle>,
    legacy_widget_source: Option<&LegacyWidgetSource<'_>>,
    stop: &std::sync::atomic::AtomicBool,
    read_only: Option<live_query_command::QueryReadOnlyObservation<'_>>,
    published: Option<&mut Option<datazen_ui_api::NativePublishedQueryResults>>,
    note_execution: impl Fn(bool),
) -> Result<
    (
        Vec<query_script::CollectedPage>,
        Option<live_query_command::PublishedQueryArtifact>,
    ),
    String,
> {
    let (connection, database, dialect, writable) = {
        let session = session.lock().expect("the live session lock");
        // Check binding inside the same snapshot that supplies the actual
        // executor target; there is no check/re-read target gap.
        let report_database = legacy_widget_source
            .map(|source| source.target_database(&session))
            .transpose()?;
        if !session.is_open() {
            return Err("the live session is not open".into());
        }
        if session.kv_epoch.is_some() {
            return Err("SQL queries are not available in the KV workbench.".into());
        }
        let dialect = session.query_editor();
        let database = if let Some(database) = report_database {
            database
        } else if let Some(target) = target {
            if !session.allows_editor_query_database(target) {
                return Err("The selected query database is no longer available.".into());
            }
            Some(target.database.clone())
        } else {
            session.database.clone()
        };
        let writable = !session.read_only
            && session.driver.as_ref().is_some_and(|driver| {
                driver
                    .command_definitions()
                    .iter()
                    .any(|command| command.id == "get_table_schema")
            });
        (
            session.connection.clone().unwrap_or_default(),
            database,
            dialect,
            writable,
        )
    };
    let script_statements = if script {
        let editor = dialect.ok_or("This connection does not support running SELECT scripts.")?;
        Some(query_script::statements(editor, sql)?)
    } else {
        None
    };
    let page_count = script_statements.as_ref().map_or(1, Vec::len);
    // Read one extra published row to prove truncation. Neither driver
    // rewrites authored SQL for this opt-in editor output budget.
    let single_read = !script && query_script::single_read(dialect, sql);
    let display_limit = configured_limit.filter(|_| single_read);
    let probe = display_limit.and_then(|rows| rows.checked_add(1));
    let mut pages = query_script::ResultPages::new(page_count, script, display_limit, single_read);
    let retain = editor_handle.is_none()
        && writable
        && !script
        && datazen::execution::application::result_mapping::result_relation_candidate(sql)
            .is_some();
    let mut artifact = live_query_command::consume_query_command(
        runtime,
        profiles,
        connection,
        database,
        "query",
        sql,
        probe,
        retain,
        editor_handle,
        stop,
        read_only,
        published,
        note_execution,
        |output| pages.push(output),
    )
    .await?;
    let pages = pages.finish();
    if !pages.as_ref().is_ok_and(|pages| {
        pages.first().is_some_and(|result| {
            result.truncated_to.is_none() && !result.page.page.rows.is_empty()
        })
    }) {
        if let Some(write) = artifact.as_mut().and_then(|artifact| artifact.write.take()) {
            live_query_command::close_result_session(runtime, write.binding.handle).await;
        }
    }
    if let Some(artifact) = &mut artifact {
        artifact.dashboard_eligible = single_read;
    }
    let mut pages = pages?;
    if let Some(authored) = script_statements {
        for (page, expected) in pages.iter_mut().zip(authored) {
            // Store a dashboard recipe only when the authored ordinal and
            // the provider's row receipts agree on the exact statement.
            page.observed_sql = page
                .observed_sql
                .take()
                .filter(|sql| sql == &expected && query_script::single_read(dialect, sql));
        }
    }
    Ok((pages, artifact))
}

/// Take the persisted app setting as part of this job's snapshot. Unknown or
/// absent settings retain the existing driver policy; reading never writes.
fn native_table_default_order(document: &serde_json::Value) -> NativeTableDefaultOrder {
    use datazen_ui_api::DefaultTableSort;
    match effective_native_default_table_sort(document) {
        DefaultTableSort::PrimaryKeyAsc => NativeTableDefaultOrder::Driver,
        DefaultTableSort::PrimaryKeyDesc => NativeTableDefaultOrder::SinglePrimaryKeyDescending,
        DefaultTableSort::None => NativeTableDefaultOrder::Unordered,
    }
}

fn effective_native_default_table_sort(
    document: &serde_json::Value,
) -> datazen_ui_api::DefaultTableSort {
    use datazen_ui_api::DefaultTableSort;
    document
        .get("defaultTableSort")
        .and_then(serde_json::Value::as_str)
        .and_then(DefaultTableSort::from_wire)
        .unwrap_or(DefaultTableSort::PrimaryKeyAsc)
}

fn effective_native_row_count_mode(
    document: &serde_json::Value,
) -> datazen_ui_api::types::RowCountMode {
    use datazen_ui_api::types::RowCountMode;
    document
        .get("rowCountMode")
        .and_then(serde_json::Value::as_str)
        .and_then(RowCountMode::from_wire)
        .unwrap_or(RowCountMode::Auto)
}

fn native_requested_row_count(
    mode: datazen_ui_api::types::RowCountMode,
) -> Option<datazen_driver_api::CountStrategy> {
    use datazen_driver_api::CountStrategy;
    use datazen_ui_api::types::RowCountMode;
    match mode {
        // The native catalog has no qualified table-size observation yet.
        // Automatic uses the driver's declared/fallback strategy, not a
        // guessed size or an extra count to decide whether to count.
        RowCountMode::Auto => None,
        RowCountMode::Exact => Some(CountStrategy::Exact),
        RowCountMode::Estimated => Some(CountStrategy::Estimated),
        RowCountMode::None => Some(CountStrategy::Unsupported),
    }
}

// What one setting write does to the document's ui object (L1): the
// scalar settings set one flat key verbatim; a layout size sets a key
// inside the layout sub-object.
enum UiWrite {
    Scalar(&'static str, serde_json::Value),
    AppPreference(&'static str, serde_json::Value),
    Layout(String, u32),
}

fn ui_write(setting: &datazen_ui_api::Setting) -> UiWrite {
    match setting {
        datazen_ui_api::Setting::Theme { dark } => {
            UiWrite::Scalar("themeDark", serde_json::json!(dark))
        }
        datazen_ui_api::Setting::ThemeMode { mode } => {
            UiWrite::Scalar("themeMode", serde_json::json!(mode))
        }
        datazen_ui_api::Setting::ThemePack { pack_id } => {
            UiWrite::Scalar("themePackId", serde_json::json!(pack_id))
        }
        datazen_ui_api::Setting::BuiltinLanguage { locale } => {
            UiWrite::Scalar("language", serde_json::json!(locale.code()))
        }
        datazen_ui_api::Setting::EditorFontSize { points } => {
            // React stores this exact name at app-settings level, not in Rune's UI bag.
            UiWrite::AppPreference("editorFontSize", serde_json::json!(points))
        }
        datazen_ui_api::Setting::EditorFontFamily { family } => {
            UiWrite::AppPreference("editorFontFamily", serde_json::json!(family.css_family()))
        }
        datazen_ui_api::Setting::EditorCompletionQuotePolicy { policy } => UiWrite::AppPreference(
            "editorCompletionQuotePolicy",
            serde_json::json!(policy.as_wire()),
        ),
        datazen_ui_api::Setting::EditorCompletionIncludeTablePrefix { enabled } => {
            UiWrite::AppPreference(
                "editorCompletionIncludeTablePrefix",
                serde_json::json!(enabled),
            )
        }
        datazen_ui_api::Setting::ContextDir { path } => {
            UiWrite::AppPreference("contextDir", serde_json::json!(path))
        }
        datazen_ui_api::Setting::SqlSyntaxTheme { theme } => {
            UiWrite::AppPreference("sqlSyntaxTheme", serde_json::json!(theme.id()))
        }
        datazen_ui_api::Setting::TablePageSize { rows } => {
            UiWrite::Scalar("tablePageSize", serde_json::json!(rows))
        }
        datazen_ui_api::Setting::QueryMaxRows { rows } => {
            UiWrite::Scalar("queryMaxRows", serde_json::json!(rows))
        }
        datazen_ui_api::Setting::Layout { key, value } => UiWrite::Layout(key.clone(), *value),
    }
}

#[cfg(feature = "native-sql-formatter")]
fn native_new_query_conflicts_with_format(
    new_query: datazen_ui_api::NativeNewQueryShortcut,
    format: Option<&str>,
) -> bool {
    use datazen_ui_api::{to_shortcut_hook_format, NativeNewQueryShortcut};
    if new_query == NativeNewQueryShortcut::ModN {
        return false;
    }
    let new_query = rune::Chord::parse(&to_shortcut_hook_format(new_query.wire()));
    let format = format.and_then(|wire| rune::Chord::parse(&to_shortcut_hook_format(wire)).ok());
    matches!((new_query, format), (Ok(a), Some(b)) if a.same_keys(&b, rune::KeyPlatform::current()))
}

/// Default for the ordinary New Connection form, which has no explicit pool
/// size field. Do not call this for imported/edited configs or live resources.
fn new_profile_pool_default(engine: &str, settings: &serde_json::Value) -> Option<u32> {
    // Only these two linked canonical drivers have audited direct-pool
    // consumers. Resource capabilities describe leased/fixed purposes, not
    // the direct connect config knob; do not infer this from a pooled budget.
    datazen_driver_api::driver_server_profile(engine)?;
    stored_pool_default(settings).ok().flatten()
}

fn seed_new_profile_pool_default(
    config: &mut datazen_driver_api::ConnectionConfig,
    data_dir: &Path,
) {
    if datazen_driver_api::driver_server_profile(&config.database_type).is_none() {
        return;
    }
    let file =
        crate::settings::FileSettingsRepository::open(&crate::settings::settings_path(data_dir));
    if let Ok(document) = file.strict_document() {
        if let Some(size) = new_profile_pool_default(&config.database_type, &document) {
            config.max_pool_size = size;
        }
    }
}

fn stored_pool_default(settings: &serde_json::Value) -> Result<Option<u32>, &'static str> {
    let document = settings.as_object().ok_or("Invalid settings document.")?;
    stored_pool_default_from_map(document)
}

fn stored_pool_default_from_map(
    document: &serde_json::Map<String, serde_json::Value>,
) -> Result<Option<u32>, &'static str> {
    let nested = match document.get("execution") {
        Some(execution) => execution
            .as_object()
            .ok_or("Invalid execution settings.")?
            .get("connectionPoolSize"),
        None => None,
    };
    Ok(nested
        .or_else(|| document.get("connectionPoolSize"))
        .and_then(serde_json::Value::as_u64)
        .filter(|size| (1..=100).contains(size))
        .map(|size| size as u32))
}

fn update_pool_default(
    document: &mut serde_json::Map<String, serde_json::Value>,
    expected: u32,
    size: u32,
) -> Result<(), &'static str> {
    if !(1..=100).contains(&size) {
        return Err("Enter a whole number from 1 to 100.");
    }
    if stored_pool_default_from_map(document)?.unwrap_or(10) != expected {
        return Err("The connection pool default changed. Close this editor and reopen it.");
    }
    let target = if document.contains_key("execution") {
        document
            .get_mut("execution")
            .and_then(serde_json::Value::as_object_mut)
            .ok_or("Invalid execution settings.")?
    } else {
        document
    };
    target.insert("connectionPoolSize".into(), serde_json::json!(size));
    Ok(())
}

#[cfg(test)]
mod new_profile_pool_default_tests;

fn effective_native_select_limit(
    settings: &serde_json::Value,
) -> datazen_ui_api::NativeSelectLimit {
    // The current SQLite and PostgreSQL publication cap admits one extra
    // row for the truncation probe. Keep the existing 1..=10000 display
    // range, including for top-level values imported from React.
    fn valid(value: Option<&serde_json::Value>) -> Option<u32> {
        value
            .and_then(serde_json::Value::as_u64)
            .and_then(|rows| u32::try_from(rows).ok())
            .filter(|rows| {
                (datazen_ui_api::Setting::QueryMaxRows { rows: *rows })
                    .validate()
                    .is_ok()
            })
    }

    let explicit = settings
        .get("limitSelectResults")
        .and_then(serde_json::Value::as_bool);
    let native = valid(settings.get("ui").and_then(|ui| ui.get("queryMaxRows")));
    let effective_rows = match explicit {
        Some(false) => None,
        Some(true) => native
            .or_else(|| valid(settings.get("queryResultLimit")))
            .or(Some(datazen_ui_api::DEFAULT_QUERY_RESULT_LIMIT as u32)),
        None => native,
    };
    datazen_ui_api::NativeSelectLimit {
        explicit,
        effective_rows,
    }
}

fn native_safe_mode(settings: &serde_json::Value) -> bool {
    settings
        .get("safeMode")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true)
}

impl LiveAdapter {
    // Linux only: other platforms do not yet have a verified real gate.
    #[cfg(target_os = "linux")]
    fn commit_basic_dashboard_sql_draft(
        &mut self,
        lease: &datazen_ui_api::native_dashboard_widget_edit::LeaseId,
        title: &str,
        query: &str,
    ) -> Result<u64, String> {
        if title.trim().is_empty() {
            return Err("a widget needs a title".into());
        }
        if query.trim().is_empty() {
            return Err("a widget needs SQL".into());
        }
        let live = self.session.lock().map_err(|_| "SQL session unavailable")?;
        let draft = self
            .basic_dashboard_sql_preflight
            .as_mut()
            .filter(|draft| &draft.lease == lease)
            .ok_or("report draft is no longer current")?;
        let owner = QueuedSqlAdmission::snapshot(&live);
        let namespace = draft
            .databases
            .default
            .as_ref()
            .ok_or("Select a database for this report.")?;
        let current_namespace = live
            .dashboard_databases
            .contains(namespace)
            .then_some(namespace.as_str());
        if !same_basic_dashboard_sql_source(
            &draft.session,
            namespace,
            draft.profile_revision,
            owner.as_ref(),
            current_namespace,
            self.profiles.revision_of(&draft.session.connection),
        ) {
            return Err("report draft source changed".into());
        }
        // No recipe writes until the exact board is revalidated with the gate held.
        // Busy/stale preflight retains the draft. After entering the two-file
        // write, consume it even on error: retry could create another orphan.
        self.dashboard_store
            .stock_add_hold_writer(&mut draft.board)
            .map_err(|e| format!("dashboard save preflight failed: {e}"))?;
        let draft = self
            .basic_dashboard_sql_preflight
            .take()
            .ok_or("report draft is no longer current")?;
        let board_id = draft.board.board_id().to_owned();
        let host = crate::dashboards::HostWidgets::new(
            Arc::clone(&self.workflows),
            Arc::clone(&self.dashboard_store),
        )
        .with_report_database(draft.databases.default)
        .with_stock_add(draft.board);
        let result = futures_executor::block_on(create_widget_from_sql(
            &crate::dashboards::host_scope(),
            &host,
            &board_id,
            &draft.session.connection,
            query,
            Some(title.trim().to_owned()),
            if board_id == crate::dashboards::DEFAULT_DASHBOARD_ID {
                crate::dashboards::form_view_mode()
            } else {
                ViewMode::Table
            },
            None,
        ))
        .map_err(|error| error.to_string());
        drop(host);
        drop(live);
        result.map(|saved| crate::dashboards::widget_ui_id(&saved.widget.id))
    }

    #[cfg(all(target_os = "linux", feature = "native-basic-dashboard-drawer"))]
    fn prepare_selected_basic_dashboard_sql_draft(
        &mut self,
        board_id: &str,
    ) -> Result<
        datazen_ui_api::native_dashboard_widget_edit::LeaseId,
        datazen_ui_api::native_dashboard_widget_edit::Error,
    > {
        use datazen_ui_api::native_dashboard_widget_edit::Error;
        let board = self
            .dashboard_store
            .selected_basic_add_lease(board_id)
            .map_err(|_| Error::Unavailable)?;
        self.prepare_basic_dashboard_sql_draft_for_lease(board)
    }

    fn prepare_basic_dashboard_sql_draft_for_lease(
        &mut self,
        board: crate::dashboards::stock_sql_add::BoardLease,
    ) -> Result<
        datazen_ui_api::native_dashboard_widget_edit::LeaseId,
        datazen_ui_api::native_dashboard_widget_edit::Error,
    > {
        use datazen_ui_api::native_dashboard_widget_edit::{Error, LeaseId};
        if self.basic_dashboard_sql_preflight.is_some() {
            return Err(Error::Refused);
        }
        let live = self.session.lock().map_err(|_| Error::Unavailable)?;
        let session = QueuedSqlAdmission::snapshot(&live)
            .filter(|owner| !owner.connection.trim().is_empty())
            .ok_or(Error::Unavailable)?;
        let databases = live.report_database_options();
        if databases.names.is_empty() {
            return Err(Error::Unavailable);
        }
        let profile_revision = self.profiles.revision_of(&session.connection);
        let lease = LeaseId::from_host_id(uuid::Uuid::new_v4().to_string());
        self.basic_dashboard_sql_preflight = Some(BasicDashboardSqlPreflight {
            lease: lease.clone(),
            board,
            session,
            databases,
            profile_revision,
        });
        Ok(lease)
    }

    fn save_scoped_shortcut(
        &mut self,
        action: &'static str,
        binding: Option<&str>,
    ) -> Result<(), String> {
        use datazen::settings::domain::SettingsRepositoryError;

        let repository = crate::settings::FileSettingsRepository::open(
            &crate::settings::settings_path(&self.data_dir),
        );
        #[cfg(feature = "native-sql-formatter")]
        let formatter_available = self.native_sql_formatter.is_some();
        let mut cache = self
            .settings_document
            .lock()
            .map_err(|_| "the settings lock")?;
        // Validate and save both against one strict, locked document. Keep
        // user-facing collisions separate from the repository error wrapper.
        let mut rejection = None;
        let stored = repository
            .update_strict(|object| {
                let outcome = (|| -> Result<(), &'static str> {
                    #[cfg(feature = "native-sql-formatter")]
                    if formatter_available {
                        use datazen_ui_api::NativeNewQueryShortcut as Binding;
                        if action == "newQuery" {
                            let choice = binding
                                .and_then(Binding::from_wire)
                                .ok_or("Invalid New Query shortcut")?;
                            if native_new_query_conflicts_with_format(
                                choice,
                                live_sql_format::effective_shortcut(&serde_json::Value::Object(
                                    object.clone(),
                                ))
                                .as_deref(),
                            ) {
                                return Err("Shortcut already assigned to Format SQL");
                            }
                        } else if action == "formatSql" {
                            // Check the current on-disk choice before saving, not a stale
                            // process snapshot. Resetting Format can also restore a chord.
                            let mut proposed = serde_json::Value::Object(object.clone());
                            let custom = proposed
                                .as_object_mut()
                                .ok_or("the settings document is not an object")?
                                .entry("customKeymap")
                                .or_insert_with(|| serde_json::json!({}))
                                .as_object_mut()
                                .ok_or("customKeymap is not an object")?;
                            let choice = custom
                                .get("newQuery")
                                .and_then(serde_json::Value::as_str)
                                .and_then(Binding::from_wire)
                                .unwrap_or_default();
                            if let Some(binding) = binding {
                                custom.insert("formatSql".into(), serde_json::json!(binding));
                            } else {
                                custom.remove("formatSql");
                            }
                            if native_new_query_conflicts_with_format(
                                choice,
                                live_sql_format::effective_shortcut(&proposed).as_deref(),
                            ) {
                                return Err("Shortcut already assigned to New Query");
                            }
                        }
                    }
                    let custom = object
                        .entry("customKeymap")
                        .or_insert_with(|| serde_json::json!({}))
                        .as_object_mut()
                        .ok_or("customKeymap is not an object")?;
                    if let Some(binding) = binding {
                        custom.insert(action.into(), serde_json::json!(binding));
                    } else {
                        custom.remove(action);
                    }
                    Ok(())
                })();
                rejection = outcome.err();
                outcome
            })
            .map_err(|error| {
                if let Some(message) = rejection {
                    return message.to_owned();
                }
                match &error {
                    SettingsRepositoryError::BackendUnavailable(message)
                        if message == "The settings file is not an object" =>
                    {
                        "the settings document is not an object".to_owned()
                    }
                    _ => error.to_string(),
                }
            })?;
        *cache = stored;
        Ok(())
    }

    fn enqueue_query(
        &mut self,
        generation: u32,
        sql: String,
        history_sql: Option<String>,
        script: bool,
        scope: Option<ScopedQuery>,
        session: QueuedSqlAdmission,
    ) -> bool {
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let configured_limit = self
            .settings_document
            .lock()
            .ok()
            .and_then(|settings| effective_native_select_limit(&settings).effective_rows);
        let job = HostJob::RunQuery {
            generation,
            session,
            sql,
            history_sql,
            stop: Arc::clone(&stop),
            script,
            scope,
            configured_limit,
        };
        let sent = self.send_job(job);
        if sent {
            self.query_stops.insert(generation, stop);
        }
        sent
    }

    fn lock_connection_tunnel_preset(
        &self,
        preset: &str,
        config: &datazen_driver_api::ConnectionConfig,
    ) -> Result<(std::fs::File, datazen_driver_api::TunnelKind), String> {
        if !self.supports_native_ssh_connection(&config.database_type) {
            return Err("This database driver does not support Native tunnel forwarding.".into());
        }
        self.tunnels.lock_preset(preset, config)
    }

    fn save_saved_connection_form(
        &mut self,
        id: &str,
        token: &str,
        draft: &ConnectionDraft,
        options: &datazen_ui_api::SavedConnectionOptions,
        inline: Option<datazen_ui_api::NativeInlineTunnel>,
    ) -> Result<(), String> {
        let (_, _, stamp) = self
            .edit_review
            .as_ref()
            .filter(|(owner, current, _)| owner == id && current == token)
            .ok_or_else(|| "The connection edit is no longer current.".to_owned())?;
        if draft.name.trim().is_empty() || draft.name.chars().any(char::is_control) {
            return Err("Enter a valid connection name.".into());
        }
        let uses_file_path = self.connection_uses_file_path(&draft.engine);
        let mut fields =
            saved_connection_draft_record(draft, id.to_owned(), &options.port, 30, uses_file_path)
                .map_err(|error| match error {
                    ConnectionProbeError::MissingAddress if uses_file_path => {
                        "a database file path is required"
                    }
                    ConnectionProbeError::MissingAddress => "host is required",
                    _ => "the port must be between 1 and 65535",
                })?;
        let _catalog_lock = options
            .tunnel_preset
            .as_deref()
            .map(|preset| self.lock_connection_tunnel_preset(preset, &fields))
            .transpose()?;
        crate::store::connection_edit::apply_saved_options(&mut fields, options);
        fields.tunnel_kind = _catalog_lock.as_ref().map(|(_, kind)| *kind);
        if let Some(tunnel) = inline {
            if !self.supports_native_ssh_connection(draft.engine.trim()) {
                return Err("This database engine cannot use the tunnel.".into());
            }
            inline_tunnel::apply(&mut fields, tunnel);
        }
        self.rename_repository
            .as_ref()
            .ok_or_else(|| "Connection editing is unavailable.".to_owned())?
            .edit_connection(*stamp, fields, options.clear_saved_password)
            .map_err(|error| error.to_string())?;
        let queued = self.jobs.lock().is_ok_and(|jobs| {
            jobs.send(HostJob::RetireEditedConnection { id: id.to_owned() })
                .is_ok()
        });
        if !queued {
            tracing::warn!("The saved connection could not be queued for retirement");
        }
        self.cancel_saved_connection_edit(id, token);
        Ok(())
    }

    fn save_connection_with_options(
        &mut self,
        draft: &ConnectionDraft,
        kv: Option<&datazen_ui_api::native_kv::KvConnectionOptions>,
        tunnel_preset: Option<&str>,
        inline: Option<datazen_ui_api::NativeInlineTunnel>,
    ) -> Result<(), String> {
        // E5: the form's six fields land as one config through the
        // connection use case. The store's save seals the password (T10)
        // before the file ever sees it; the engine must be one the host's
        // registry admitted — linked means offered, anything else is a
        // hard error by construction and gets its sentence here too.
        let engine = draft.engine.trim();
        let engines = self.registry.available_types();
        if !engines.iter().any(|linked| linked == engine) {
            return Err(format!(
                "the host links {} — '{engine}' is not among them",
                engines.join(", ")
            ));
        }
        let scope = crate::host_connection_scope();
        let existing = futures_executor::block_on(self.service.list_plain(&scope))
            .map_err(|error| error.to_string())?;
        let id = draft.available_id(existing.iter().map(|profile| profile.id.as_str()), || {
            "connection".into()
        });
        drop(existing);
        let mut config =
            connection_draft_record(draft, id, 30, self.connection_uses_file_path(engine))?;
        let _catalog_lock = tunnel_preset
            .map(|preset| self.lock_connection_tunnel_preset(preset, &config))
            .transpose()?;
        if let Some((preset, (_, kind))) = tunnel_preset.zip(_catalog_lock.as_ref()) {
            config.tunnel_id = Some(preset.to_owned());
            config.tunnel_kind = Some(*kind);
        }
        if let Some(tunnel) = inline {
            if !self.supports_native_ssh_connection(engine) {
                return Err("This database engine cannot use the tunnel.".into());
            }
            inline_tunnel::apply(&mut config, tunnel);
        }
        seed_new_profile_pool_default(&mut config, &self.data_dir);
        if let Some(options) = kv {
            native_kv::apply_connection_options(&mut config, options)?;
        }
        futures_executor::block_on(self.service.save(&scope, config))
            .map_err(|error| error.to_string())
    }
}

impl LiveAdapter {
    fn enqueue_connection_probe(
        &self,
        request_id: u64,
        config: datazen_driver_api::ConnectionConfig,
    ) -> Result<(), ConnectionProbeError> {
        self.jobs
            .lock()
            .map_err(|_| ConnectionProbeError::Unavailable)?
            .send(HostJob::ProbeConnection { request_id, config })
            .map_err(|_| ConnectionProbeError::Unavailable)
    }

    fn open_migration_window_port(
        &self,
        tool: live_sync_child::Tool,
    ) -> Option<Box<dyn DesktopAdapter>> {
        let worker = self.jobs.lock().ok()?.clone();
        if worker.is_closed() {
            return None;
        }
        let profiles =
            futures_executor::block_on(self.service.list_redacted(&crate::host_connection_scope()))
                .ok()?
                .into_iter()
                .filter(|config| tool.supports_engine(&config.database_type))
                .map(|config| ConnectionProfile {
                    id: config.id,
                    name: config.name,
                    engine: config.database_type,
                    host: None,
                })
                .collect();
        let mut port = live_sync_child::Port::new(
            worker,
            profiles,
            self.read_ui_settings().unwrap_or_default(),
            self.data_dir.clone(),
            tool,
        );
        if tool == live_sync_child::Tool::Transfer {
            port = port.with_sql_file_dialects(futures_executor::block_on(
                live_transfer_sql_file::dialects(&self.registry),
            ));
        }
        if tool == live_sync_child::Tool::Sync {
            port = port.with_data_sync_explanation(self.data_dir.clone());
        }
        Some(Box::new(port))
    }
}

#[cfg(unix)]
fn enqueue_query_retention(
    jobs: &Mutex<tokio::sync::mpsc::UnboundedSender<HostJob>>,
    owner: datazen_ui_api::native_query_retention::Owner,
    request: datazen_ui_api::native_query_retention::Request,
    reply: crate::history::query_retention_worker::Reply,
) -> Result<(), datazen_ui_api::native_query_retention::Error> {
    use datazen_ui_api::native_query_retention::Error;
    use std::sync::TryLockError;
    jobs.try_lock()
        .map_err(|error| match error {
            TryLockError::WouldBlock => Error::Busy,
            TryLockError::Poisoned(_) => Error::Unavailable,
        })?
        .send(HostJob::QueryRetention(owner, request, reply))
        .map_err(|_| Error::Unavailable)
}

#[cfg(target_os = "linux")]
fn enqueue_combined_retention(
    jobs: &Mutex<tokio::sync::mpsc::UnboundedSender<HostJob>>,
    owner: datazen_ui_api::native_combined_retention::Owner,
    request: datazen_ui_api::native_combined_retention::Request,
    reply: crate::history::combined_retention_worker::Reply,
) -> Result<(), datazen_ui_api::native_combined_retention::Error> {
    use datazen_ui_api::native_combined_retention::Error;
    use std::sync::TryLockError;
    jobs.try_lock()
        .map_err(|error| match error {
            TryLockError::WouldBlock => Error::Busy,
            TryLockError::Poisoned(_) => Error::Unavailable,
        })?
        .send(HostJob::CombinedRetention(owner, request, reply))
        .map_err(|_| Error::Unavailable)
}

#[cfg(all(test, unix))]
#[test]
fn query_retention_transport_busy_does_not_queue_and_same_owner_can_retry() {
    use datazen_ui_api::native_query_retention::{Error, Nonce, Owner, Request};
    let (jobs, mut inbox) = tokio::sync::mpsc::unbounded_channel();
    let jobs = Mutex::new(jobs);
    let owner = Owner {
        surface: datazen_ui_api::native_query_retention::Surface::Settings,
        epoch: 3,
        operation_serial: 9,
    };
    let cancel = Request::Cancel {
        nonce: Some(Nonce::from_host_bytes([5; 16])),
    };
    let guard = jobs.lock().unwrap();
    let (reply, _) = std::sync::mpsc::channel();
    assert_eq!(
        enqueue_query_retention(&jobs, owner, cancel.clone(), reply),
        Err(Error::Busy)
    );
    assert!(matches!(
        inbox.try_recv(),
        Err(tokio::sync::mpsc::error::TryRecvError::Empty)
    ));
    drop(guard);
    let (reply, _receive) = std::sync::mpsc::channel();
    assert_eq!(
        enqueue_query_retention(&jobs, owner, cancel.clone(), reply),
        Ok(())
    );
    let Ok(HostJob::QueryRetention(queued_owner, queued_request, _)) = inbox.try_recv() else {
        panic!("the retried cancellation should be queued once");
    };
    assert_eq!(queued_owner, owner);
    assert_eq!(queued_request, cancel);
    assert!(matches!(
        inbox.try_recv(),
        Err(tokio::sync::mpsc::error::TryRecvError::Empty)
    ));
    drop(inbox);
    let (reply, _receive) = std::sync::mpsc::channel();
    assert_eq!(
        enqueue_query_retention(&jobs, owner, cancel, reply),
        Err(Error::Unavailable)
    );
}

enum DashboardTitleLease {
    Existing(crate::dashboards::native_widget_edit::TitleLease),
    #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
    Legacy(legacy_dashboard_report::TitleJob),
}

impl LiveAdapter {
    fn edit_retained_dashboard_presentation(
        &mut self,
        lease_id: datazen_ui_api::native_dashboard_widget_edit::LeaseId,
        title: &str,
        config: &datazen_ui_api::ChartConfig,
        display: datazen_ui_api::native_dashboard_workflow_widget::ProjectionDisplay,
    ) -> Result<
        datazen_ui_api::NativeDashboardQueryChartConfigOutcome,
        datazen_ui_api::NativeDashboardQueryChartConfigUpdateError,
    > {
        use datazen_ui_api::native_dashboard_widget_edit::Source;
        use datazen_ui_api::{
            NativeDashboardQueryChartConfigOutcome as Outcome,
            NativeDashboardQueryChartConfigUpdateError as Error,
        };
        if !self.dashboard_widget_title.as_ref().is_some_and(|(id, l)| {
            *id == lease_id
                && matches!(l, DashboardTitleLease::Existing(l)
                if matches!(&l.target.source, Source::QueryChart { .. }))
        }) {
            return Err(Error::Stale);
        }
        let Some((_, DashboardTitleLease::Existing(lease))) = self.dashboard_widget_title.take()
        else {
            return Err(Error::Stale);
        };
        let widget = lease.target.widget_id.clone();
        let result = self.dashboard_store.edit_retained_presentation(
            lease,
            title,
            config,
            display,
            |source| {
                self.verify_retained_dashboard_view_artifact(source)
                    .is_some()
            },
        )?;
        if matches!(result, Outcome::Updated { .. }) {
            self.query_dashboard.forget_chart(&widget);
        }
        Ok(result)
    }
}

mod ports;

impl DesktopAdapter for LiveAdapter {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        self.enqueue_job(job)
    }

    fn poll_jobs(&mut self) -> Vec<AdapterDelivery> {
        self.structure_fk_sidecars.clear();
        let answers = self.answers.lock().expect("the answer channel");
        let mut deliveries = Vec::new();
        while let Ok(answer) = answers.try_recv() {
            match answer {
                Deliver(delivery) => deliveries.push(delivery),
                #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                HostAnswer::RetainedTableTimeDisplay { request, result } => {
                    let generation = request.owner.read_generation;
                    let (page, proof) = self.time_display.offer(&self.session, &request, result);
                    deliveries.push(AdapterDelivery::NativeTableTimeDisplay {
                        generation,
                        page,
                        proof,
                    });
                }
                HostAnswer::Structure {
                    generation,
                    table,
                    structure,
                    fk_actions,
                } => {
                    // A duplicate consumes the slot instead of guessing
                    // which of two answers it belongs to.
                    self.structure_fk_sidecars
                        .entry((generation, table.clone()))
                        .and_modify(|sidecar| *sidecar = None)
                        .or_insert(fk_actions);
                    deliveries.push(AdapterDelivery::StructureRead {
                        generation,
                        table,
                        structure,
                    });
                }
                #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
                HostAnswer::NativeLegacyDashboardReportRan(answer) => {
                    if self.legacy_report_pending
                        && answer.job.request.generation == self.legacy_report_generation
                    {
                        self.legacy_report_pending = false;
                        let (request, result) = answer.finish(self);
                        deliveries.push(AdapterDelivery::NativeLegacyDashboardReportRan {
                            request,
                            result,
                        });
                    }
                }
                #[cfg(all(
                    target_os = "linux",
                    feature = "native-legacy-dashboard-report",
                    feature = "native-workflow-widget-run"
                ))]
                HostAnswer::NativeIntegerTableRan(answer) => {
                    if self.integer_table_reply.0 {
                        self.integer_table_reply.1 = Some(answer);
                    }
                }
                HostAnswer::WidgetBars {
                    generation,
                    id,
                    bars,
                    alert_fired,
                } => {
                    self.query_dashboard
                        .accept_bar_alert(id, generation, alert_fired);
                    deliveries.push(AdapterDelivery::WidgetBarsRead {
                        generation,
                        id,
                        bars,
                    });
                }
                HostAnswer::QueryExplained { generation, result } => {
                    self.query_stops.remove(&generation);
                    deliveries.push(AdapterDelivery::QueryExplained { generation, result });
                }
                HostAnswer::QueryScriptPages { generation, pages } => {
                    self.query_stops.remove(&generation);
                    deliveries.push(AdapterDelivery::QueryScriptPages { generation, pages });
                }
                HostAnswer::QueryPage {
                    generation,
                    page,
                    execution_stats,
                    artifact,
                    published,
                    native_block_reason,
                } => {
                    let stop = self.query_stops.remove(&generation);
                    let native_block_reason = native_block_reason.filter(|reason| {
                        use std::sync::atomic::Ordering;
                        stop.as_ref()
                            .is_some_and(|stop| !stop.load(Ordering::Acquire))
                            && self
                                .session
                                .lock()
                                .is_ok_and(|live| query_block_owner_matches(&live, reason))
                    });
                    deliveries.push(AdapterDelivery::QueryPage {
                        generation,
                        page,
                        execution_stats,
                        artifact,
                        published,
                        native_block_reason,
                    });
                }
            }
        }
        deliveries
    }

    fn host_job_progress(&self, job: u64) -> Option<ProgressSnapshot> {
        self.host_jobs.progress(job)
    }

    fn stop_host_job(&self, job: u64) -> Result<(), String> {
        self.host_jobs.stop(job)
    }
}

#[cfg(test)]
mod tests;

/// Test-only helpers shared with the backend module's tests.
#[cfg(test)]
pub(crate) mod test_support;

#[path = "live/bound_structure.rs"]
mod bound_structure;
mod column_change;
mod column_stats;
mod create_table;
#[path = "live/index_change.rs"]
mod index_change;

#[path = "live/shortcut_reset.rs"]
mod shortcut_reset;
