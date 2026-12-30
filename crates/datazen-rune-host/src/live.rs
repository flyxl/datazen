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
use datazen::workflow::domain::error::WorkflowError;
use datazen::workflow::domain::model::{WorkflowDefinition, WorkflowStep, WorkflowVisibility};
use datazen_driver_api::filters::{FilterCondition, FilterOperator, SortCondition};
use datazen_driver_api::{ConnectionHandle, DatabaseDriver, TableType, Value as Cell};
use datazen_driver_bundle::file as local_db;
use datazen_driver_bundle::operations as ops;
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
mod toolbar_clear;
use live_table_targets::LiveTableTargets;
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
                                    tracing::warn!("Could not retire the removed {} connection", datazen_driver_bundle::key_value::NAME);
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
                                _ => Err(format!("This {} request belongs to an earlier activation.", datazen_driver_bundle::key_value::NAME)),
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
                                    || (ops::key_value(&driver.driver_type()) && !repo.kv_recent_default_eligible()))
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
                                    rows: rows.into_iter().map(|row| datazen_ui_api::ToolbarFavoriteRow {
                                        favorite: row.favorite, artifact: row.artifact, version: row.version,
                                    }).collect(),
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
            verified_file_nulls: false,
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
    let kv_route = ops::key_value(&config.database_type)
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
        tracing::warn!(
            "Could not retire the saved {} connection",
            datazen_driver_bundle::key_value::NAME
        );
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

/// The single-session host's form of the read port's runner: the command
/// runs inline on the session the host already holds — no submission tokens,
/// no polling, no artifact chunks, because there is no runtime facade in
/// front of the driver to go through. The output wraps the driver's command
/// result in the one `commandResult` chunk the read algorithm reads
/// (`data.results` for queries, `data.schema` for schema fetches), the same
/// shape the desktop and server runners publish from their runtimes.
struct SessionRunner {
    session: Arc<Mutex<LiveSession>>,
    pinned: Option<(Arc<dyn DatabaseDriver>, ConnectionHandle)>,
    verified_file_nulls: bool,
}

#[async_trait::async_trait]
impl TargetCommandRunner for SessionRunner {
    fn accepts_verified_sql_nulls(&self) -> bool {
        self.pinned.is_none() && self.verified_file_nulls
    }

    async fn run(
        &self,
        _context: &RequestContext,
        _binding: &TargetBinding,
        command: &str,
        mut input: serde_json::Value,
    ) -> Result<Vec<serde_json::Value>, ApiError> {
        let (driver, handle) = if let Some(binding) = &self.pinned {
            binding.clone()
        } else {
            let session = self.session.lock().expect("the live session lock");
            (
                session.driver.clone().ok_or_else(session_closed)?,
                session.handle.clone().ok_or_else(session_closed)?,
            )
        };
        if let Some(fields) = input.as_object_mut() {
            fields.remove(datazen_driver_api::VERIFIED_SQL_NULLS);
            if command == "query"
                && self.accepts_verified_sql_nulls()
                && local_db::supports(&driver.driver_type())
            {
                fields.insert(datazen_driver_api::VERIFIED_SQL_NULLS.into(), true.into());
            }
        }
        let result = driver
            .execute_command(&handle, command, input)
            .await
            .map_err(|error| ApiError::new(ApiErrorCode::ServiceUnavailable, error.to_string()))?;
        let mut data = result.data;
        if !self.accepts_verified_sql_nulls() || !local_db::supports(&driver.driver_type()) {
            if let Some(items) = data
                .get_mut("results")
                .and_then(serde_json::Value::as_array_mut)
            {
                for item in items {
                    if let Some(fields) = item.as_object_mut() {
                        fields.remove(datazen_driver_api::VERIFIED_SQL_NULLS);
                    }
                }
            }
        }
        Ok(vec![serde_json::json!({
            "kind": "commandResult",
            "data": data,
        })])
    }
}

fn session_closed() -> ApiError {
    ApiError::new(
        ApiErrorCode::ServiceUnavailable,
        "the live session is not open".to_string(),
    )
}

fn structured_conditions(
    quick: Option<ColumnFilter>,
    structured: Vec<datazen_ui_api::FilterCondition>,
) -> Result<Option<Vec<FilterCondition>>, String> {
    if !structured.is_empty() {
        // Both typed DTOs use the same camel-case operator/connector names and
        // scalar JSON values. Neither path accepts or assembles raw SQL.
        let wire = serde_json::to_value(structured).map_err(|e| e.to_string())?;
        return serde_json::from_value(wire)
            .map(Some)
            .map_err(|e| e.to_string());
    }
    Ok(quick.map(|f| {
        vec![FilterCondition {
            column: f.column,
            operator: FilterOperator::Contains,
            value: Cell::String(f.contains),
            connector: None,
        }]
    }))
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
        verified_file_nulls: false,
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
    let server_source = ops::server(&driver_type).is_some();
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
        verified_file_nulls: bound.is_none() && file_source,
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
    let (read, applied_plan) = read_native_table_page_with_plan(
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
    // N10: warm the structure cache — one schema read beside the page read,
    // both local-file speed, so the structure pages answer from memory.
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
        schemas
            .lock()
            .expect("the schema lock")
            .insert(table.to_owned(), schema);
    }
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
    // The driver's primary-key answer (N6): the commit batch addresses rows
    // by these names.
    let primary_key: Vec<String> = read
        .columns
        .iter()
        .filter(|column| column.is_primary_key)
        .map(|column| column.name.clone())
        .collect();
    let (columns, column_types): (Vec<String>, Vec<String>) = read
        .columns
        .into_iter()
        .map(|column| (column.name, column.data_type))
        .unzip();
    // Keep source type provenance before the existing UI text conversion.
    let cell_copy_kinds = if keep_cell_types {
        native_cell_presentation(&read.rows, allow_binary_preview)
    } else {
        Vec::new()
    };
    *export_receipt = Some(grid_export::Receipt {
        owner: datazen_ui_api::native_grid_export::Page {
            connection: export_context.connection_id.clone(),
            session: session_generation,
            generation,
            table: table.to_owned(),
            bound: bound.cloned(),
        },
        admission,
        context: export_context,
        filters: export_filters,
        sorts: export_sorts,
        order: default_order,
        headers: columns.clone(),
        primary_key: primary_key.first().cloned(),
        rows: read.rows.clone(),
    });
    Ok(NativeTablePage {
        applied_plan: applied_plan.map(|plan| datazen_ui_api::NativeAppliedTablePlan {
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
            rows: read
                .rows
                .into_iter()
                .map(|row| row.into_iter().map(cell_to_text).collect())
                .collect(),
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
                    // SQLite's query decoder emits array-shaped Value only for actual
                    // BLOB on this ordinary verified path, not for JSON-like text.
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
mod native_binary_preview_tests {
    use super::{native_cell_presentation, Cell};
    use datazen_ui_api::{
        NativeCellCopyKind::{BinaryPreview, Null, Text, Unsupported},
        NATIVE_BINARY_PREVIEW_CELL_BYTES as CAP, NATIVE_BINARY_PREVIEW_PAGE_BYTES as PAGE,
        NATIVE_BINARY_PREVIEW_PAGE_CELLS as CELLS,
    };

    #[test]
    fn only_genuine_finite_scalars_get_scalar_display_provenance() {
        let rows = vec![vec![
            Some(Cell::Integer(1)),
            Some(Cell::Bool(false)),
            Some(Cell::Float(1.25)),
            Some(Cell::Float(f64::NAN)),
            Some(Cell::String("1".into())),
            Some(Cell::Json(serde_json::json!(1))),
        ]];
        use datazen_ui_api::NativeCellCopyKind::Scalar;
        assert_eq!(
            native_cell_presentation(&rows, false)[0],
            [Scalar, Scalar, Scalar, Unsupported, Text, Unsupported]
        );
    }

    #[test]
    fn bounded_page_preserves_only_exact_whole_operating_bytes() {
        let rows = vec![vec![
            Some(Cell::Bytes(vec![0x00, 0x80, 0xff])),
            Some(Cell::Bytes(Vec::new())),
            Some(Cell::Null),
            Some(Cell::String("[0,128,255]".into())),
            None,
            Some(Cell::Json(serde_json::json!([0, 128, 255]))),
            Some(Cell::Bytes(vec![0; CAP + 1])),
        ]];
        let kinds = native_cell_presentation(&rows, true);
        assert!(matches!(&kinds[0][0], BinaryPreview(v) if v.as_ref() == &[0, 128, 255]));
        assert!(matches!(&kinds[0][1], BinaryPreview(v) if v.is_empty()));
        assert_eq!(
            &kinds[0][2..],
            &[Null, Text, Unsupported, Unsupported, Unsupported]
        );
        let disabled = native_cell_presentation(&rows, false);
        assert_eq!(&disabled[0][..4], &[Unsupported, Unsupported, Null, Text]);

        let full = vec![vec![Some(Cell::Bytes(vec![3; CAP])); PAGE / CAP + 1]];
        let kinds = native_cell_presentation(&full, true);
        assert_eq!(
            kinds[0]
                .iter()
                .filter(|k| matches!(k, BinaryPreview(_)))
                .count(),
            PAGE / CAP
        );
        assert_eq!(kinds[0].last(), Some(&Unsupported));
        let many = vec![vec![Some(Cell::Bytes(vec![])); CELLS + 1]];
        let kinds = native_cell_presentation(&many, true);
        assert_eq!(
            kinds[0]
                .iter()
                .filter(|k| matches!(k, BinaryPreview(_)))
                .count(),
            CELLS
        );
        assert_eq!(kinds[0].last(), Some(&Unsupported));
    }
}

/// One driver cell as the grid's text: null is the empty string, bytes land
/// as their lossy text, everything else its own display form.
fn cell_to_text(cell: Option<Cell>) -> String {
    match cell {
        None | Some(Cell::Null) => String::new(),
        Some(Cell::Bool(value)) => value.to_string(),
        Some(Cell::Integer(value)) => value.to_string(),
        Some(Cell::Float(value)) => value.to_string(),
        Some(Cell::String(value)) => value,
        Some(Cell::Bytes(bytes)) => String::from_utf8_lossy(&bytes).into_owned(),
        Some(Cell::Timestamp(value)) => value,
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

/// Run one SQL statement through the runtime (N7): `execute_at_target` in
/// owned-session mode — the runtime opens a session at the live connection's
/// target, executes the statement, and the artifacts carry the driver's rows.
/// The first statement's result becomes the grid's page; a failed execution is
/// its error sentence. Cancellation is the UI's generation semantics (Q5/Q6):
/// a stale delivery is dropped on arrival, and the runtime's idle policy reaps
/// the session behind it.
/// The value search's scan (T4): every table of the live session's
/// database, every column of the table, one `search_table_values` per
/// column — the hit list is the columns with matching rows, the same
/// per-column answers the React dialog's scan gives the front end.
/// The workflow engine's host (T8): the four methods the shared executor
/// calls back with. The queries and catalog reads run over the live
/// session's own driver — the engine runs on the worker's runtime, the same
/// one the session's pool belongs to.
struct LiveWorkflowHost {
    session: Arc<Mutex<LiveSession>>,
    /// The connection store, for the connection names the report carries:
    /// the host builds its own use case over the shared repository.
    repository: Arc<dyn ConnectionRepository>,
}

#[async_trait::async_trait]
impl datazen::workflow::application::host::WorkflowHost for LiveWorkflowHost {
    async fn connection_name(&self, id: &str) -> Result<String, WorkflowError> {
        let scope = crate::host_connection_scope();
        let service = ConnectionService::new(Arc::clone(&self.repository));
        let config = service
            .get(&scope, id)
            .await
            .map_err(|error| WorkflowError::Step(error.to_string()))?
            .ok_or_else(|| WorkflowError::Step(format!("no connection '{id}' in the store")))?;
        Ok(config.name)
    }

    async fn execute_command(
        &self,
        step: &datazen::workflow::domain::command::WorkflowCommandStep,
        workflow_connection: Option<&str>,
        _permission_mode: Option<datazen::execution::domain::permission::McpPermissionMode>,
        deadline: Option<tokio::time::Instant>,
    ) -> Result<datazen_driver_api::CommandResult, WorkflowError> {
        // The deadline is the engine's contract: a command that cannot start
        // before it passes is refused here, not run past it.
        if deadline.is_some_and(|deadline| deadline <= tokio::time::Instant::now()) {
            return Err(WorkflowError::Step(
                "the workflow deadline passed before the command ran".into(),
            ));
        }
        let (driver, handle, database, connection) = {
            let session = self.session.lock().expect("the live session lock");
            if !session.is_open() {
                return Err(WorkflowError::Step("the live session is not open".into()));
            }
            (
                session.driver.clone().expect("the session driver"),
                session.handle.clone().expect("the session handle"),
                session
                    .database
                    .clone()
                    .unwrap_or_else(|| local_db::CATALOG.into()),
                session.connection.clone().unwrap_or_default(),
            )
        };
        // The step's connection — or the workflow's — must be the live one;
        // the engine's report names connections, the host runs one.
        let resolved = datazen::workflow::application::command_runtime::resolve_connection_id(
            step,
            workflow_connection,
        )?;
        if resolved != connection {
            return Err(WorkflowError::Step(format!(
                "the workflow's connection '{resolved}' is not the live session"
            )));
        }
        let not_wired = |command: &str| {
            WorkflowError::Step(format!(
                "the native host runs query and catalog read commands; '{command}' is not wired"
            ))
        };
        match step.command.as_str() {
            "query" => {
                let sql = step
                    .input
                    .get("sql")
                    .and_then(|value| value.as_str())
                    .ok_or_else(|| WorkflowError::Step("a query command needs sql".into()))?;
                let limit = step
                    .input
                    .get("limit")
                    .and_then(|value| value.as_u64())
                    .unwrap_or(datazen::workflow::engine::executor::WORKFLOW_QUERY_ROW_LIMIT as u64)
                    as usize;
                let result = driver
                    .query(&handle, sql)
                    .await
                    .map_err(|error| WorkflowError::Step(error.to_string()))?;
                let truncated = result.rows.len() > limit;
                let statement = datazen_driver_api::StatementResult {
                    sql: sql.to_owned(),
                    columns: result.columns,
                    rows: result.rows.into_iter().take(limit).collect(),
                    rows_affected: result.rows_affected,
                    execution_time_ms: result.execution_time_ms,
                    truncated,
                };
                let multi = datazen_driver_api::MultiQueryResult {
                    results: vec![statement],
                    total_time_ms: result_execution_ms_alias(&step.id),
                };
                Ok(datazen_driver_api::CommandResult::new(
                    serde_json::to_value(&multi)
                        .map_err(|error| WorkflowError::Step(error.to_string()))?,
                ))
            }
            "list_tables" => {
                let tables = driver
                    .get_tables(&handle, &database, None)
                    .await
                    .map_err(|error| WorkflowError::Step(error.to_string()))?;
                let names: Vec<&str> = tables.iter().map(|table| table.name.as_str()).collect();
                Ok(datazen_driver_api::CommandResult::new(
                    serde_json::json!({ "tables": names }),
                ))
            }
            "get_schema" | "describe_table" => {
                let table = step
                    .input
                    .get("table")
                    .and_then(|value| value.as_str())
                    .ok_or_else(|| not_wired(&step.command))?;
                let schema = driver
                    .get_table_schema(&handle, table, &database, None)
                    .await
                    .map_err(|error| WorkflowError::Step(error.to_string()))?;
                Ok(datazen_driver_api::CommandResult::new(serde_json::json!({
                    "table": schema.table_name,
                    "columns": schema.columns.iter().map(|column| column.name.clone()).collect::<Vec<_>>(),
                })))
            }
            other => Err(not_wired(other)),
        }
    }

    async fn complete_ai(&self, _prompt: String) -> Result<String, WorkflowError> {
        // The honest answer: the native host has no AI backend configured.
        Err(WorkflowError::Step(
            "AI is not configured in the native host".into(),
        ))
    }

    async fn sql_dialect(&self, _connection_id: &str) -> datazen::sql_template::SqlTemplateDialect {
        // The host links sqlite this phase; its literals are the standard
        // dialect's.
        datazen::sql_template::SqlTemplateDialect::Standard
    }
}

/// The total-time field the query command's result carries: the step's own
/// clock is the driver's execution time; there is no separate wall to add.
fn result_execution_ms_alias(_step_id: &str) -> u64 {
    0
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
    ops::server(engine)?;
    stored_pool_default(settings).ok().flatten()
}

fn seed_new_profile_pool_default(
    config: &mut datazen_driver_api::ConnectionConfig,
    data_dir: &Path,
) {
    if ops::server(&config.database_type).is_none() {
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
mod new_profile_pool_default_tests {
    use super::{
        connection_draft_record, new_profile_pool_default, seed_new_profile_pool_default,
        stored_pool_default, update_pool_default,
    };
    use datazen_ui_api::ConnectionDraft;
    use serde_json::json;

    #[test]
    fn canonical_pool_drivers_only_and_complete_integer_range() {
        for engine in ["postgresql", "mysql"] {
            for n in [1, 7, 10, 100] {
                assert_eq!(
                    new_profile_pool_default(engine, &json!({"connectionPoolSize": n})),
                    Some(n)
                );
            }
        }
        for other in ["sqlite", "redis", "mariadb", "cloudberry", "unknown"] {
            assert_eq!(
                new_profile_pool_default(other, &json!({"connectionPoolSize": 7})),
                None
            );
        }
        for value in [
            json!(0),
            json!(101),
            json!(1.5),
            json!(-1),
            json!("7"),
            json!(true),
            json!(null),
        ] {
            assert_eq!(
                new_profile_pool_default("postgresql", &json!({"connectionPoolSize": value})),
                None
            );
        }
    }

    #[test]
    fn malformed_execution_never_becomes_an_editable_flat_default() {
        for raw in [
            json!({"execution": false}),
            json!({"execution": null, "connectionPoolSize": 7}),
        ] {
            assert_eq!(
                stored_pool_default(&raw),
                Err("Invalid execution settings.")
            );
            assert_eq!(new_profile_pool_default("mysql", &raw), None);
            let mut doc = raw.as_object().unwrap().clone();
            assert_eq!(
                update_pool_default(&mut doc, 10, 8),
                Err("Invalid execution settings.")
            );
            assert_eq!(&doc, raw.as_object().unwrap());
        }
    }

    #[test]
    fn latest_document_blocks_stale_saves_and_preserves_unowned_values() {
        let mut doc = json!({"execution": {"connectionPoolSize": 8, "unrelated": true},
                            "connectionPoolSize": 19, "other": "keep"})
        .as_object()
        .unwrap()
        .clone();
        let before = doc.clone();
        assert!(update_pool_default(&mut doc, 10, 12).is_err());
        assert_eq!(doc, before);
        assert!(update_pool_default(&mut doc, 8, 101).is_err());
        assert_eq!(doc, before);
        update_pool_default(&mut doc, 8, 12).unwrap();
        assert_eq!(
            stored_pool_default(&serde_json::Value::Object(doc.clone())).unwrap(),
            Some(12)
        );
        assert_eq!(doc["connectionPoolSize"], json!(19));
        assert_eq!(doc["execution"]["unrelated"], json!(true));
        assert_eq!(doc["other"], json!("keep"));
    }

    #[test]
    fn a_new_profile_samples_the_file_again_and_never_connects() {
        let root = tempfile::tempdir().unwrap();
        let path = crate::settings::settings_path(root.path());
        let draft = ConnectionDraft {
            engine: "postgresql".into(),
            address: "unreachable.invalid:5432".into(),
            ..ConnectionDraft::default()
        };
        let make = || connection_draft_record(&draft, "new-config".into(), 30, false).unwrap();
        let mut first = make();
        seed_new_profile_pool_default(&mut first, root.path());
        assert_eq!(first.max_pool_size, 10);
        let changed = br#" { "execution": { "connectionPoolSize": 23, "preserve": true } } "#;
        std::fs::write(&path, changed).unwrap();
        let mut second = make();
        seed_new_profile_pool_default(&mut second, root.path());
        assert_eq!(second.max_pool_size, 23);
        assert_eq!(first.max_pool_size, 10);
        assert_eq!(std::fs::read(&path).unwrap().as_slice(), changed);
        let malformed = br#" { "execution": "broken", "connectionPoolSize": 30 } "#;
        std::fs::write(&path, malformed).unwrap();
        let mut third = make();
        seed_new_profile_pool_default(&mut third, root.path());
        assert_eq!(third.max_pool_size, 10);
        assert_eq!(std::fs::read(path).unwrap().as_slice(), malformed);
    }

    #[test]
    fn canonical_document_precedence_and_unchanged_base_configs() {
        assert_eq!(new_profile_pool_default("mysql", &json!({})), None);
        assert_eq!(
            new_profile_pool_default(
                "mysql",
                &json!({
                "execution": {"connectionPoolSize": 8}, "connectionPoolSize": 19
                    })
            ),
            Some(8)
        );
        assert_eq!(
            new_profile_pool_default(
                "mysql",
                &json!({
                "execution": {"connectionPoolSize": 0}, "connectionPoolSize": 19
                    })
            ),
            None
        );
        // Probes and any caller of the general constructor still use 10;
        // only the ordinary New Connection save applies the preference.
        let draft = ConnectionDraft {
            engine: "mysql".into(),
            address: "fixture.invalid:3306".into(),
            ..ConnectionDraft::default()
        };
        let config = connection_draft_record(&draft, "not-opened".into(), 30, false).unwrap();
        assert_eq!(config.max_pool_size, 10);
    }
}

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
mod tests {
    use super::*;
    use crate::store::test_support::sqlite_config;
    use crate::store::FileConnectionRepository;
    use datazen_ui_api::ports::{
        ApplicationPort, BackupPort, ConnectionPort, DashboardEditorPort, DashboardPort,
        ExportPort, LocalizationPort, PreferencesPort, QueryPort, SchemaPort, SqlWorkspacePort,
        WorkflowPort,
    };
    use datazen_ui_api::DesktopAdapter;
    use std::path::PathBuf;
    use std::time::Duration;

    #[test]
    fn sqlite_close_fifo_acknowledges_only_its_owned_attachment() {
        use datazen_ui_api::native_sql_close::{Outcome, Request};

        let fixtures = temp_dir("owned-sqlite-close");
        let mut adapter = opened_adapter(&fixtures);
        let (driver, old_handle) = {
            let live = adapter.session.lock().unwrap();
            (live.driver.clone().unwrap(), live.handle.clone().unwrap())
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let config = sqlite_config(
            "live",
            Some(fixtures.join("live.db").to_string_lossy().into_owned()),
        );
        let independent = rt.block_on(driver.connect(&config)).unwrap();

        let request = Request {
            request_id: 1,
            owner: adapter.native_sql_close_owner().unwrap(),
        };
        assert_eq!(adapter.begin_native_sql_close(request.clone()), Ok(()));
        let started = std::time::Instant::now();
        let ack = loop {
            if let Some(ack) = adapter.poll_native_sql_close() {
                break ack;
            }
            assert!(
                started.elapsed() < Duration::from_secs(3),
                "close reply did not arrive"
            );
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(ack.request, request);
        assert_eq!(ack.outcome, Outcome::Closed);
        assert!(rt
            .block_on(driver.execute(&old_handle, "SELECT 1"))
            .is_err());
        assert!(rt
            .block_on(driver.execute(&independent, "SELECT 1"))
            .is_ok());

        // Same saved ID and public generation, genuinely new driver pool.
        assert!(adapter.begin_job(AdapterJob::OpenConnection {
            generation: 1,
            id: "live".into()
        }));
        poll_open(&mut adapter).expect("the saved profile still reopens");
        assert_ne!(adapter.native_sql_close_owner().unwrap(), request.owner);
        assert_eq!(
            adapter.begin_native_sql_close(request.clone()),
            Err(Outcome::Stale)
        );
        let (reply, receive) = std::sync::mpsc::channel();
        adapter
            .jobs
            .lock()
            .unwrap()
            .send(HostJob::CloseSql { request, reply })
            .unwrap();
        assert_eq!(
            receive.recv_timeout(Duration::from_secs(3)).unwrap(),
            Outcome::Stale
        );
        assert!(adapter.begin_job(AdapterJob::RunQuery {
            generation: 2,
            sql: "SELECT 23".into()
        }));
        assert_eq!(
            poll_query(&mut adapter).unwrap().rows,
            vec![vec!["23".to_owned()]]
        );
        assert!(rt
            .block_on(driver.execute(&independent, "SELECT 1"))
            .is_ok());
        rt.block_on(driver.disconnect(independent)).unwrap();
    }

    #[test]
    fn saved_workflow_session_admission_rejects_the_same_profile_replacement() {
        let registry = host_registry();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let driver = runtime.block_on(registry.get(&"sqlite".into())).unwrap();
        // Synthetic handle identifiers; the test never connects to SQLite.
        let session = |pool: &str| LiveSession {
            connection: Some("fixture".into()),
            generation: 9,
            driver: Some(Arc::clone(&driver)),
            handle: Some(ConnectionHandle {
                id: "fixed-id".into(),
                pool_id: pool.into(),
            }),
            ..LiveSession::default()
        };
        let live = Mutex::new(session("first"));
        let baseline =
            QueuedSqlAdmission::ExactSql(QueuedSqlAdmission::snapshot(&live.lock().unwrap()));
        assert!(baseline.allows(&live));
        *live.lock().unwrap() = session("successor");
        assert!(!baseline.allows(&live));
        assert!(QueuedSqlAdmission::Legacy.allows(&live));
        assert!(!QueuedSqlAdmission::ExactSql(None).allows(&live));
        *live.lock().unwrap() = LiveSession::default();
        assert!(!baseline.allows(&live));
        assert!(QueuedSqlAdmission::ExactSql(None).allows(&live));
    }

    #[test]
    fn run_ask_job_rejects_changed_default_database_and_same_id_successor() {
        let registry = host_registry();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let driver = runtime.block_on(registry.get(&"sqlite".into())).unwrap();
        // No actual connection or SQL. Only the queued owner identity is modeled.
        let session = |db: &str, pool: &str| LiveSession {
            connection: Some("fixture".into()),
            database: Some(db.into()),
            generation: 9,
            driver: Some(Arc::clone(&driver)),
            handle: Some(ConnectionHandle {
                id: "fixed-id".into(),
                pool_id: pool.into(),
            }),
            ..LiveSession::default()
        };
        let live = Mutex::new(session("main", "first"));
        let owner = QueuedSqlAdmission::snapshot(&live.lock().unwrap()).unwrap();
        let admission = QueuedSqlAdmission::ExactAsk {
            owner,
            default_database: "main".into(),
        };
        assert!(admission.allows(&live));
        *live.lock().unwrap() = session("other", "first");
        assert!(!admission.allows(&live));
        *live.lock().unwrap() = session("main", "successor");
        assert!(!admission.allows(&live));
        *live.lock().unwrap() = LiveSession::default();
        assert!(!admission.allows(&live));
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("datazen-rune-live-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Build a real sqlite database with two tables, through the driver
    /// itself. The empty file is created first — the driver's
    /// `create_if_missing` is false, so a missing file is a connect error,
    /// not a fresh database (the same shape as the repo's other real-sqlite
    /// fixtures). The fixture runs inside its own current-thread tokio
    /// runtime, as the worker's jobs do.
    fn create_sqlite_file(path: &std::path::Path) {
        create_sqlite_file_with_shared(path, None);
    }

    fn create_sqlite_file_with_shared(path: &std::path::Path, column: Option<&str>) {
        std::fs::File::create(path).expect("the empty database file is created");
        let registry = host_registry();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("the fixture runtime starts");
        runtime.block_on(async {
            let driver = registry
                .get(&"sqlite".into())
                .await
                .expect("the sqlite driver is linked into the host");
            let config = sqlite_config("fixture", Some(path.to_string_lossy().into_owned()));
            let handle = driver.connect(&config).await.expect("the fixture database opens");
            if let Some(column) = column {
                driver.execute(&handle, &format!("CREATE TABLE shared ({column} TEXT)")).await.unwrap();
                driver.execute(&handle, &format!("INSERT INTO shared VALUES ('{column}')")).await.unwrap();
            }
            driver
                .execute(&handle, "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)")
                .await
                .expect("the users table is created");
            driver
                .execute(&handle, "CREATE TABLE events (id INTEGER PRIMARY KEY, label TEXT)")
                .await
                .expect("the events table is created");
            for index in 0..60 {
                driver
                    .execute(&handle, &format!(
                        "INSERT INTO users (id, name) VALUES ({index}, 'user-{index:02}')"
                    ))
                    .await
                    .expect("the fixture row is inserted");
            }
            driver
                .execute(&handle, "CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER NOT NULL REFERENCES users(id), note TEXT)")
                .await
                .expect("the orders table with a foreign key is created");
            driver
                .execute(&handle, "CREATE UNIQUE INDEX idx_orders_note ON orders(note)")
                .await
                .expect("the unique index is created");
            crate::store::test_support::finish_sqlite_fixture(driver.as_ref(), handle).await;
        });
    }

    /// Save a connection over the file store, through the use case.
    fn save_connection(store_path: &std::path::Path, config: datazen_driver_api::ConnectionConfig) {
        let service = ConnectionService::new(Arc::new(
            FileConnectionRepository::open(store_path).unwrap(),
        ));
        let scope = crate::host_connection_scope();
        futures_executor::block_on(service.save(&scope, config)).unwrap();
    }

    #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
    #[test]
    fn opted_in_legacy_report_real_adapter_queue_retires_old_and_returns_exact_row() {
        use crate::startup_diagnostics_consent::{DefaultProfile, ProfileAnchor};
        use datazen_ui_api::native_legacy_dashboard_report::{ReportNumber, ReportRow, RunRequest};
        use std::os::unix::fs::PermissionsExt;
        let scratch = tempfile::tempdir().unwrap();
        let base = scratch.path().canonicalize().unwrap();
        let dir = base.join("datazen-native");
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let db = dir.join("live.db");
        create_sqlite_file(&db);
        // Set up only this synthetic existing database with rollback journal,
        // independent of the report's real read-only connection and guards.
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let driver = datazen_driver_bundle::file::driver();
                let cfg = sqlite_config("seed", Some(db.to_string_lossy().into_owned()));
                let h = driver.connect(&cfg).await.unwrap();
                driver
                    .query(&h, "PRAGMA journal_mode=DELETE")
                    .await
                    .unwrap();
                driver.disconnect(h).await.unwrap();
            });
        let connections = dir.join("connections.json");
        let mut config = sqlite_config("live", Some(db.to_string_lossy().into_owned()));
        config.read_only = true;
        save_connection(&connections, config);
        std::fs::set_permissions(&connections, std::fs::Permissions::from_mode(0o600)).unwrap();
        let anchor = ProfileAnchor::capture(DefaultProfile {
            connections: &connections,
            override_present: false,
            xdg_data_home: Some(base.as_os_str()),
            home: None,
        })
        .unwrap();
        let mut adapter = LiveAdapter::with_file_repository(
            Arc::new(FileConnectionRepository::open(&connections).unwrap()),
            &dir,
        )
        .with_startup_diagnostics(anchor);
        assert!(adapter.begin_job(AdapterJob::OpenConnection {
            generation: 1,
            id: "live".into()
        }));
        poll_open(&mut adapter).expect("real read-only stock SQLite connection");
        let id = adapter
            .save_dashboard_widget("Same title", "SELECT '真实' AS label, -1.25 AS value")
            .unwrap();
        let second = adapter
            .save_dashboard_widget("Same title", "SELECT 'Sibling' AS label, 77 AS value")
            .unwrap();
        assert_ne!(id, second);
        let board = adapter.native_dashboard_board().unwrap().unwrap();
        let exact = adapter.read_native_dashboard(&board.id).unwrap().unwrap();
        let widget = exact
            .widgets
            .into_iter()
            .find(|widget| {
                widget.source
                    == datazen_ui_api::NativeDashboardWidgetSource::LegacyDefaultChart {
                        native_id: id,
                    }
            })
            .unwrap();
        let request = RunRequest {
            board_id: board.id,
            widget_id: widget.id,
            workflow_id: widget.workflow_id,
            generation: 2,
        };
        assert!(adapter.supports_native_legacy_dashboard_report());
        {
            let s = adapter.session.lock().unwrap();
            assert!(s.read_only, "opened session is not read-only");
            assert!(
                s.driver
                    .as_ref()
                    .is_some_and(|d| d.supports_retained_report()),
                "driver did not advertise report capability"
            );
            assert!(
                s.retained_report_source.is_some(),
                "driver did not retain the actual open source"
            );
            assert!(
                s.opened_report_profile.is_some(),
                "profile ticket was not bound to the actual open"
            );
            assert!(
                QueuedSqlAdmission::snapshot(&s).is_some() && s.database.is_some(),
                "SQL session ownership missing"
            );
        }
        assert!(
            adapter.dashboard_store.legacy_report_cached_shape(&request),
            "saved widget shape unavailable"
        );
        assert!(adapter.native_legacy_dashboard_report_available(&request));
        assert!(
            !adapter.begin_job(AdapterJob::WidgetBars { generation: 2, id }),
            "unbound fallback unavailable in opt-in"
        );
        let wrong = RunRequest {
            widget_id: uuid::Uuid::new_v4().to_string(),
            ..request.clone()
        };
        assert!(!adapter.begin_job(AdapterJob::RunNativeLegacyDashboardReport(wrong)));
        let bytes = std::fs::read(&db).unwrap();
        assert!(adapter.begin_job(AdapterJob::RunNativeLegacyDashboardReport(request.clone())));
        assert!(!adapter.begin_job(AdapterJob::RunNativeLegacyDashboardReport(request.clone())));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        'result: loop {
            for answer in adapter.poll_jobs() {
                if let AdapterDelivery::NativeLegacyDashboardReportRan {
                    request: actual,
                    result,
                } = answer
                {
                    assert_eq!(actual, request);
                    assert_eq!(
                        result,
                        Ok(vec![ReportRow {
                            label: "真实".into(),
                            value: ReportNumber::Real(-1.25)
                        }])
                    );
                    break 'result;
                }
            }
            assert!(
                std::time::Instant::now() < deadline,
                "real exact report queue timed out"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            !adapter.begin_job(AdapterJob::RunNativeLegacyDashboardReport(request.clone())),
            "same request cannot rerun"
        );
        assert!(
            std::fs::read(&db).unwrap() == bytes,
            "the explicit report changed database bytes"
        );
        let histories = || {
            ["query-history.json", "workflow-run-history.json"].map(|name| {
                match std::fs::read(dir.join(name)) {
                    Ok(bytes) => Some(bytes),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                    Err(e) => panic!("unexpected history read error: {e}"),
                }
            })
        };
        let history_before = histories();
        // One real open remains active. Replace its database *at the same
        // pathname* with an identical copy: equal bytes are NOT identity.
        let original = dir.join("live-original.db");
        std::fs::rename(&db, &original).unwrap();
        std::fs::copy(&original, &db).unwrap();
        let replaced = RunRequest {
            generation: 3,
            ..request.clone()
        };
        assert!(adapter.begin_job(AdapterJob::RunNativeLegacyDashboardReport(replaced.clone())));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        'refused: loop {
            for answer in adapter.poll_jobs() {
                if let AdapterDelivery::NativeLegacyDashboardReportRan {
                    request: actual,
                    result,
                } = answer
                {
                    assert_eq!(actual, replaced);
                    assert!(result.is_err(), "replacement must never deliver rows");
                    break 'refused;
                }
            }
            assert!(
                std::time::Instant::now() < deadline,
                "replaced source reply timed out"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(histories(), history_before);
        // Restore the original inode, isolate the second case: an independent
        // writer switches the same public profile ID to a different file
        // while the originally opened A handle and its generation remain live.
        std::fs::rename(&original, &db).unwrap();
        let other = dir.join("other.db");
        std::fs::copy(&db, &other).unwrap();
        let mut changed = sqlite_config("live", Some(other.to_string_lossy().into_owned()));
        changed.read_only = true;
        save_connection(&connections, changed);
        assert!(
            !adapter.begin_job(AdapterJob::RunNativeLegacyDashboardReport(RunRequest {
                generation: 4,
                ..request
            })),
            "reassigned profile must not enqueue or silently reconnect"
        );
        assert!(!adapter
            .poll_jobs()
            .iter()
            .any(|d| matches!(d, AdapterDelivery::NativeLegacyDashboardReportRan { .. })));
        assert_eq!(histories(), history_before);
    }

    #[cfg(all(
        target_os = "linux",
        feature = "native-legacy-dashboard-report",
        feature = "native-workflow-widget-run"
    ))]
    #[test]
    fn integer_table_live_queue_publishes_reopens_and_revokes_display() {
        integer_display_case(false);
    }

    #[cfg(all(
        target_os = "linux",
        feature = "native-legacy-dashboard-report",
        feature = "native-workflow-widget-run"
    ))]
    #[test]
    #[ignore = "wall-clock continuity across the 60-second execution authority deadline"]
    fn integer_table_archived_display_outlives_run_authority() {
        integer_display_case(true);
    }

    #[cfg(all(
        target_os = "linux",
        feature = "native-legacy-dashboard-report",
        feature = "native-workflow-widget-run"
    ))]
    fn integer_display_case(wait_for_expiry: bool) {
        use crate::startup_diagnostics_consent::{DefaultProfile, ProfileAnchor};
        use datazen_ui_api::native_dashboard_integer_table::{
            Action, Outcome,
            ReportScalar::{Integer, Null, Real, Text},
            Target,
        };
        use datazen_ui_api::native_dashboard_sql_add::Request;
        use std::os::unix::fs::PermissionsExt;
        fn act(a: &mut LiveAdapter, t: &Target, op: Action) -> Outcome {
            assert!(
                a.begin_native_dashboard_integer_table(t, op.clone()),
                "explicit action refused: {op:?}"
            );
            let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                a.poll_jobs();
                if let Some((target, actual, result)) = a.poll_native_dashboard_integer_table() {
                    assert_eq!((&target, &actual), (t, &op));
                    return result;
                }
                assert!(std::time::Instant::now() < end, "queue timeout");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let dir = base.join("datazen-native");
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let db = dir.join("fixture.db");
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute_batch("PRAGMA journal_mode=DELETE; CREATE TABLE items (id INTEGER PRIMARY KEY, qty ANY, fee ANY) STRICT;
            INSERT INTO items VALUES(1,NULL,9223372036854775807),(2,-7.25,'原始')").unwrap();
        drop(c);
        let connections = dir.join("connections.json");
        let mut config = sqlite_config("live", Some(db.to_string_lossy().into_owned()));
        config.read_only = true;
        save_connection(&connections, config);
        std::fs::set_permissions(&connections, std::fs::Permissions::from_mode(0o600)).unwrap();
        let open = || {
            let anchor = ProfileAnchor::capture(DefaultProfile {
                connections: &connections,
                override_present: false,
                xdg_data_home: Some(base.as_os_str()),
                home: None,
            })
            .unwrap();
            let mut a = LiveAdapter::with_file_repository(
                Arc::new(FileConnectionRepository::open(&connections).unwrap()),
                &dir,
            )
            .with_startup_diagnostics(anchor);
            assert!(a.begin_job(AdapterJob::OpenConnection {
                generation: 1,
                id: "live".into()
            }));
            poll_open(&mut a).unwrap();
            a
        };
        let mut a = open();
        let board = a.create_first_native_dashboard("Reports").unwrap();
        let p = a.prepare_native_dashboard_sql_add(&board.id).unwrap();
        let widget = a
            .save_native_dashboard_sql_add(Request {
                lease: p.lease,
                board_id: p.board_id,
                connection_id: p.connection_id,
                database: p.database_options.default.unwrap(),
                sql: "SELECT id, qty, fee FROM items ORDER BY id ASC LIMIT 12".into(),
                title: Some("Saved table".into()),
                view_mode: datazen_ui_api::dashboard_types::ViewMode::Table,
                chart_config: None,
            })
            .unwrap();
        let saved = a.read_native_dashboard(&board.id).unwrap().unwrap();
        let w = saved.widgets.iter().find(|w| w.id == widget).unwrap();
        let target = Target {
            board: board.id,
            widget,
            workflow: w.workflow_id.clone(),
        };
        assert!(matches!(act(&mut a,&target,Action::History),Outcome::History(v) if v.is_empty()));
        let Outcome::Published(id) = act(&mut a, &target, Action::Run) else {
            panic!("no published run")
        };
        drop(a);
        let mut a = open();
        // Change live row values in-place; archived detail must not reread this query.
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute("UPDATE items SET qty=123 WHERE id=2", [])
            .unwrap();
        drop(c);
        let Outcome::History(v) = act(&mut a, &target, Action::History) else {
            panic!("no history")
        };
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].execution, id);
        assert_eq!(v[0].row_count, 2);
        let Outcome::ScalarDetail(table) = act(&mut a, &target, Action::Detail(id.clone())) else {
            panic!("no detail")
        };
        assert_eq!(table.columns, ["id", "qty", "fee"]);
        assert_eq!(
            table.rows,
            [
                vec![Integer(1), Null, Integer(i64::MAX)],
                vec![Integer(2), Real(-7.25), Text("原始".into())]
            ]
        );
        let lease = a
            .native_dashboard_integer_table_display_lease(&target)
            .unwrap();
        assert!(a.native_dashboard_integer_table_display_current(&target, &lease));
        if wait_for_expiry {
            std::thread::sleep(std::time::Duration::from_secs(61));
            assert!(a.native_dashboard_integer_table_display_current(&target, &lease));
        }
        a.release_native_dashboard_integer_display(&target, &lease);
        assert!(!a.native_dashboard_integer_table_display_current(&target, &lease));
        assert!(matches!(act(&mut a,&target,Action::History),Outcome::History(v) if v.len()==1));
        let next = a
            .native_dashboard_integer_table_display_lease(&target)
            .unwrap();
        a.release_native_dashboard_integer_display(&target, &lease);
        let lease = next;
        assert!(a.native_dashboard_integer_table_display_current(&target, &lease));
        let recipe = dir.join("workflows.json");
        let recipe_backup = dir.join("old-workflows");
        std::fs::rename(&recipe, &recipe_backup).unwrap();
        std::fs::copy(&recipe_backup, &recipe).unwrap();
        assert!(!a.native_dashboard_integer_table_display_current(&target, &lease));
        std::fs::rename(&recipe_backup, &recipe).unwrap();
        assert!(!a.native_dashboard_integer_table_display_current(&target, &lease));
        assert!(matches!(act(&mut a,&target,Action::History),Outcome::History(v) if v.len()==1));
        let lease = a
            .native_dashboard_integer_table_display_lease(&target)
            .unwrap();
        let old = dir.join("original.db");
        std::fs::rename(&db, &old).unwrap();
        std::fs::copy(&old, &db).unwrap();
        assert!(!a.native_dashboard_integer_table_display_current(&target, &lease));
        assert!(!a.begin_native_dashboard_integer_table(&target, Action::Detail(id)));
    }

    // Test-only addition to live.rs's tests module; run the existing exact host owner target.
    #[cfg(target_os = "linux")]
    #[test]
    fn legacy_dashboard_mounted_light_reports_follow_compiled_capability() {
        use crate::startup_diagnostics_consent::{DefaultProfile, ProfileAnchor};
        use datazen_ui::{app_poll, view, AppState};
        use rune::{Env, Runtime};
        use std::os::unix::fs::PermissionsExt;
        fn click(rt: &mut Runtime<AppState>, key: &str) {
            for _ in 0..24 {
                rt.frame(1.0 / 60.0);
            }
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("unmounted {key}"));
            rt.pointer_move(x, y);
            rt.frame(1.0 / 60.0);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            for _ in 0..8 {
                rt.frame(1.0 / 60.0);
            }
        }
        fn wait(rt: &mut Runtime<AppState>, key: &str) {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while rt.find(key).is_none() {
                rt.frame(1.0 / 60.0);
                assert!(std::time::Instant::now() < end, "unmounted result {key}");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            for _ in 0..8 {
                rt.frame(1.0 / 60.0);
            }
        }
        for size in [(960.0, 640.0), (1440.0, 900.0)] {
            let scratch = tempfile::tempdir().unwrap();
            let base = scratch.path().canonicalize().unwrap();
            let dir = base.join("datazen-native");
            std::fs::create_dir(&dir).unwrap();
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
            let db = dir.join("live.db");
            let seed = rusqlite::Connection::open(&db).unwrap();
            seed.execute_batch("PRAGMA journal_mode=DELETE;
                CREATE TABLE legacy_report_values (id INTEGER PRIMARY KEY,label TEXT NOT NULL,value ANY NOT NULL) STRICT;
                INSERT INTO legacy_report_values VALUES (1,'Same',-3.25),(2,'Same',2),(3,'零',0),(4,'🧪 integer',9007199254740993);").unwrap();
            drop(seed);
            let connections = dir.join("connections.json");
            let mut cfg = sqlite_config("live", Some(db.to_string_lossy().into_owned()));
            cfg.read_only = true;
            save_connection(&connections, cfg);
            std::fs::set_permissions(&connections, std::fs::Permissions::from_mode(0o600)).unwrap();
            let anchor = ProfileAnchor::capture(DefaultProfile {
                connections: &connections,
                override_present: false,
                xdg_data_home: Some(base.as_os_str()),
                home: None,
            })
            .unwrap();
            let mut adapter = LiveAdapter::with_file_repository(
                Arc::new(FileConnectionRepository::open(&connections).unwrap()),
                &dir,
            )
            .with_startup_diagnostics(anchor);
            assert!(adapter.begin_job(AdapterJob::OpenConnection {
                generation: 1,
                id: "live".into()
            }));
            poll_open(&mut adapter).expect("actual named read-only SQLite connection");
            let id=adapter.save_dashboard_widget("Same title",
                r#"SELECT "label" AS label, "value" AS value FROM main."legacy_report_values" ORDER BY 1, 2 LIMIT 4"#).unwrap();
            let sibling = adapter
                .save_dashboard_widget("Same title", "SELECT 'Sibling' AS label, 77 AS value")
                .unwrap();
            assert_ne!(id, sibling);
            let original = std::fs::read(&db).unwrap();
            let board = std::fs::read(dir.join("dashboards.json")).unwrap();
            let board_info = adapter.native_dashboard_board().unwrap().unwrap();
            let selected_widget = adapter
                .read_native_dashboard(&board_info.id)
                .unwrap()
                .unwrap()
                .widgets
                .into_iter()
                .find(|w| {
                    w.source
                        == datazen_ui_api::NativeDashboardWidgetSource::LegacyDefaultChart {
                            native_id: id,
                        }
                })
                .unwrap()
                .id;
            let opt_in = adapter.supports_native_legacy_dashboard_report();
            assert_eq!(opt_in, cfg!(feature = "native-legacy-dashboard-report"));

            let mut rt = Runtime::new(
                AppState::default(),
                view,
                size,
                Env {
                    system_dark: false,
                    scale: 1.0,
                },
            );
            rt.state.desktop = Box::new(adapter);
            rt.poll = Some(app_poll);
            click(&mut rt, "rail-dashboards");
            let selected = format!("dashboard-legacy-run-{id}");
            let other = format!("dashboard-legacy-run-{sibling}");
            if opt_in {
                assert!(rt.find(&format!("{selected}-idle")).is_some());
                assert!(rt.find(&format!("{other}-idle")).is_some());
                assert!(rt.find(&format!("{selected}-output-rows")).is_none());
                // A real selected card (two deliberately share a title) opens the
                // title-only drawer. Cancel must not trigger Test/Run or write history.
                let edit = format!("dashboard-widget-title-edit-{selected_widget}");
                let history = || {
                    [
                        "query-history.json",
                        "workflow-run-history.json",
                        "workflows.json",
                    ]
                    .map(|name| match std::fs::read(dir.join(name)) {
                        Ok(bytes) => Some(bytes),
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                        Err(e) => panic!("fixture read failed: {e}"),
                    })
                };
                let history_before = history();
                click(&mut rt, &edit);
                wait(&mut rt, "dashboard-widget-title-input");
                click(&mut rt, "dashboard-widget-title-cancel");
                assert!(rt.find("dashboard-widget-title-input").is_none());
                assert!(rt.find(&format!("{selected}-idle")).is_some());
                assert!(rt.find(&format!("{other}-idle")).is_some());
                assert_eq!(history(), history_before);
                assert_eq!(std::fs::read(dir.join("dashboards.json")).unwrap(), board);
                assert_eq!(std::fs::read(&db).unwrap(), original);
                click(&mut rt, &edit);
                wait(&mut rt, "dashboard-widget-title-input");
                rt.ime(rune::Ime::Commit("Renamed proof".into()));
                for _ in 0..8 {
                    rt.frame(1.0 / 60.0);
                }
                click(&mut rt, "dashboard-widget-title-save");
                assert!(rt.find("dashboard-widget-title-input").is_none());
                let edited_board_bytes = std::fs::read(dir.join("dashboards.json")).unwrap();
                let edited: serde_json::Value =
                    serde_json::from_slice(&edited_board_bytes).unwrap();
                let prior: serde_json::Value = serde_json::from_slice(&board).unwrap();
                let updated = edited["widgets"].as_array().unwrap();
                let mut title = String::new();
                for (after, before) in updated.iter().zip(prior["widgets"].as_array().unwrap()) {
                    if before["id"].as_str() == Some(selected_widget.as_str()) {
                        title = after["title"].as_str().unwrap().to_owned();
                        assert!(
                            title.contains("Renamed proof"),
                            "typed title did not reach store"
                        );
                        let mut actual = after.clone();
                        actual["title"] = before["title"].clone();
                        actual["updatedAt"] = before["updatedAt"].clone();
                        assert_eq!(&actual, before);
                    } else {
                        assert_eq!(after, before);
                    }
                }
                assert!(!title.is_empty());
                assert!(rt
                    .elements()
                    .iter()
                    .any(|e| !e.exiting && e.text.as_deref() == Some(title.as_str())));
                assert_eq!(history(), history_before);
                assert_eq!(std::fs::read(&db).unwrap(), original);
                assert!(rt.find(&format!("{selected}-idle")).is_some());
                assert!(rt.find(&format!("{other}-idle")).is_some());
                click(&mut rt, &selected);
                wait(&mut rt, &format!("{selected}-output-row-3-value"));
                let els = rt.elements();
                let render = |index: usize, part: &str| {
                    let key = format!("{selected}-output-row-{index}-{part}");
                    els.iter()
                        .find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))
                        .and_then(|e| e.text.as_deref())
                        .expect("actual mounted text")
                };
                for (i, (name, value)) in [
                    ("Same", "-3.25"),
                    ("Same", "2"),
                    ("零", "0"),
                    ("🧪 integer", "9007199254740993"),
                ]
                .into_iter()
                .enumerate()
                {
                    assert_eq!(render(i, "label"), name);
                    assert_eq!(render(i, "value"), value);
                }
                assert!(
                    rt.find(&format!("{other}-idle")).is_some(),
                    "same-title sibling must not run"
                );
                assert_eq!(
                    std::fs::read(dir.join("dashboards.json")).unwrap(),
                    edited_board_bytes
                );
                drop(rt);
                let anchor = ProfileAnchor::capture(DefaultProfile {
                    connections: &connections,
                    override_present: false,
                    xdg_data_home: Some(base.as_os_str()),
                    home: None,
                })
                .unwrap();
                let adapter = LiveAdapter::with_file_repository(
                    Arc::new(FileConnectionRepository::open(&connections).unwrap()),
                    &dir,
                )
                .with_startup_diagnostics(anchor);
                rt = Runtime::new(
                    AppState::default(),
                    view,
                    size,
                    Env {
                        system_dark: false,
                        scale: 1.0,
                    },
                );
                rt.state.desktop = Box::new(adapter);
                rt.poll = Some(app_poll);
                click(&mut rt, "rail-dashboards");
                let mounted = rt.elements();
                assert!(mounted
                    .iter()
                    .any(|e| !e.exiting && e.text.as_deref() == Some(title.as_str())));
                assert!(mounted
                    .iter()
                    .any(|e| !e.exiting && e.text.as_deref() == Some("Same title")));
                assert!(rt.find(&format!("{selected}-output-rows")).is_none());
                assert_eq!(history(), history_before);
            } else {
                assert!(
                    rt.find(&selected).is_none(),
                    "ordinary Basic does not enable this opt-in"
                );
                wait(&mut rt, &format!("widget-chart-{sibling}"));
                wait(&mut rt, &format!("widget-chart-{id}"));
                assert!(
                    rt.find(&format!("widget-chart-{id}")).is_some(),
                    "ordinary Basic's old report still functions"
                );
            }
            assert_eq!(
                std::fs::read(&db).unwrap(),
                original,
                "real read-only DB bytes unchanged"
            );
            if !opt_in {
                assert_eq!(std::fs::read(dir.join("dashboards.json")).unwrap(), board);
            }
            eprintln!(
                "Dashboard mounted Light {}x{} opt_in={opt_in} real exact row",
                size.0, size.1
            );
        }
    }

    #[test]
    fn native_connection_open_refuses_saved_tunnel_instead_of_opening_direct() {
        let root = tempfile::tempdir().unwrap();
        let store_path = root.path().join("connections.json");
        let database = root.path().join("must-not-open.sqlite");
        let tunnels = root.path().join("tunnels.json");
        let known = "saved-proxy-fixture";
        std::fs::write(
            &tunnels,
            serde_json::json!([{
                "id": known, "name": "Synthetic HTTP proxy", "kind": "httpProxy",
                "httpProxy": {"host": "127.0.0.1", "port": 8080, "scheme": "http"}
            }])
            .to_string(),
        )
        .unwrap();
        let summaries = crate::live_tunnels::NativeTunnelFile::new(root.path())
            .summaries()
            .unwrap();
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].id, known);
        assert_eq!(
            summaries[0].kind,
            datazen_ui_api::SavedTunnelKind::HttpProxy
        );
        for (profile, tunnel) in [
            ("known", known),
            ("missing", "absent-proxy"),
            ("invalid", ""),
        ] {
            let mut config = crate::store::test_support::sqlite_config(
                profile,
                Some(database.to_string_lossy().into_owned()),
            );
            config.tunnel_id = Some(tunnel.into());
            save_connection(&store_path, config);
        }
        let repository = Arc::new(FileConnectionRepository::open(&store_path).unwrap());
        let service = ConnectionService::new(repository);
        let registry = host_registry();
        let session = Arc::new(Mutex::new(LiveSession::default()));
        let schemas = Arc::new(Mutex::new(std::collections::HashMap::new()));
        let before = std::fs::read(&store_path).unwrap();
        for profile in ["known", "missing", "invalid"] {
            let result = futures_executor::block_on(open_connection(
                None,
                &service,
                root.path(),
                &registry,
                &session,
                &schemas,
                &mut Default::default(),
                profile,
                1,
            ));
            assert_eq!(
                result.unwrap_err(),
                "This operation cannot open the configured tunnel."
            );
            assert!(!session.lock().unwrap().is_open());
        }
        assert!(
            !database.exists(),
            "no direct driver should have opened the file"
        );
        assert_eq!(std::fs::read(&store_path).unwrap(), before);
    }

    /// Poll the adapter until its open job answers (the worker thread runs
    /// concurrently; a short retry window is plenty for a local file).
    fn poll_open(adapter: &mut LiveAdapter) -> Result<Catalog, String> {
        for _ in 0..300 {
            for delivery in adapter.poll_jobs() {
                if let AdapterDelivery::ConnectionOpened { catalog, .. } = delivery {
                    return catalog;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the open job never answered");
    }

    mod query_tool_metadata_tests {
        use datazen_ui_api::ports::QueryPort;
        include!("live/query_tool_metadata_tests.rs");
    }

    mod create_table_tests {
        use datazen_ui_api::ports::{QueryPort, SchemaPort};
        include!("live/create_table_tests.rs");
    }

    mod index_change_tests {
        use datazen_ui_api::ports::{PreferencesPort, SchemaPort};
        include!("live/index_change_tests.rs");
    }

    /// E4: the host's registry admits the basic SKU's eleven factory ids —
    /// the static list is the host's whole driver declaration, and
    /// `available_types` answers exactly it.
    #[test]
    fn basic_admitted_registry_exposes_only_the_redis_settings_descriptor() {
        let dir = tempfile::tempdir().unwrap();
        let repo =
            Arc::new(FileConnectionRepository::open(&dir.path().join("connections.json")).unwrap());
        let adapter = LiveAdapter::with_data_dir(repo, dir.path());
        let engines = adapter.available_engines();
        for id in ["redis", "postgresql", "mysql", "sqlite"] {
            assert!(engines.iter().any(|engine| engine == id), "missing {id}");
        }
        let contributions = adapter.native_driver_settings_contributions();
        assert_eq!(
            contributions.as_slice(),
            &[super::native_driver_settings::admitted_contribution("redis").unwrap()]
        );
        assert_eq!(contributions[0].entries.len(), 2);
    }

    #[test]
    fn the_host_registry_admits_the_basic_sku_eleven_factories() {
        let registry = host_registry();
        assert_eq!(
            registry.available_types(),
            vec![
                "cloudberry".to_string(),
                "doris".to_string(),
                "manticore".to_string(),
                "mariadb".to_string(),
                "mysql".to_string(),
                "ob_oracle".to_string(),
                "postgresql".to_string(),
                "questdb".to_string(),
                "redis".to_string(),
                "sqlite".to_string(),
                "starrocks".to_string(),
            ],
            "the declaration is the basic preset, sorted"
        );
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    #[test]
    fn explicit_workflow_widget_fifo_records_only_current_readonly_main() {
        use crate::startup_diagnostics_consent::{DefaultProfile, ProfileAnchor};
        use std::os::unix::fs::PermissionsExt;
        let temporary = tempfile::tempdir().unwrap();
        let base = temporary.path().canonicalize().unwrap();
        let dir = base.join("datazen-native");
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let database = dir.join("live.db");
        create_sqlite_file(&database);
        let fixture_write = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        fixture_write.block_on(async {
            let driver = datazen_driver_bundle::file::driver();
            let config = sqlite_config("fixture", Some(database.to_string_lossy().into_owned()));
            let handle = driver.connect(&config).await.unwrap();
            driver
                .execute(
                    &handle,
                    "ALTER TABLE users RENAME COLUMN id TO customer_number",
                )
                .await
                .unwrap();
            driver.disconnect(handle).await.unwrap();
        });
        let before = std::fs::read(&database).unwrap();
        let connections = dir.join("connections.json");
        let mut config = sqlite_config("live", Some(database.to_string_lossy().into_owned()));
        config.read_only = true;
        save_connection(&connections, config);
        std::fs::set_permissions(&connections, std::fs::Permissions::from_mode(0o600)).unwrap();
        let anchor = ProfileAnchor::capture(DefaultProfile {
            connections: &connections,
            override_present: false,
            xdg_data_home: Some(base.as_os_str()),
            home: None,
        })
        .unwrap();
        let widget = uuid::Uuid::new_v4().to_string();
        let sibling = uuid::Uuid::new_v4().to_string();
        let unsupported = uuid::Uuid::new_v4().to_string();
        let date = "2026-01-01T00:00:00Z";
        let path = dir.join("workflows.json");
        let yaml = r#"id: wf
name: Fixture
description: ''
connection: live
database: main
steps:
  - type: query
    id: step
    sql: 'SELECT "customer_number" FROM main."users" ORDER BY "customer_number" ASC LIMIT 3'
"#;
        let unsupported_yaml = yaml
            .replacen("id: wf", "id: wf-unsupported", 1)
            .replace("\"customer_number\"", "\"missing\"");
        let mut workflow = serde_json::json!([{"id":"wf","name":"Fixture","description":"",
            "visibility":"user","definitionYaml":yaml,"createdAt":date,"updatedAt":date},
            {"id":"wf-unsupported","name":"Unsupported","description":"",
                "visibility":"user","definitionYaml":unsupported_yaml,"createdAt":date,"updatedAt":date}]);
        std::fs::write(&path, serde_json::to_vec(&workflow).unwrap()).unwrap();
        std::fs::write(dir.join("dashboards.json"), serde_json::to_vec(&serde_json::json!({
            "dashboards":[{"id":"b","name":"Board","createdAt":date,"updatedAt":date,"layoutCols":12,
                "layoutRowHeight":4,"enabled":true,"refreshPaused":false}],
            "widgets":[{"id":widget,"dashboardId":"b","title":"Widget","workflowId":"wf","viewMode":"table",
                "layoutX":0,"layoutY":0,"layoutW":6,"layoutH":4,"refreshMode":"manual","enabled":true,
                "sortOrder":0,"createdAt":date,"updatedAt":date},
                {"id":sibling,"dashboardId":"b","title":"Widget","workflowId":"wf","viewMode":"table",
                "layoutX":6,"layoutY":0,"layoutW":6,"layoutH":4,"refreshMode":"manual","enabled":true,
                "sortOrder":1,"createdAt":date,"updatedAt":date},
                {"id":unsupported,"dashboardId":"b","title":"Unsupported","workflowId":"wf-unsupported","viewMode":"table",
                "layoutX":0,"layoutY":4,"layoutW":6,"layoutH":4,"refreshMode":"manual","enabled":true,
                "sortOrder":2,"createdAt":date,"updatedAt":date}]
        })).unwrap()).unwrap();
        let mut adapter = LiveAdapter::with_file_repository(
            Arc::new(FileConnectionRepository::open(&connections).unwrap()),
            &dir,
        )
        .with_startup_diagnostics(anchor);
        assert!(adapter
            .request_native_workflow_widget_run("b", &widget, "wf")
            .is_none());
        assert!(adapter.begin_job(AdapterJob::OpenConnection {
            generation: 1,
            id: "live".into()
        }));
        poll_open(&mut adapter).expect("read-only SQLite opens");
        assert!(adapter
            .request_native_workflow_widget_run("wrong", &widget, "wf")
            .is_none());
        assert!(adapter
            .request_native_workflow_widget_capability("wrong", &widget, "wf")
            .is_none());
        for (target, workflow_id, qualified) in [
            (&widget, "wf", true),
            (&unsupported, "wf-unsupported", false),
        ] {
            let mut capability = adapter
                .request_native_workflow_widget_capability("b", target, workflow_id)
                .expect("admitted saved recipe");
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
            loop {
                match capability.try_recv() {
                    Ok(value) => {
                        assert_eq!(value, qualified);
                        break;
                    }
                    Err(tokio::sync::oneshot::error::TryRecvError::Empty)
                        if std::time::Instant::now() < deadline =>
                    {
                        std::thread::sleep(std::time::Duration::from_millis(10))
                    }
                    Err(error) => panic!("unexpected metadata qualification: {error}"),
                }
            }
        }
        assert_eq!(std::fs::read(&database).unwrap(), before);
        assert!(!std::fs::read_dir(&dir).unwrap().flatten().any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("workflow-widget-run-v2-")
        }));
        use workflow_widget_ui::{Operation, Outcome, ProjectionTable, Target};
        fn delivered(adapter: &mut LiveAdapter, target: &Target, operation: Operation) -> Outcome {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
            loop {
                if let Some((origin, action, result)) =
                    adapter.poll_native_dashboard_workflow_widget()
                {
                    assert_eq!(&origin, target);
                    assert_eq!(action, operation);
                    return result;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "Dashboard UI mailbox timed out"
                );
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        let target = Target {
            board: "b".into(),
            widget: widget.clone(),
            workflow: "wf".into(),
        };
        let expected_scope = adapter
            .native_dashboard_workflow_widget_scope(&target)
            .unwrap();
        assert!(!adapter
            .begin_native_dashboard_workflow_widget(&target, Operation::Run(expected_scope)));
        assert!(adapter.begin_native_dashboard_workflow_widget(&target, Operation::Check));
        let Outcome::Qualified(ticket) = delivered(&mut adapter, &target, Operation::Check) else {
            panic!("explicit metadata Check should qualify this real SQLite table")
        };
        assert_eq!(ticket, expected_scope);
        assert!(adapter.begin_native_dashboard_workflow_widget(&target, Operation::Run(ticket)));
        assert!(!adapter.begin_native_dashboard_workflow_widget(&target, Operation::Run(ticket)));
        let Outcome::Completed { execution, table } =
            delivered(&mut adapter, &target, Operation::Run(ticket))
        else {
            panic!("explicit Run should publish and return rows")
        };
        assert_eq!(
            table,
            ProjectionTable {
                column: "customer_number".into(),
                rows: vec![0, 1, 2],
                series: vec![]
            }
        );
        assert!(adapter.begin_native_dashboard_workflow_widget(&target, Operation::History(ticket)));
        let Outcome::History(index) = delivered(&mut adapter, &target, Operation::History(ticket))
        else {
            panic!("history must reopen real saved records")
        };
        assert_eq!(index.len(), 1);
        assert_eq!(index[0].execution, execution);
        let detail = Operation::Detail(ticket, execution.clone());
        assert!(adapter.begin_native_dashboard_workflow_widget(&target, detail.clone()));
        assert_eq!(
            delivered(&mut adapter, &target, detail),
            Outcome::Detail {
                execution: execution.clone(),
                table: table.clone()
            }
        );
        let execution = uuid::Uuid::parse_str(&execution).unwrap();
        let event = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .find(|entry| {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                name.starts_with("workflow-widget-run-v2-")
                    && name.ends_with(&format!("-{execution}.json"))
            })
            .expect("actual ledger event")
            .path();
        let record: serde_json::Value =
            serde_json::from_slice(&std::fs::read(event).unwrap()).unwrap();
        assert_eq!(record["integer_rows"], serde_json::json!([0, 1, 2]));
        assert_eq!(
            adapter.read_native_workflow_widget_terminal("b", &widget, "wf", execution),
            Some(vec![0, 1, 2])
        );
        let history = adapter
            .list_native_workflow_widget_terminals("b", &widget, "wf")
            .unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].execution, execution);
        assert_eq!(history[0].row_count, 3);
        assert!(adapter
            .list_native_workflow_widget_terminals("b", &sibling, "wf")
            .unwrap()
            .is_empty());
        assert!(adapter
            .read_native_workflow_widget_terminal("wrong", &widget, "wf", execution)
            .is_none());
        assert!(adapter
            .read_native_workflow_widget_terminal("b", &sibling, "wf", execution)
            .is_none());
        assert!(adapter
            .read_native_workflow_widget_terminal("b", &widget, "wf", uuid::Uuid::new_v4())
            .is_none());
        assert_eq!(std::fs::read(&database).unwrap(), before);
        // Reopen from the actual stores and session, not a cached receipt.
        drop(adapter);
        let anchor = ProfileAnchor::capture(DefaultProfile {
            connections: &connections,
            override_present: false,
            xdg_data_home: Some(base.as_os_str()),
            home: None,
        })
        .unwrap();
        let mut adapter = LiveAdapter::with_file_repository(
            Arc::new(FileConnectionRepository::open(&connections).unwrap()),
            &dir,
        )
        .with_startup_diagnostics(anchor);
        assert!(adapter
            .read_native_workflow_widget_terminal("b", &widget, "wf", execution)
            .is_none());
        assert!(adapter.begin_job(AdapterJob::OpenConnection {
            generation: 2,
            id: "live".into()
        }));
        poll_open(&mut adapter).expect("same read-only SQLite store reopens");
        assert!(!adapter.begin_native_dashboard_workflow_widget(&target, Operation::Run(ticket)));
        assert_eq!(
            adapter
                .list_native_workflow_widget_terminals("b", &widget, "wf")
                .unwrap()
                .first()
                .unwrap()
                .execution,
            execution
        );
        assert_eq!(
            adapter.read_native_workflow_widget_terminal("b", &widget, "wf", execution),
            Some(vec![0, 1, 2])
        );
        // A valid UI Check must not authorize a later Run when the physical
        // file was substituted while the profile/session IDs remained stable.
        assert!(adapter.begin_native_dashboard_workflow_widget(&target, Operation::Check));
        let Outcome::Qualified(ticket2) = delivered(&mut adapter, &target, Operation::Check) else {
            panic!("original file should qualify before substitution")
        };
        let parked = dir.join("parked-fixture.db");
        std::fs::rename(&database, &parked).unwrap();
        create_sqlite_file(&database);
        assert!(!adapter.native_dashboard_workflow_widget_qualified(ticket2));
        assert!(!adapter.begin_native_dashboard_workflow_widget(&target, Operation::Run(ticket2)));
        assert!(
            !adapter.begin_native_dashboard_workflow_widget(&target, Operation::History(ticket2))
        );
        assert!(!adapter.begin_native_dashboard_workflow_widget(
            &target,
            Operation::Detail(ticket2, execution.to_string())
        ));
        assert_eq!(std::fs::read(&parked).unwrap(), before);
        assert_eq!(
            std::fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .filter(|entry| entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("workflow-widget-run-v2-"))
                .count(),
            1
        );
        std::fs::rename(&database, dir.join("substitute-fixture.db")).unwrap();
        std::fs::rename(&parked, &database).unwrap();
        workflow[0]["definitionYaml"] = format!("{yaml}\n").into();
        std::fs::write(path, serde_json::to_vec(&workflow).unwrap()).unwrap();
        assert!(adapter
            .read_native_workflow_widget_terminal("b", &widget, "wf", execution)
            .is_none());
        assert!(adapter
            .request_native_workflow_widget_run("b", &widget, "wf")
            .is_none());
        // Restore the original definition but replace the SQLite file
        // behind the same saved path. A new session must not inherit the result.
        drop(adapter);
        workflow[0]["definitionYaml"] = yaml.into();
        std::fs::write(
            dir.join("workflows.json"),
            serde_json::to_vec(&workflow).unwrap(),
        )
        .unwrap();
        std::fs::rename(&database, dir.join("original.db")).unwrap();
        create_sqlite_file(&database);
        let anchor = ProfileAnchor::capture(DefaultProfile {
            connections: &connections,
            override_present: false,
            xdg_data_home: Some(base.as_os_str()),
            home: None,
        })
        .unwrap();
        let mut adapter = LiveAdapter::with_file_repository(
            Arc::new(FileConnectionRepository::open(&connections).unwrap()),
            &dir,
        )
        .with_startup_diagnostics(anchor);
        assert!(adapter.begin_job(AdapterJob::OpenConnection {
            generation: 3,
            id: "live".into()
        }));
        poll_open(&mut adapter).expect("same path now opens a different SQLite file");
        assert!(adapter
            .list_native_workflow_widget_terminals("b", &widget, "wf")
            .unwrap()
            .is_empty());
        assert!(adapter
            .read_native_workflow_widget_terminal("b", &widget, "wf", execution)
            .is_none());
        assert_eq!(
            std::fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .filter(|entry| entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("workflow-widget-run-v2-"))
                .count(),
            1
        );
    }

    #[test]
    fn the_live_adapter_opens_a_real_sqlite_session_and_lists_its_tables() {
        let dir = temp_dir("open");
        let database = dir.join("live.db");
        create_sqlite_file(&database);
        let store_path = dir.join("connections.json");
        save_connection(
            &store_path,
            sqlite_config("live", Some(database.to_string_lossy().into_owned())),
        );

        let mut adapter = LiveAdapter::new(Arc::new(
            FileConnectionRepository::open(&store_path).unwrap(),
        ));
        // The connection list still answers synchronously from the file.
        let listed = adapter.list_connections().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, "live");
        assert_eq!(listed[0].engine, "sqlite");

        assert!(
            adapter.begin_job(AdapterJob::OpenConnection {
                generation: 1,
                id: "live".into()
            }),
            "the live host takes the open job"
        );
        let catalog = poll_open(&mut adapter).expect("the session opens");
        // sqlite: one database "main", one schema node named for the database
        // (the driver has no schema level), both tables in sqlite_master's
        // name order.
        assert_eq!(catalog.databases.len(), 1);
        assert_eq!(catalog.databases[0].name, "main");
        assert_eq!(catalog.databases[0].schemas.len(), 1);
        let schema = &catalog.databases[0].schemas[0];
        assert_eq!(schema.name, "main");
        assert_eq!(
            schema.tables,
            vec![
                "events".to_string(),
                "orders".to_string(),
                "users".to_string()
            ]
        );

        // The session stays for the reads and commits that follow (N4/N5).
        assert!(
            adapter.session().lock().unwrap().is_open(),
            "the live session is kept"
        );
    }

    #[test]
    fn a_bad_database_file_answers_an_error_and_the_adapter_survives() {
        let dir = temp_dir("bad");
        let bad = dir.join("bad.db");
        std::fs::write(&bad, b"this is not a database").unwrap();
        let good = dir.join("good.db");
        create_sqlite_file(&good);
        let store_path = dir.join("connections.json");
        save_connection(
            &store_path,
            sqlite_config("bad", Some(bad.to_string_lossy().into_owned())),
        );
        save_connection(
            &store_path,
            sqlite_config("good", Some(good.to_string_lossy().into_owned())),
        );

        let mut adapter = LiveAdapter::new(Arc::new(
            FileConnectionRepository::open(&store_path).unwrap(),
        ));
        assert!(adapter.begin_job(AdapterJob::OpenConnection {
            generation: 1,
            id: "bad".into()
        }));
        let error = poll_open(&mut adapter).expect_err("the bad file does not open");
        assert!(!error.is_empty(), "the failure carries a sentence: {error}");

        // The adapter is not poisoned: the good connection opens after the
        // failure, and the session replaces the never-opened one.
        assert!(adapter.begin_job(AdapterJob::OpenConnection {
            generation: 2,
            id: "good".into()
        }));
        let catalog = poll_open(&mut adapter).expect("the good connection opens after the failure");
        assert_eq!(catalog.databases[0].schemas[0].tables.len(), 3);
    }

    #[test]
    fn an_unknown_connection_answers_a_sentence() {
        let dir = temp_dir("unknown");
        let store_path = dir.join("connections.json");
        let mut adapter = LiveAdapter::new(Arc::new(
            FileConnectionRepository::open(&store_path).unwrap(),
        ));
        assert!(adapter.begin_job(AdapterJob::OpenConnection {
            generation: 1,
            id: "nope".into()
        }));
        let error = poll_open(&mut adapter).expect_err("an unknown id is a failure");
        assert!(
            error.contains("no connection"),
            "the sentence names it: {error}"
        );
    }

    #[test]
    fn native_table_count_uses_only_valid_fresh_driver_evidence() {
        use datazen_driver_api::CountStrategy::{Estimated, Exact, Unsupported};
        use NativeTableRowCount as Count;

        assert_eq!(
            native_table_row_count(Some(0), Some(Exact)),
            Count::Exact(0)
        );
        assert_eq!(
            native_table_row_count(Some(5_000_000_001), Some(Exact)),
            Count::Exact(5_000_000_001),
        );
        assert_eq!(
            native_table_row_count(Some(7), Some(Estimated)),
            Count::Estimated(7),
        );
        for (value, kind) in [
            (Some(8), Some(Unsupported)),
            (Some(-1), Some(Estimated)),
            (None, Some(Exact)),
            (Some(8), None),
            (None, None),
        ] {
            assert_eq!(native_table_row_count(value, kind), Count::Unknown);
        }
    }

    /// Poll the adapter until its read job answers.
    fn poll_native_read(adapter: &mut LiveAdapter) -> Result<NativeTablePage, String> {
        for _ in 0..300 {
            for delivery in adapter.poll_jobs() {
                if let AdapterDelivery::NativeTablePage { page, .. } = delivery {
                    return page;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the read job never answered");
    }

    #[test]
    fn native_table_read_carries_the_scoped_driver_column_types() {
        let root = tempfile::tempdir().expect("disposable SQLite database");
        let mut adapter = opened_adapter(root.path());
        for (generation, table, names, types) in [
            (2, "users", &["id", "name"][..], &["INTEGER", "TEXT"][..]),
            (
                3,
                "orders",
                &["id", "user_id", "note"][..],
                &["INTEGER", "INTEGER", "TEXT"][..],
            ),
        ] {
            assert!(adapter.begin_job(AdapterJob::ReadTable {
                generation,
                table: table.into(),
                page: 0,
                page_size: 25,
                sort: None,
                filter: None,
                structured: vec![],
            }));
            let read = poll_native_read(&mut adapter).expect("the scoped table read succeeds");
            assert_eq!(read.page.table, table);
            assert_eq!(
                read.page
                    .columns
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>(),
                names
            );
            assert_eq!(
                read.column_types
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>(),
                types
            );
        }
    }

    fn poll_read(adapter: &mut LiveAdapter) -> Result<TablePage, String> {
        poll_native_read(adapter).map(|read| {
            assert_eq!(
                read.row_count,
                NativeTableRowCount::Exact(u64::from(read.page.total_rows)),
                "the existing fixture uses the default exact count",
            );
            read.page
        })
    }

    /// Poll the adapter until its structure job answers (E1).
    fn poll_structure(adapter: &mut LiveAdapter, table: &str) -> Result<TableStructure, String> {
        for _ in 0..300 {
            for delivery in adapter.poll_jobs() {
                if let AdapterDelivery::StructureRead {
                    table: answered,
                    structure,
                    ..
                } = delivery
                {
                    if answered == table {
                        return structure;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the structure job never answered");
    }

    #[test]
    fn bound_structure_dispatch_rejects_a_superseded_sqlite_session() {
        use datazen_ui_api::NativeStructureTarget;
        let dir = temp_dir("bound-structure");
        let store = dir.join("connections.json");
        let a = dir.join("first.db");
        let b = dir.join("second.db");
        create_sqlite_file_with_shared(&a, Some("first_only"));
        create_sqlite_file_with_shared(&b, Some("second_only"));
        let before = [std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap()];
        let mut first = sqlite_config("first", Some(a.to_string_lossy().into_owned()));
        first.read_only = true;
        let mut second = sqlite_config("second", Some(b.to_string_lossy().into_owned()));
        second.read_only = true;
        save_connection(&store, first);
        save_connection(&store, second);
        let mut adapter = LiveAdapter::with_data_dir(
            Arc::new(FileConnectionRepository::open(&store).unwrap()),
            &dir,
        );
        let open = |adapter: &mut LiveAdapter, session, connection: &str| {
            assert!(adapter.begin_job(AdapterJob::OpenConnection {
                generation: session,
                id: connection.into()
            }));
            let catalog = poll_open(adapter).unwrap();
            let (db, schema) = catalog
                .databases
                .iter()
                .find_map(|db| {
                    db.schemas
                        .iter()
                        .find(|schema| schema.tables.iter().any(|name| name == "shared"))
                        .map(|schema| (db, schema))
                })
                .unwrap();
            NativeStructureTarget {
                connection: connection.into(),
                session,
                database: db.name.clone(),
                schema: schema.name.clone(),
                table: "shared".into(),
            }
        };
        let read = |adapter: &mut LiveAdapter, generation, target: &NativeStructureTarget| {
            assert!(adapter.begin_job(AdapterJob::ReadBoundStructure {
                generation,
                target: target.clone()
            }));
            for _ in 0..300 {
                for delivered in adapter.poll_jobs() {
                    if let AdapterDelivery::BoundStructure {
                        generation: got,
                        target: owner,
                        result,
                    } = delivered
                    {
                        assert_eq!(got, generation);
                        assert_eq!(&owner, target);
                        return result;
                    }
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("bound read did not answer")
        };
        let read_rows = |adapter: &mut LiveAdapter, generation, target: &NativeStructureTarget| {
            assert!(adapter.begin_job(AdapterJob::ReadBoundTable {
                generation,
                target: target.clone(),
                page: 0,
                page_size: 5,
                sort: None,
                filter: None,
                structured: vec![],
                value_search: None,
            }));
            for _ in 0..300 {
                for delivery in adapter.poll_jobs() {
                    if let AdapterDelivery::BoundTable {
                        generation: got,
                        target: owner,
                        result,
                    } = delivery
                    {
                        assert_eq!(got, generation);
                        assert_eq!(&owner, target);
                        return result.map(|page| page.page.rows);
                    }
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("bound row job did not answer")
        };
        let first = open(&mut adapter, 1, "first");
        assert_eq!(
            read(&mut adapter, 80, &first).unwrap().columns[0].name,
            "first_only"
        );
        assert_eq!(
            read_rows(&mut adapter, 90, &first).unwrap(),
            vec![vec!["first_only".to_owned()]]
        );
        let second = open(&mut adapter, 2, "second");
        assert!(read_rows(&mut adapter, 91, &first).is_err());
        assert_eq!(
            read_rows(&mut adapter, 92, &second).unwrap(),
            vec![vec!["second_only".to_owned()]]
        );
        assert!(read(&mut adapter, 81, &first).is_err());
        assert_eq!(
            read(&mut adapter, 82, &second).unwrap().columns[0].name,
            "second_only"
        );
        assert_eq!(
            [std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap()],
            before
        );
    }

    #[test]
    fn widget_fifo_reports_stale_sql_pool_before_resolving_widget() {
        let dir = temp_dir("widget-superseded-pool");
        let mut adapter = opened_adapter(&dir);
        let mut owner = QueuedSqlAdmission::snapshot(&adapter.session.lock().unwrap()).unwrap();
        owner.pool_id.push_str("-superseded");
        adapter
            .jobs
            .lock()
            .unwrap()
            .send(HostJob::WidgetBars {
                generation: 20,
                id: 999,
                session: QueuedSqlAdmission::ExactSql(Some(owner)),
            })
            .unwrap();
        for _ in 0..300 {
            for answer in adapter.poll_jobs() {
                if let AdapterDelivery::WidgetBarsRead {
                    generation: 20,
                    id: 999,
                    bars,
                } = answer
                {
                    assert_eq!(
                        bars.unwrap_err(),
                        "The SQL connection changed before the widget could run."
                    );
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("missing stale widget reply");
    }

    #[test]
    fn remaining_read_only_fifo_routes_report_stale_pool_without_querying_it() {
        let dir = temp_dir("read-admission-old-pool");
        let mut adapter = opened_adapter(&dir);
        let stale = || {
            let mut owner = QueuedSqlAdmission::snapshot(&adapter.session.lock().unwrap()).unwrap();
            owner.pool_id.push_str("-superseded");
            QueuedSqlAdmission::ExactSql(Some(owner))
        };
        for job in [
            HostJob::ExplainQuery {
                generation: 20,
                session: stale(),
                sql: "SELECT 1".into(),
                stop: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                target: None,
            },
            HostJob::InboundRefs {
                generation: 21,
                session: stale(),
                table: "orders".into(),
            },
            HostJob::ValueSearch {
                generation: 22,
                session: stale(),
                value: "fixture".into(),
                mode: "contains".into(),
            },
        ] {
            adapter.jobs.lock().unwrap().send(job).unwrap();
        }
        let mut replies = [false; 3];
        for _ in 0..300 {
            for answer in adapter.poll_jobs() {
                let (i, error) = match answer {
                    AdapterDelivery::QueryExplained {
                        generation: 20,
                        result,
                    } => (0, result.err()),
                    AdapterDelivery::InboundRefsRead {
                        generation: 21,
                        refs,
                        ..
                    } => (1, refs.err()),
                    AdapterDelivery::ValueSearched {
                        generation: 22,
                        hits,
                    } => (2, hits.err()),
                    _ => continue,
                };
                assert!(error.unwrap().starts_with("The SQL connection changed"));
                replies[i] = true;
            }
            if replies.iter().all(|received| *received) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("missing stale read replies: {replies:?}");
    }

    #[test]
    fn structure_fifo_rejects_an_old_pool_for_the_same_profile_and_generation() {
        let dir = temp_dir("structure-old-pool");
        let mut adapter = opened_adapter(&dir);
        let mut previous = QueuedSqlAdmission::snapshot(&adapter.session.lock().unwrap()).unwrap();
        previous.pool_id.push_str("-superseded");
        adapter
            .jobs
            .lock()
            .unwrap()
            .send(HostJob::ReadStructure {
                generation: 2,
                table: "orders".into(),
                session: QueuedSqlAdmission::ExactSql(Some(previous)),
            })
            .unwrap();
        assert!(poll_structure(&mut adapter, "orders")
            .unwrap_err()
            .starts_with("The SQL connection changed"));
        assert!(adapter.begin_job(AdapterJob::ReadStructure {
            generation: 3,
            table: "orders".into(),
        }));
        assert!(!poll_structure(&mut adapter, "orders")
            .unwrap()
            .columns
            .is_empty());
    }

    #[test]
    fn structure_jobs_answer_the_four_segments_from_sqlite() {
        let dir = temp_dir("structure");
        let mut adapter = opened_adapter(&dir);

        assert!(adapter.begin_job(AdapterJob::ReadStructure {
            generation: 2,
            table: "orders".into(),
        }));
        let structure = poll_structure(&mut adapter, "orders").expect("the structure reads");
        // The four segments, one job: the columns, the unique index, the
        // foreign key, and the driver's own DDL render.
        let names: Vec<&str> = structure
            .columns
            .iter()
            .map(|column| column.name.as_str())
            .collect();
        assert_eq!(names, vec!["id", "user_id", "note"]);
        assert!(
            structure
                .indexes
                .iter()
                .any(|index| index.name == "idx_orders_note" && index.unique),
            "the unique index is in the answer: {:?}",
            structure.indexes
        );
        assert_eq!(
            structure.foreign_keys.len(),
            1,
            "{:?}",
            structure.foreign_keys
        );
        let key = &structure.foreign_keys[0];
        assert_eq!(key.columns, vec!["user_id".to_string()]);
        assert_eq!(key.target_table, "users");
        assert!(!structure.ddl.is_empty(), "the DDL segment renders");
    }

    #[test]
    fn a_structure_job_for_an_unknown_table_answers_a_sentence() {
        let dir = temp_dir("structure-missing");
        let mut adapter = opened_adapter(&dir);
        assert!(adapter.begin_job(AdapterJob::ReadStructure {
            generation: 2,
            table: "nope".into(),
        }));
        let error =
            poll_structure(&mut adapter, "nope").expect_err("an unknown table is a failure");
        assert_eq!(
            error,
            "The live catalog does not contain this table. Refresh the catalog and retry."
        );
    }

    /// Poll the adapter until its bars job answers (E2).
    fn poll_bars(adapter: &mut LiveAdapter, id: u64) -> Result<Vec<(String, u32)>, String> {
        for _ in 0..300 {
            for delivery in adapter.poll_jobs() {
                if let AdapterDelivery::WidgetBarsRead {
                    id: answered, bars, ..
                } = delivery
                {
                    if answered == id {
                        return bars;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the bars job never answered");
    }

    #[test]
    fn basic_draft_rejects_same_id_reconnect_or_namespace_or_revision_change() {
        let original = QueuedSqlOwner {
            connection: "same".into(),
            generation: 1,
            handle_id: "prior".into(),
            pool_id: "prior".into(),
        };
        let successor = QueuedSqlOwner {
            connection: "same".into(),
            generation: 2,
            handle_id: "next".into(),
            pool_id: "next".into(),
        };
        assert!(same_basic_dashboard_sql_source(
            &original,
            "main",
            4,
            Some(&original),
            Some("main"),
            4
        ));
        assert!(!same_basic_dashboard_sql_source(
            &original,
            "main",
            4,
            Some(&successor),
            Some("main"),
            4
        ));
        assert!(!same_basic_dashboard_sql_source(
            &original,
            "main",
            4,
            Some(&original),
            Some("other"),
            4
        ));
        assert!(!same_basic_dashboard_sql_source(
            &original,
            "main",
            4,
            Some(&original),
            Some("main"),
            5
        ));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn basic_draft_commit_checks_gate_cancels_and_rejects_same_id_reconnect() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let mut adapter = opened_adapter(dir);
        let board = adapter.create_first_native_dashboard("Synthetic").unwrap();
        let board_path = dir.join("dashboards.json");
        let workflow_path = dir.join("workflows.json");
        let original_board = std::fs::read(&board_path).unwrap();
        let original_workflows = std::fs::read(&workflow_path).ok();
        let db_path = dir.join("live.db");
        let original_db = std::fs::read(&db_path).unwrap();
        let not_sql = "deliberately not executable!";
        let assert_no_write = || {
            assert_eq!(std::fs::read(&board_path).unwrap(), original_board);
            assert_eq!(std::fs::read(&workflow_path).ok(), original_workflows);
            assert_eq!(std::fs::read(&db_path).unwrap(), original_db);
        };

        let canceled = adapter
            .prepare_native_basic_dashboard_sql_draft(&board.id)
            .unwrap();
        adapter.cancel_native_basic_dashboard_sql_draft(&canceled);
        assert!(adapter
            .commit_basic_dashboard_sql_draft(&canceled, "Test", not_sql)
            .is_err());
        assert_no_write();

        let stale = adapter
            .prepare_native_basic_dashboard_sql_draft(&board.id)
            .unwrap();
        assert!(adapter.begin_job(AdapterJob::OpenConnection {
            generation: 2,
            id: "live".into()
        }));
        poll_open(&mut adapter).unwrap();
        assert!(adapter
            .commit_basic_dashboard_sql_draft(&stale, "Test", not_sql)
            .unwrap_err()
            .contains("source changed"));
        assert_no_write();
        adapter.cancel_native_basic_dashboard_sql_draft(&stale);

        let lease = adapter
            .prepare_native_basic_dashboard_sql_draft(&board.id)
            .unwrap();
        let gate = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(dir.join(".datazen-dashboard-writer-v1.lock"))
            .unwrap();
        gate.try_lock().unwrap();
        assert!(adapter
            .commit_basic_dashboard_sql_draft(&lease, "Test", not_sql)
            .unwrap_err()
            .contains("preflight failed"));
        assert_no_write();
        drop(gate);

        adapter
            .commit_basic_dashboard_sql_draft(&lease, "Test", not_sql)
            .unwrap();
        assert!(adapter
            .commit_basic_dashboard_sql_draft(&lease, "Test", not_sql)
            .is_err());
        let saved = dashboard_rules::get_dashboard(
            &crate::dashboards::host_scope(),
            adapter.dashboard_store.as_ref(),
            &board.id,
        )
        .unwrap();
        let [widget] = saved.widgets.as_slice() else {
            panic!("exactly one report should be saved");
        };
        let recipe = futures_executor::block_on(
            adapter
                .workflows
                .get(&crate::dashboards::host_scope(), &widget.workflow_id),
        )
        .unwrap();
        assert_eq!(recipe.database.as_deref(), Some("main"));
        assert_eq!(recipe.connection.as_deref(), Some("live"));
        assert!(
            matches!(recipe.steps.as_slice(), [WorkflowStep::Query { sql, .. }] if sql == not_sql)
        );
        assert_eq!(std::fs::read(&db_path).unwrap(), original_db);
        assert!(!dir.join("workflow-run-history.json").exists());
    }

    #[cfg(all(target_os = "linux", feature = "native-basic-dashboard-drawer"))]
    #[test]
    fn basic_selected_board_add_does_not_fall_through_to_default_or_write_on_stale_target() {
        let scratch = tempfile::tempdir().unwrap();
        let dir = scratch.path();
        let mut adapter = opened_adapter(dir);
        let a = adapter.create_first_native_dashboard("A/default").unwrap();
        adapter
            .save_dashboard_widget("A kept", "SELECT 'A' AS label, 1 AS value")
            .unwrap();
        let scope = crate::dashboards::host_scope();
        let mut b = dashboard_rules::get_dashboard(&scope, adapter.dashboard_store.as_ref(), &a.id)
            .unwrap();
        b.id = "48ad585e-a70b-4fb8-8906-2948e3c9df8f".to_owned();
        b.name = "B/selected".into();
        b.widgets.clear();
        let b_id = b.id.clone();
        dashboard_rules::save_dashboard(&scope, adapter.dashboard_store.as_ref(), b).unwrap();
        let host = crate::dashboards::HostWidgets::new(
            Arc::clone(&adapter.workflows),
            Arc::clone(&adapter.dashboard_store),
        )
        .with_report_database(Some("main".into()));
        let original_b = futures_executor::block_on(create_widget_from_sql(
            &scope,
            &host,
            &b_id,
            "live",
            "SELECT 'B' AS label, 2 AS value",
            Some("B kept".into()),
            ViewMode::Chart,
            None,
        ))
        .unwrap();
        drop(host);
        let board_path = dir.join("dashboards.json");
        let recipes = dir.join("workflows.json");
        let read_board = || {
            serde_json::from_slice::<serde_json::Value>(&std::fs::read(&board_path).unwrap())
                .unwrap()
        };
        let before = read_board();
        let before_recipes = std::fs::read(&recipes).unwrap();
        let before_db = std::fs::read(dir.join("live.db")).unwrap();
        let lease = adapter
            .prepare_selected_basic_dashboard_sql_draft(&b_id)
            .unwrap();
        adapter
            .save_native_basic_dashboard_sql_draft(&lease, "B new", "intentionally not executed")
            .unwrap();
        let after = read_board();
        assert_eq!(after["dashboards"], before["dashboards"]);
        let new_rows = after["widgets"].as_array().unwrap();
        assert_eq!(&new_rows[..2], before["widgets"].as_array().unwrap());
        assert_eq!(new_rows.len(), 3);
        assert_eq!(new_rows[2]["dashboardId"], b_id);
        assert_eq!(new_rows[2]["sortOrder"], 1);
        assert_eq!(new_rows[2]["title"], "B new");
        assert_eq!(new_rows[1]["id"], original_b.widget.id);
        let stored_workflows = std::fs::read(&recipes).unwrap();
        let old: Vec<serde_json::Value> = serde_json::from_slice(&before_recipes).unwrap();
        let new: Vec<serde_json::Value> = serde_json::from_slice(&stored_workflows).unwrap();
        assert_eq!(&new[..old.len()], old.as_slice());
        assert_eq!(new.len(), old.len() + 1);
        let created_workflow_id = new_rows[2]["workflowId"].as_str().unwrap();
        let created =
            futures_executor::block_on(adapter.workflows.get(&scope, created_workflow_id)).unwrap();
        assert_eq!(created.database.as_deref(), Some("main"));
        assert_eq!(created.connection.as_deref(), Some("live"));
        assert!(matches!(created.steps.as_slice(),
            [WorkflowStep::Query { sql, .. }] if sql == "intentionally not executed"));

        let changed = adapter
            .prepare_selected_basic_dashboard_sql_draft(&b_id)
            .unwrap();
        let b = adapter
            .resolve_native_dashboard_board(&b_id)
            .unwrap()
            .unwrap();
        let rename = adapter
            .rename_native_dashboard_board(datazen_ui_api::native_dashboard_board_rename::Request {
                expected: b,
                name: "B changed".into(),
            })
            .unwrap();
        assert!(matches!(
            rename,
            datazen_ui_api::native_dashboard_board_rename::Outcome::Renamed(_)
        ));
        let rename_snapshot = std::fs::read(&board_path).unwrap();
        assert!(adapter
            .save_native_basic_dashboard_sql_draft(&changed, "Never", "SELECT 7")
            .is_err());
        assert_eq!(std::fs::read(&recipes).unwrap(), stored_workflows);
        assert_eq!(std::fs::read(&board_path).unwrap(), rename_snapshot);
        adapter.cancel_native_basic_dashboard_sql_draft(&changed);

        let deleted = adapter
            .prepare_selected_basic_dashboard_sql_draft(&b_id)
            .unwrap();
        let b = adapter
            .resolve_native_dashboard_board(&b_id)
            .unwrap()
            .unwrap();
        let review = adapter
            .prepare_native_dashboard_delete(&datazen_ui_api::native_dashboard_delete::Target {
                board: b,
                widget: None,
            })
            .unwrap();
        adapter.confirm_native_dashboard_delete(&review).unwrap();
        assert!(adapter
            .resolve_native_dashboard_board(&b_id)
            .unwrap()
            .is_none());
        let deleted_snapshot = std::fs::read(&board_path).unwrap();
        assert!(adapter
            .save_native_basic_dashboard_sql_draft(&deleted, "Never", "SELECT 7")
            .is_err());
        assert_eq!(std::fs::read(&recipes).unwrap(), stored_workflows);
        assert_eq!(std::fs::read(&board_path).unwrap(), deleted_snapshot);
        assert_eq!(std::fs::read(dir.join("live.db")).unwrap(), before_db);
        assert!(!dir.join("workflow-run-history.json").exists());
        assert_eq!(
            dashboard_rules::get_dashboard(&scope, adapter.dashboard_store.as_ref(), &a.id)
                .unwrap()
                .widgets
                .len(),
            1
        );
    }

    #[cfg(all(target_os = "linux", feature = "native-basic-dashboard-drawer"))]
    #[test]
    fn basic_selected_sql_drawer_mounted_saves_only_selected_and_reopens_idle() {
        use datazen_ui::{app_poll, view, AppState};
        use datazen_ui_api::NativeDashboardWidgetSource;
        use rune::{Env, Ime, Key, KeyEvent, Mods, Runtime};
        fn settle(rt: &mut Runtime<AppState>) {
            for _ in 0..20 {
                rt.frame(1.0 / 60.0);
            }
        }
        fn click(rt: &mut Runtime<AppState>, key: &str) {
            settle(rt);
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("unmounted {key}"));
            rt.pointer_move(x, y);
            rt.frame(1.0 / 60.0);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            settle(rt);
        }
        fn type_text(rt: &mut Runtime<AppState>, key: &str, value: &str) {
            click(rt, key);
            rt.ime(Ime::Commit(value.into()));
            settle(rt);
        }
        let scratch = tempfile::tempdir().unwrap();
        let dir = scratch.path();
        let mut adapter = opened_adapter(dir);
        let a = adapter.create_first_native_dashboard("Same name").unwrap();
        let scope = crate::dashboards::host_scope();
        let mut b = dashboard_rules::get_dashboard(&scope, adapter.dashboard_store.as_ref(), &a.id)
            .unwrap();
        b.id = "48ad585e-a70b-4fb8-8906-2948e3c9df8f".into();
        let b_id = b.id.clone();
        dashboard_rules::save_dashboard(&scope, adapter.dashboard_store.as_ref(), b).unwrap();
        let old_a = adapter.read_native_dashboard(&a.id).unwrap().unwrap();
        let board_path = dir.join("dashboards.json");
        let recipe_path = dir.join("workflows.json");
        let before_board = std::fs::read(&board_path).unwrap();
        let before_recipes = std::fs::read(&recipe_path).ok();
        let before_db = std::fs::read(dir.join("live.db")).unwrap();
        let unchanged = || {
            assert_eq!(std::fs::read(&board_path).unwrap(), before_board);
            assert_eq!(std::fs::read(&recipe_path).ok(), before_recipes);
            assert_eq!(std::fs::read(dir.join("live.db")).unwrap(), before_db);
        };

        let mut rt = Runtime::new(
            AppState::default(),
            view,
            (960.0, 640.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.state.desktop = Box::new(adapter);
        rt.poll = Some(app_poll);
        click(&mut rt, "rail-dashboards");
        click(&mut rt, &format!("dashboard-exact-board-{b_id}"));
        click(&mut rt, "dashboard-exact-basic-add");
        for by_escape in [false, true] {
            assert!(rt.find("widget-editor-drawer-panel").is_some());
            type_text(&mut rt, "dashboard-basic-draft-title", "Discard this");
            if by_escape {
                rt.key(KeyEvent {
                    key: Key::Escape,
                    mods: Mods::default(),
                });
                settle(&mut rt);
            } else {
                click(&mut rt, "dashboard-basic-draft-cancel");
            }
            assert!(rt.find("widget-editor-drawer-panel").is_none());
            unchanged();
            // Exact Add opener regains focus; Enter reopens B without a click.
            rt.key(KeyEvent {
                key: Key::Enter,
                mods: Mods::default(),
            });
            settle(&mut rt);
        }
        assert!(rt.find("widget-editor-drawer-panel").is_some());
        type_text(&mut rt, "dashboard-basic-draft-title", "B only");
        type_text(
            &mut rt,
            "dashboard-basic-draft-sql",
            "INSERT INTO users(name) VALUES ('unexpected')",
        );
        let gate = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(dir.join(".datazen-dashboard-writer-v1.lock"))
            .unwrap();
        gate.try_lock().unwrap();
        click(&mut rt, "dashboard-basic-draft-save");
        assert!(rt.find("dashboard-basic-draft-error").is_some());
        assert!(rt.find("widget-editor-drawer-panel").is_some());
        unchanged();
        drop(gate);
        click(&mut rt, "dashboard-basic-draft-save");
        assert!(rt.find("widget-editor-drawer-panel").is_none());
        drop(rt);

        let reopened = LiveAdapter::with_data_dir(
            Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap()),
            dir,
        );
        let new_a = reopened.read_native_dashboard(&a.id).unwrap().unwrap();
        assert_eq!(old_a.board, new_a.board);
        assert!(new_a.widgets.is_empty());
        let board_b = reopened.read_native_dashboard(&b_id).unwrap().unwrap();
        let [saved] = board_b.widgets.as_slice() else {
            panic!("expected one B report");
        };
        assert_eq!(saved.title, "B only");
        assert!(matches!(
            saved.source,
            NativeDashboardWidgetSource::IdleSqlTable
        ));
        assert_eq!(std::fs::read(dir.join("live.db")).unwrap(), before_db);
        assert!(!dir.join("workflow-run-history.json").exists());
    }

    #[cfg(all(target_os = "linux", feature = "native-basic-dashboard-drawer"))]
    #[test]
    fn basic_sql_drawer_mounted_cancel_escape_and_retry_exact_save() {
        use datazen_ui::{app_poll, view, AppState};
        use rune::{Env, Ime, Key, KeyEvent, Mods, Runtime};
        fn settle(rt: &mut Runtime<AppState>) {
            for _ in 0..16 {
                rt.frame(1.0 / 60.0);
            }
        }
        fn click(rt: &mut Runtime<AppState>, key: &str) {
            settle(rt);
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("unmounted {key}"));
            rt.pointer_move(x, y);
            rt.frame(1.0 / 60.0);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            settle(rt);
        }
        fn type_text(rt: &mut Runtime<AppState>, key: &str, value: &str) {
            click(rt, key);
            rt.ime(Ime::Commit(value.into()));
            settle(rt);
        }
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let mut adapter = opened_adapter(dir);
        let board = adapter.create_first_native_dashboard("Synthetic").unwrap();
        assert!(adapter.supports_native_basic_dashboard_sql_draft(&board.id));
        assert!(!adapter.supports_native_basic_dashboard_sql_draft("other"));
        let board_path = dir.join("dashboards.json");
        let workflow_path = dir.join("workflows.json");
        let old_board = std::fs::read(&board_path).unwrap();
        let old_workflows = std::fs::read(&workflow_path).ok();
        let original_db = std::fs::read(dir.join("live.db")).unwrap();
        let assert_unchanged = || {
            assert_eq!(std::fs::read(&board_path).unwrap(), old_board);
            assert_eq!(std::fs::read(&workflow_path).ok(), old_workflows);
        };

        let mut rt = Runtime::new(
            AppState::default(),
            view,
            (960.0, 640.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.state.desktop = Box::new(adapter);
        rt.poll = Some(app_poll);
        click(&mut rt, "rail-dashboards");
        click(&mut rt, "dashboard-add-widget");
        assert!(rt.find("widget-editor-drawer-panel").is_some());
        assert!(rt.find("widget-form").is_none());
        type_text(&mut rt, "dashboard-basic-draft-title", "Discard");
        click(&mut rt, "dashboard-basic-draft-cancel");
        assert!(rt.find("widget-editor-drawer-panel").is_none());
        assert_unchanged();

        click(&mut rt, "dashboard-add-widget");
        type_text(&mut rt, "dashboard-basic-draft-title", "Escape");
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        settle(&mut rt);
        assert!(rt.find("widget-editor-drawer-panel").is_none());
        assert_unchanged();

        click(&mut rt, "dashboard-add-widget");
        type_text(&mut rt, "dashboard-basic-draft-title", "Keep after failure");
        let query = "not executable but stored";
        type_text(&mut rt, "dashboard-basic-draft-sql", query);
        let gate = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(dir.join(".datazen-dashboard-writer-v1.lock"))
            .unwrap();
        gate.try_lock().unwrap();
        click(&mut rt, "dashboard-basic-draft-save");
        assert!(rt.find("dashboard-basic-draft-error").is_some());
        assert!(rt.find("widget-editor-drawer-panel").is_some());
        assert_unchanged();
        drop(gate);
        click(&mut rt, "dashboard-basic-draft-save");
        assert!(rt.find("widget-editor-drawer-panel").is_none());
        let saved = rt.state.desktop.dashboard_widgets().unwrap();
        let [row] = saved.as_slice() else {
            panic!("expected one saved report");
        };
        assert_eq!(row.title, "Keep after failure");
        let recipes = std::fs::read_to_string(workflow_path).unwrap();
        assert!(recipes.contains(query));
        assert_eq!(std::fs::read(dir.join("live.db")).unwrap(), original_db);
        assert!(!dir.join("workflow-run-history.json").exists());
    }

    #[test]
    fn legacy_widget_bars_refuses_disabled_card_but_reads_enabled_sibling() {
        let scratch = tempfile::tempdir().unwrap();
        let mut adapter = opened_adapter(scratch.path());
        let first = adapter
            .save_dashboard_widget("A enabled", "SELECT 'A' AS label, 1 AS value")
            .unwrap();
        let second = adapter
            .save_dashboard_widget("B disabled", "SELECT 'B' AS label, 2 AS value")
            .unwrap();
        let scope = crate::dashboards::host_scope();
        let board_id = crate::dashboards::DEFAULT_DASHBOARD_ID;
        let mut board =
            dashboard_rules::get_dashboard(&scope, adapter.dashboard_store.as_ref(), board_id)
                .unwrap();
        let b = board
            .widgets
            .iter_mut()
            .find(|w| crate::dashboards::widget_ui_id(&w.id) == second)
            .unwrap();
        assert!(b.enabled);
        b.enabled = false;
        dashboard_rules::save_dashboard(&scope, adapter.dashboard_store.as_ref(), board).unwrap();

        // Both normal read jobs are admitted to the worker; trusted host
        // eligibility, not UI visibility, decides whether the query runs.
        assert!(adapter.begin_job(AdapterJob::WidgetBars {
            generation: 2,
            id: second
        }));
        assert_eq!(
            poll_bars(&mut adapter, second).unwrap_err(),
            "This dashboard report is disabled."
        );
        assert!(adapter.begin_job(AdapterJob::WidgetBars {
            generation: 3,
            id: first
        }));
        assert_eq!(
            poll_bars(&mut adapter, first).unwrap(),
            vec![("A".into(), 1)]
        );
    }

    #[test]
    fn widget_bars_jobs_answer_from_sqlite() {
        let dir = temp_dir("bars");
        let mut adapter = opened_adapter(&dir);
        let id = adapter
            .save_dashboard_widget("Counts", "SELECT 'x' AS label, 42 AS value")
            .expect("the widget saves");
        assert!(adapter.begin_job(AdapterJob::WidgetBars { generation: 2, id }));
        let bars = poll_bars(&mut adapter, id).expect("the bars read");
        assert_eq!(
            bars,
            vec![("x".to_string(), 42)],
            "the query's two columns are the chart"
        );

        // E2: the synchronous bars path stays closed — the query is
        // unbounded IO and never the frame loop's to wait for.
        let refused = adapter.widget_bars(id).expect_err("the sync path refuses");
        assert!(
            refused.contains("bars job"),
            "the sentence names the job path: {refused}"
        );
    }

    #[test]
    fn ordinary_widget_uses_its_saved_source_not_the_active_other_profile() {
        let scratch = tempfile::tempdir().unwrap();
        let dir = scratch.path();
        let db_a = dir.join("first.db");
        let db_b = dir.join("second.db");
        // Identical table and SELECT in two databases. Without the new
        // constraint each widget would return the other source's data.
        for (file, label, number) in [(&db_a, "A-actual", 11), (&db_b, "B-actual", 77)] {
            let db = rusqlite::Connection::open(file).unwrap();
            db.execute("CREATE TABLE chart (label TEXT,value INTEGER)", [])
                .unwrap();
            db.execute("INSERT INTO chart VALUES (?1,?2)", (label, number))
                .unwrap();
        }
        let original_a = std::fs::read(&db_a).unwrap();
        let original_b = std::fs::read(&db_b).unwrap();
        let connections = dir.join("connections.json");
        for (id, path) in [("profile-A", &db_a), ("profile-B", &db_b)] {
            let mut cfg = sqlite_config(id, Some(path.to_string_lossy().into_owned()));
            cfg.read_only = true;
            save_connection(&connections, cfg);
        }
        let mut adapter = LiveAdapter::with_file_repository(
            Arc::new(FileConnectionRepository::open(&connections).unwrap()),
            dir,
        );
        assert!(
            !adapter.supports_native_legacy_dashboard_report(),
            "ordinary route only"
        );
        let open = |adapter: &mut LiveAdapter, generation, id: &str| {
            assert!(adapter.begin_job(AdapterJob::OpenConnection {
                generation,
                id: id.into()
            }));
            poll_open(adapter).expect("separate real SQLite profile");
        };
        let read = |adapter: &mut LiveAdapter, generation, id| {
            assert!(adapter.begin_job(AdapterJob::WidgetBars { generation, id }));
            poll_bars(adapter, id)
        };
        let sql = "SELECT label, value FROM chart";
        open(&mut adapter, 1, "profile-A");
        let a = adapter
            .save_dashboard_widget("Repeated title", sql)
            .unwrap();
        assert_eq!(
            read(&mut adapter, 2, a).unwrap(),
            vec![("A-actual".into(), 11)]
        );
        open(&mut adapter, 3, "profile-B");
        let b = adapter
            .save_dashboard_widget("Repeated title", sql)
            .unwrap();
        let wrong = read(&mut adapter, 4, a).unwrap_err();
        assert!(wrong.contains("saved SQL connection"));
        assert!(!wrong.contains("B-actual"));
        assert_eq!(
            read(&mut adapter, 5, b).unwrap(),
            vec![("B-actual".into(), 77)]
        );
        open(&mut adapter, 6, "profile-A");
        assert!(read(&mut adapter, 7, b)
            .unwrap_err()
            .contains("saved SQL connection"));
        assert_eq!(
            read(&mut adapter, 8, a).unwrap(),
            vec![("A-actual".into(), 11)]
        );
        assert!(
            std::fs::read(db_a).unwrap() == original_a
                && std::fs::read(db_b).unwrap() == original_b
        );
    }

    #[test]
    fn ordinary_widget_source_mounted_light_explicit_refusals_and_recovery() {
        use datazen_ui::{app_poll, view, AppState};
        use rune::{Env, Runtime};
        fn wait(
            rt: &mut Runtime<AppState>,
            ready: impl Fn(&Runtime<AppState>) -> bool,
            stage: &str,
        ) {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !ready(rt) {
                rt.frame(1.0 / 60.0);
                assert!(
                    std::time::Instant::now() < deadline,
                    "Dashboard mounted timeout: {stage}"
                );
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        fn dashboard(rt: &mut Runtime<AppState>) {
            // Saved reports use manual refresh by default.
            for key in ["rail-dashboards", "widget-refresh"] {
                wait(rt, |r| r.find(key).is_some(), key);
                let (x, y) = rt.find(key).unwrap();
                rt.pointer_move(x, y);
                rt.frame(1.0 / 60.0);
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                for _ in 0..6 {
                    rt.frame(1.0 / 60.0);
                }
            }
        }
        fn shows(r: &Runtime<AppState>, key: &str, text: &str) -> bool {
            r.elements()
                .iter()
                .any(|e| !e.exiting && e.path.contains(key) && e.text.as_deref() == Some(text))
        }
        for size in [(960.0, 640.0), (1440.0, 900.0)] {
            let scratch = tempfile::tempdir().unwrap();
            let dir = scratch.path();
            let (db_a, db_b) = (dir.join("a.db"), dir.join("b.db"));
            let store = dir.join("connections.json");
            for (path, id, label, n) in [
                (&db_a, "profile-A", "A-only", 23),
                (&db_b, "profile-B", "B-only", 97),
            ] {
                let db = rusqlite::Connection::open(path).unwrap();
                db.execute("CREATE TABLE chart(label TEXT,value INTEGER)", [])
                    .unwrap();
                db.execute("INSERT INTO chart VALUES (?1,?2)", (label, n))
                    .unwrap();
                drop(db);
                let mut config = sqlite_config(id, Some(path.to_string_lossy().into_owned()));
                config.read_only = true;
                save_connection(&store, config);
            }
            let make = || {
                LiveAdapter::with_file_repository(
                    Arc::new(FileConnectionRepository::open(&store).unwrap()),
                    dir,
                )
            };
            let open = |adapter: &mut LiveAdapter, generation, id: &str| {
                assert!(adapter.begin_job(AdapterJob::OpenConnection {
                    generation,
                    id: id.into()
                }));
                poll_open(adapter).unwrap();
            };
            let sql = "SELECT label, value FROM chart";
            let mut setup = make();
            open(&mut setup, 1, "profile-A");
            let a = setup.save_dashboard_widget("Same title", sql).unwrap();
            let current = setup.save_dashboard_widget("Saved source", sql).unwrap();
            let unbound = setup.save_dashboard_widget("Unbound", sql).unwrap();
            open(&mut setup, 2, "profile-B");
            let b = setup.save_dashboard_widget("Same title", sql).unwrap();
            let board = setup.native_dashboard_board().unwrap().unwrap();
            let reports = setup
                .read_native_dashboard(&board.id)
                .unwrap()
                .unwrap()
                .widgets;
            drop(setup);
            // Historical reports stored a connection without a database. Current
            // reports have both and refresh their saved target independently.
            let workflows = dir.join("workflows.json");
            let mut records: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&workflows).unwrap()).unwrap();
            for native_id in [a, b, unbound] {
                let report = reports
                    .iter()
                    .find(|widget| {
                        widget.source
                            == datazen_ui_api::NativeDashboardWidgetSource::LegacyDefaultChart {
                                native_id,
                            }
                    })
                    .unwrap();
                let row = records
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|r| r["id"] == report.workflow_id)
                    .unwrap();
                let mut spec: serde_yaml::Value =
                    serde_yaml::from_str(row["definitionYaml"].as_str().unwrap()).unwrap();
                let fields = spec.as_mapping_mut().unwrap();
                fields.remove(serde_yaml::Value::String("database".into()));
                if native_id == unbound {
                    fields.remove(serde_yaml::Value::String("connection".into()));
                }
                row["definitionYaml"] = serde_yaml::to_string(&spec).unwrap().into();
            }
            let workflow_bytes = serde_json::to_vec(&records).unwrap();
            std::fs::write(&workflows, &workflow_bytes).unwrap();
            let dashboard_bytes = std::fs::read(dir.join("dashboards.json")).unwrap();
            let a_bytes = std::fs::read(&db_a).unwrap();
            let b_bytes = std::fs::read(&db_b).unwrap();
            let mut rt = Runtime::new(
                AppState::default(),
                view,
                size,
                Env {
                    system_dark: false,
                    scale: 1.0,
                },
            );
            rt.state.desktop = Box::new(make());
            rt.state.sync_desktop_connections();
            rt.poll = Some(app_poll);
            let wrong = "请先打开此报表保存的 SQL 连接，再运行报表。";
            let missing = "此报表没有保存 SQL 连接。请打开所需连接，然后保存一份新报表。";
            let a_notice = format!("widget-chart-notice-{a}");
            let b_notice = format!("widget-chart-notice-{b}");
            let unbound_notice = format!("widget-chart-notice-{unbound}");
            let current_chart = format!("widget-chart-{current}");
            let a_chart = format!("widget-chart-{a}");
            let b_chart = format!("widget-chart-{b}");
            rt.state.open_connection("profile-B");
            wait(
                &mut rt,
                |r| r.state.connection_is_open("profile-B"),
                "real B opens",
            );
            dashboard(&mut rt);
            wait(
                &mut rt,
                |r| {
                    shows(r, &current_chart, "A-only 23")
                        && shows(r, &a_notice, wrong)
                        && shows(r, &unbound_notice, missing)
                        && r.find(&b_chart).is_some()
                },
                "B owns only its chart and A/unbound localized refusal",
            );
            assert!(rt.find(&a_chart).is_none(), "A cannot display B data");
            assert!(
                rt.find(&format!("widget-chart-{unbound}")).is_none(),
                "unbound record does not run on B"
            );
            rt.state.open_connection("profile-A");
            wait(
                &mut rt,
                |r| r.state.connection_is_open("profile-A"),
                "real A reopens",
            );
            dashboard(&mut rt);
            wait(
                &mut rt,
                |r| {
                    shows(r, &current_chart, "A-only 23")
                        && shows(r, &b_notice, wrong)
                        && shows(r, &unbound_notice, missing)
                        && r.find(&a_chart).is_some()
                },
                "A recovers only its original chart",
            );
            assert!(rt.find(&b_chart).is_none(), "B cannot display A data");
            assert!(
                std::fs::read(&db_a).unwrap() == a_bytes
                    && std::fs::read(&db_b).unwrap() == b_bytes
            );
            assert!(
                std::fs::read(workflows).unwrap() == workflow_bytes
                    && std::fs::read(dir.join("dashboards.json")).unwrap() == dashboard_bytes
            );
            println!(
                "Ordinary Dashboard Light {}x{} exact profile refusal, unbound guidance, and recovery",
                size.0, size.1
            );
        }
    }

    #[test]
    fn ordinary_widget_source_refuses_unbound_and_explicit_other_namespace() {
        let dir = temp_dir("widget-source-admission");
        let adapter = opened_adapter(&dir);
        let queued = QueuedSqlAdmission::capture(&adapter.session);
        let live = adapter.session.lock().unwrap();
        let mut source = LegacyWidgetSource {
            queued: &queued,
            connection: Some("live"),
            database: None,
            query_connection: None,
            query_database: None,
        };
        assert!(
            source.target_database(&live).is_ok(),
            "old saved same-profile has no explicit namespace"
        );
        source.connection = None;
        assert!(source
            .target_database(&live)
            .unwrap_err()
            .contains("no saved SQL connection"));
        source.connection = Some("live");
        source.database = Some("foreign-namespace");
        assert!(source
            .target_database(&live)
            .unwrap_err()
            .contains("saved SQL database"));
        source.database = Some("main");
        source.query_database = Some("foreign-namespace");
        assert!(source
            .target_database(&live)
            .unwrap_err()
            .contains("saved SQL database"));
        source.query_database = None;
        source.query_connection = Some("other-profile");
        assert!(source
            .target_database(&live)
            .unwrap_err()
            .contains("saved SQL connection"));
        source.query_connection = None;
        assert!(
            source.target_database(&live).is_ok(),
            "exact explicit main on same profile"
        );
    }

    #[test]
    fn a_widget_whose_query_has_one_column_answers_a_sentence() {
        let dir = temp_dir("bars-one-column");
        let mut adapter = opened_adapter(&dir);
        let id = adapter
            .save_dashboard_widget("Broken", "SELECT 1")
            .expect("the widget saves");
        assert!(adapter.begin_job(AdapterJob::WidgetBars { generation: 2, id }));
        let error = poll_bars(&mut adapter, id).expect_err("a one-column query is not a chart");
        assert!(
            error.contains("two columns"),
            "the sentence names it: {error}"
        );
    }

    #[test]
    fn native_backup_requires_same_sqlite_source_and_writes_only_the_chosen_file() {
        let dir = temp_dir("native-backup-scope");
        let mut adapter = opened_sqlite_adapter(&dir, "input.db", true);
        let input = dir.join("input.db");
        let bytes = std::fs::read(&input).unwrap();
        let output = dir.join("picked.sql");
        let source = adapter
            .native_backup_source()
            .expect("file-backed SQLite is available");
        let stale = datazen_ui_api::NativeBackupSource {
            session_generation: source.session_generation.wrapping_add(1),
            ..source.clone()
        };
        assert!(adapter.start_native_backup(&stale, &output).is_err());
        assert!(adapter
            .start_native_backup(&source, Path::new("relative.sql"))
            .is_err());
        assert!(!output.exists());
        let id = adapter.start_native_backup(&source, &output).unwrap();
        for _ in 0..200 {
            let snapshot = adapter.host_job_progress(id).unwrap();
            if snapshot.status != "running" {
                assert_eq!(snapshot.status, "completed", "{:?}", snapshot.log);
                assert!(std::fs::read_to_string(&output)
                    .unwrap()
                    .to_lowercase()
                    .contains("create table"));
                assert_eq!(std::fs::read(&input).unwrap(), bytes);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the real backup job never completed");
    }

    /// Open the fixture connection through the adapter (the N3 job path) and
    /// return the adapter, ready for read jobs.
    fn opened_adapter(dir: &std::path::Path) -> LiveAdapter {
        opened_sqlite_adapter(dir, "live.db", false)
    }

    pub(super) fn opened_sqlite_adapter(
        dir: &std::path::Path,
        filename: &str,
        read_only: bool,
    ) -> LiveAdapter {
        let database = dir.join(filename);
        create_sqlite_file(&database);
        let store_path = dir.join("connections.json");
        let mut config = sqlite_config("live", Some(database.to_string_lossy().into_owned()));
        config.read_only = read_only;
        save_connection(&store_path, config);
        let mut adapter = LiveAdapter::with_data_dir(
            Arc::new(FileConnectionRepository::open(&store_path).unwrap()),
            &dir,
        );
        assert!(adapter.begin_job(AdapterJob::OpenConnection {
            generation: 1,
            id: "live".into()
        }));
        poll_open(&mut adapter).expect("the session opens");
        adapter
    }

    #[cfg(feature = "native-sql-formatter")]
    mod sql_format {
        use super::*;
        use datazen_ui_api::native_sql_format::{
            NativeSqlFormatContext, NativeSqlFormatDelivery, NativeSqlFormatError,
            NativeSqlFormatLanguage, NativeSqlFormatRequest, NATIVE_SQL_FORMAT_MAX_INPUT_BYTES,
        };
        use datazen_ui_api::ports::{PreferencesPort, QueryPort};

        fn request(
            ctx: &NativeSqlFormatContext,
            generation: u64,
            sql: &str,
        ) -> NativeSqlFormatRequest {
            NativeSqlFormatRequest {
                generation,
                session_generation: ctx.session_generation,
                target: ctx.default_target.clone(),
                sql: sql.into(),
                options: ctx.engine_options(),
            }
        }

        fn poll_format(adapter: &mut LiveAdapter) -> NativeSqlFormatDelivery {
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            loop {
                if let Some(delivery) = adapter.poll_native_sql_format() {
                    return delivery;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "formatter request did not deliver"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        #[test]
        fn format_shortcut_writes_one_override_and_the_existing_worker_reads_it() {
            let root = tempfile::tempdir().unwrap();
            let path = root.path().join("settings.json");
            let initial = serde_json::json!({
                "keymapPreset": "dbeaver", "customKeymap": {"execute": "Mod-r", "unknown": 42},
                "unrelated": {"keep": true}
            });
            std::fs::write(&path, serde_json::to_vec(&initial).unwrap()).unwrap();
            let mut host = opened_sqlite_adapter(root.path(), "format-preference.sqlite", true);
            let chord = |h: &LiveAdapter| h.native_sql_format_context().unwrap().shortcut.unwrap();
            assert_eq!(
                host.native_format_shortcut().as_deref(),
                Some("Ctrl-Shift-f")
            );
            assert_eq!(chord(&host), "Ctrl-Shift-f");
            host.write_native_format_shortcut(Some("Mod-Alt-F8"))
                .unwrap();
            assert_eq!(chord(&host), "Mod-Alt-F8");
            let mut expected = initial.clone();
            expected["customKeymap"]["formatSql"] = serde_json::json!("Mod-Alt-F8");
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap())
                    .unwrap(),
                expected
            );
            std::fs::write(&path, b"{broken").unwrap();
            assert!(host.write_native_format_shortcut(None).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), b"{broken");
            assert_eq!(
                chord(&host),
                "Mod-Alt-F8",
                "failed writes do not change the worker snapshot"
            );
            expected["external"] = serde_json::json!("late edit");
            std::fs::write(&path, serde_json::to_vec(&expected).unwrap()).unwrap();
            host.write_native_format_shortcut(None).unwrap();
            expected["customKeymap"]
                .as_object_mut()
                .unwrap()
                .remove("formatSql");
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap())
                    .unwrap(),
                expected
            );
            assert_eq!(chord(&host), "Ctrl-Shift-f");
        }

        #[test]
        fn live_formatter_admits_real_read_only_sqlite_and_canonical_preferences_without_execution()
        {
            let root = tempfile::tempdir().unwrap();
            std::fs::write(
                root.path().join("settings.json"),
                br#"{
              "customKeymap":{"formatSql":"Mod+Alt+F8"},
              "sqlFormatOptions":{"keywordCase":"lower","indentStyle":"4spaces",
                "breakBeforeBooleanOperators":false,"linesBetweenQueries":2}
            }"#,
            )
            .unwrap();
            let mut host = opened_sqlite_adapter(root.path(), "read-only.sqlite", true);
            let ctx = host.native_sql_format_context().expect("real SQL session");
            assert_eq!(ctx.session_generation, 1);
            assert_eq!(ctx.default_target.connection_id, "live");
            assert_eq!(ctx.default_target.database, "main");
            assert_eq!(ctx.language, NativeSqlFormatLanguage::Sqlite);
            assert_eq!(ctx.shortcut.as_deref(), Some("Mod-Alt-F8"));
            assert_eq!(ctx.engine_options().keyword_case, "lower");
            assert_eq!(ctx.engine_options().tab_width, 4);
            assert_eq!(ctx.engine_options().logical_operator_newline, "after");

            let sql = "select 'q;z', lower('M') where true and false;";
            let mut bad = request(&ctx, 2, sql);
            bad.target.connection_id = "other-profile".into();
            assert_eq!(
                host.begin_native_sql_format(bad),
                Err(NativeSqlFormatError::Cancelled)
            );
            let mut bad = request(&ctx, 3, sql);
            bad.target.database.push_str("-not-in-live-catalog");
            assert_eq!(
                host.begin_native_sql_format(bad),
                Err(NativeSqlFormatError::Cancelled)
            );
            let mut bad = request(&ctx, 4, sql);
            bad.session_generation += 1;
            assert_eq!(
                host.begin_native_sql_format(bad),
                Err(NativeSqlFormatError::Cancelled)
            );
            let mut bad = request(&ctx, 5, sql);
            bad.options.language = "postgresql".into();
            assert_eq!(
                host.begin_native_sql_format(bad),
                Err(NativeSqlFormatError::Cancelled)
            );
            assert_eq!(
                host.begin_native_sql_format(request(&ctx, 6, " select 1")),
                Err(NativeSqlFormatError::Rejected)
            );
            assert_eq!(
                host.begin_native_sql_format(request(&ctx, 7, "select\r1")),
                Err(NativeSqlFormatError::Rejected)
            );
            let oversize = format!(
                "select 1 /*{}*/",
                "x".repeat(NATIVE_SQL_FORMAT_MAX_INPUT_BYTES + 1 - "select 1 /**/".len())
            );
            assert_eq!(
                host.begin_native_sql_format(request(&ctx, 8, &oversize)),
                Err(NativeSqlFormatError::Limit)
            );
            assert!(host.poll_native_sql_format().is_none());

            let db = root.path().join("read-only.sqlite");
            let history = root.path().join("query-history.json");
            let before = std::fs::read(&db).unwrap();
            let before_history = std::fs::read(&history).ok();
            assert_eq!(host.begin_native_sql_format(request(&ctx, 9, sql)), Ok(()));
            let delivery = poll_format(&mut host);
            assert_eq!(delivery.generation, 9);
            // Exact lower/4-space SQLite witness from pinned sql-formatter
            // 15.8.2. The adapter returns data, not a DB execution result.
            assert_eq!(
                delivery.result.as_deref(),
                Ok("select\n    'q;z',\n    lower('M')\nwhere\n    true and\n    false;")
            );
            assert_eq!(std::fs::read(&db).unwrap(), before);
            assert_eq!(std::fs::read(&history).ok(), before_history);
            assert!(host.poll_jobs().is_empty());

            host.native_sql_formatter = None;
            assert_eq!(
                host.begin_native_sql_format(request(&ctx, 10, sql)),
                Err(NativeSqlFormatError::Unavailable)
            );
            assert!(host.poll_native_sql_format().is_none());
        }

        #[test]
        fn live_formatter_drops_changed_settings_or_a_reopened_session_before_delivery() {
            let root = tempfile::tempdir().unwrap();
            let mut host = opened_sqlite_adapter(root.path(), "readonly.sqlite", true);
            let original = host.native_sql_format_context().unwrap();
            assert_eq!(
                host.begin_native_sql_format(request(&original, 9, "select 1;")),
                Ok(())
            );

            let settings = root.path().join("settings.json");
            std::fs::write(settings, br#"{"sqlFormatOptions":{"keywordCase":"lower"}}"#).unwrap();
            // Existing native Settings write rereads and merges the file,
            // and updates the same authoritative cache on success.
            host.write_native_execute_shortcut(datazen_ui_api::NativeExecuteShortcut::ModR)
                .unwrap();
            let refreshed = host.native_sql_format_context().unwrap();
            assert_ne!(original.engine_options(), refreshed.engine_options());
            let obsolete = poll_format(&mut host);
            assert_eq!(obsolete.generation, 9);
            assert_eq!(obsolete.result, Err(NativeSqlFormatError::Cancelled));

            assert_eq!(
                host.begin_native_sql_format(request(&refreshed, 10, "select 2;")),
                Ok(())
            );
            // Reopen with even the same public generation and profile; the
            // actual SQLite pool handle is new and retires the old lease.
            assert!(host.begin_job(AdapterJob::OpenConnection {
                generation: refreshed.session_generation,
                id: "live".into(),
            }));
            poll_open(&mut host).expect("the new real session opened");
            assert_eq!(host.native_sql_format_context().unwrap(), refreshed);
            let obsolete = poll_format(&mut host);
            assert_eq!(obsolete.generation, 10);
            assert_eq!(obsolete.result, Err(NativeSqlFormatError::Cancelled));

            assert_eq!(
                host.begin_native_sql_format(request(&refreshed, 11, "select 3;")),
                Ok(())
            );
            host.cancel_native_sql_format(11);
            assert!(host.poll_native_sql_format().is_none());
        }

        #[test]
        fn live_formatter_uses_linked_alias_metadata_and_refuses_unreadable_preferences() {
            use NativeSqlFormatLanguage::*;
            // Static registry metadata only. No network or remote DB fixtures.
            let registry = host_registry();
            for (id, wanted) in [
                ("postgresql", Some(PostgreSql)),
                ("questdb", Some(PostgreSql)),
                ("cloudberry", Some(PostgreSql)),
                ("mysql", Some(MySql)),
                ("mariadb", Some(MariaDb)),
                ("doris", Some(MySql)),
                ("starrocks", Some(MySql)),
                ("manticore", Some(MySql)),
                ("ob_oracle", Some(MySql)),
                ("sqlite", Some(Sqlite)),
                ("redis", None),
            ] {
                let driver = futures_executor::block_on(registry.get(&id.to_owned())).unwrap();
                assert_eq!(
                    live_sql_format::language_for_sql_driver(driver.as_ref()),
                    wanted,
                    "{id}"
                );
            }

            let root = tempfile::tempdir().unwrap();
            let settings = root.path().join("settings.json");
            std::fs::write(&settings, b"{broken").unwrap();
            let host = opened_sqlite_adapter(root.path(), "readonly.sqlite", true);
            assert!(host.native_sql_format_context().is_none());
            assert_eq!(std::fs::read(settings).unwrap(), b"{broken");
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn native_custom_locale_restores_verified_install_without_replacing_builtin() {
        use std::io::Write;
        let profile = tempfile::tempdir().unwrap();
        let input = tempfile::tempdir().unwrap();
        let path = input.path().join("language.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        zip.start_file("manifest.json", opts).unwrap();
        zip.write_all(br#"{"packVersion":1,"code":"ja","label":"Japanese","version":"1.0.0"}"#)
            .unwrap();
        zip.start_file("core.json", opts).unwrap();
        zip.write_all(r#"{"common.cancel":"キャンセル"}"#.as_bytes())
            .unwrap();
        zip.finish().unwrap();
        let settings = profile.path().join("settings.json");
        let start = br#"{"ui":{"language":"en","keep":7},"other":{"keep":true}}"#;
        std::fs::write(&settings, start).unwrap();
        let repo = Arc::new(
            FileConnectionRepository::open(&profile.path().join("connections.json")).unwrap(),
        );
        let mut live = LiveAdapter::with_data_dir(repo.clone(), profile.path());
        let review = live.review_native_language_pack_install(&path).unwrap();
        std::fs::write(&path, b"replacement after review").unwrap();
        live.confirm_native_language_pack_install(&review.token)
            .unwrap();
        assert!(
            live.native_active_custom_language().is_none(),
            "install did not select"
        );
        assert_eq!(std::fs::read(&settings).unwrap(), start);
        // An independent writer updates the profile after this host loaded it.
        // The explicit locale transaction must preserve that edit, and only
        // publish the active snapshot after an authoritative successful write.
        let displaced =
            br#"{"ui":{"language":"en","keep":7},"other":{"keep":true},"concurrent":17}"#;
        std::fs::write(&settings, displaced).unwrap();
        let temp = settings.with_extension("json.tmp");
        std::fs::create_dir(&temp).unwrap();
        assert!(live.select_native_custom_language(Some("ja")).is_err());
        assert!(live.native_active_custom_language().is_none());
        assert_eq!(std::fs::read(&settings).unwrap(), displaced);
        std::fs::remove_dir(&temp).unwrap();
        for broken in [
            b" ".as_slice(),
            br#"{"ui":false}"#.as_slice(),
            b"[]".as_slice(),
        ] {
            std::fs::write(&settings, broken).unwrap();
            assert!(live.select_native_custom_language(Some("ja")).is_err());
            assert!(live.select_native_custom_language(None).is_err());
            assert!(live.native_active_custom_language().is_none());
            assert_eq!(std::fs::read(&settings).unwrap(), broken);
        }
        std::fs::write(&settings, displaced).unwrap();
        live.select_native_custom_language(None).unwrap();
        assert_eq!(
            std::fs::read(&settings).unwrap(),
            displaced,
            "empty clear does not rewrite"
        );
        live.select_native_custom_language(Some("ja")).unwrap();
        let stored = std::fs::read(&settings).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&stored).unwrap(),
            serde_json::json!({"ui":{"language":"en","keep":7,"nativeCustomLanguage":"ja"},"other":{"keep":true},"concurrent":17})
        );
        assert!(live.select_native_custom_language(Some("en")).is_err());
        assert!(live.select_native_custom_language(Some("JA")).is_err());
        assert_eq!(std::fs::read(&settings).unwrap(), stored);
        drop(live);

        let mut restored = LiveAdapter::with_data_dir(repo.clone(), profile.path());
        let active = restored.native_active_custom_language().unwrap();
        assert_eq!(active.code, "ja");
        assert_eq!(
            active.messages.get("common.cancel").map(String::as_str),
            Some("キャンセル")
        );

        // An explicit built-in choice retires the custom preference and its
        // effective cache in the same success path, not on invalid or failed
        // writes. The installed language itself is never removed.
        use datazen_ui_api::{BuiltinLanguage, Setting};
        let choose = Setting::BuiltinLanguage {
            locale: BuiltinLanguage::SimplifiedChinese,
        };
        let pack = profile.path().join("language-packs/ja");
        let pack_snapshot = [pack.join("manifest.json"), pack.join("core.json")]
            .map(|file| std::fs::read(file).unwrap());
        let assert_still_active = |host: &LiveAdapter| {
            assert!(Arc::ptr_eq(
                &host.native_active_custom_language().unwrap(),
                &active
            ));
            assert!(host
                .read_ui_settings()
                .unwrap()
                .contains(&Setting::BuiltinLanguage {
                    locale: BuiltinLanguage::English
                },));
        };
        for broken in [b" ".as_slice(), br#"{"ui":false}"#.as_slice()] {
            std::fs::write(&settings, broken).unwrap();
            assert!(restored.write_ui_setting(choose.clone()).is_err());
            assert_eq!(std::fs::read(&settings).unwrap(), broken);
            assert_still_active(&restored);
        }
        let mut latest = serde_json::from_slice::<serde_json::Value>(&stored).unwrap();
        latest["addedAfterAdapterLoaded"] = serde_json::json!(17);
        let latest_bytes = serde_json::to_vec(&latest).unwrap();
        std::fs::write(&settings, &latest_bytes).unwrap();
        let temporary = settings.with_extension("json.tmp");
        std::fs::create_dir(&temporary).unwrap();
        assert!(restored.write_ui_setting(choose.clone()).is_err());
        assert_eq!(std::fs::read(&settings).unwrap(), latest_bytes);
        assert_still_active(&restored);
        std::fs::remove_dir(&temporary).unwrap();

        restored.write_ui_setting(choose.clone()).unwrap();
        latest["ui"]["language"] = serde_json::json!("zh-CN");
        latest["ui"]
            .as_object_mut()
            .unwrap()
            .remove("nativeCustomLanguage");
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&std::fs::read(&settings).unwrap())
                .unwrap(),
            latest
        );
        assert!(restored.native_active_custom_language().is_none());
        assert!(restored.read_ui_settings().unwrap().contains(&choose));
        assert_eq!(
            [pack.join("manifest.json"), pack.join("core.json")]
                .map(|file| std::fs::read(file).unwrap()),
            pack_snapshot
        );
        drop(restored);
        let chosen_after_restart = LiveAdapter::with_data_dir(repo.clone(), profile.path());
        assert!(chosen_after_restart
            .native_active_custom_language()
            .is_none());
        assert!(chosen_after_restart
            .read_ui_settings()
            .unwrap()
            .contains(&choose));
        drop(chosen_after_restart);

        // Continue the original missing-pack fallback case with its exact
        // synthetic preimage and without altering the installed pack.
        std::fs::write(&settings, &stored).unwrap();
        std::fs::rename(pack, profile.path().join("held-pack")).unwrap();
        let mut fresh = LiveAdapter::with_data_dir(repo, profile.path());
        assert!(fresh.native_active_custom_language().is_none());
        assert_eq!(
            std::fs::read(&settings).unwrap(),
            stored,
            "fallback does not erase preference"
        );
        assert!(fresh.read_ui_settings().unwrap().contains(
            &datazen_ui_api::Setting::BuiltinLanguage {
                locale: datazen_ui_api::BuiltinLanguage::English,
            }
        ));
        fresh.select_native_custom_language(None).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&std::fs::read(settings).unwrap()).unwrap(),
            serde_json::from_slice::<serde_json::Value>(displaced).unwrap()
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn native_custom_locale_and_nonactive_removal_share_the_same_checked_catalog() {
        use datazen_ui_api::NativeLanguagePackRemovalError;
        use std::time::Duration;

        let profile = tempfile::tempdir().unwrap();
        let dir = profile.path();
        let settings = dir.join("settings.json");
        let initial = br#"{"ui":{"language":"en","keep":7},"other":true}"#;
        std::fs::write(&settings, initial).unwrap();
        let seed_pack = || {
            let pack = dir.join("language-packs/ja");
            std::fs::create_dir_all(&pack).unwrap();
            std::fs::write(
                pack.join("manifest.json"),
                br#"{"packVersion":1,"code":"ja","label":"Japanese","version":"1.0.0"}"#,
            )
            .unwrap();
            std::fs::write(pack.join("core.json"), br#"{"common.ok":"QA OK"}"#).unwrap();
        };
        seed_pack();
        let open = || {
            let repo =
                Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap());
            LiveAdapter::with_data_dir(repo, dir)
        };
        let mut selector = open();
        let mut remover = open();
        let reviewed = remover
            .read_native_installed_language_packs()
            .unwrap()
            .remove(0);

        // The actual native removal helper is paused after it has checked
        // that this pack is inactive, but before unlink. The catalog guard
        // must still prevent selection in the independent adapter.
        let (entered, holding) = std::sync::mpsc::channel();
        let (allow_remove, resume) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let reviewed = &reviewed;
            let worker = scope.spawn(move || {
                crate::installed_language_packs::remove(dir, reviewed, || {
                    assert_eq!(
                        crate::installed_language_packs::prepare_removal_settings(
                            dir, "ja", false
                        )?,
                        None
                    );
                    entered.send(()).unwrap();
                    resume.recv_timeout(Duration::from_secs(5)).unwrap();
                    Ok(())
                })
            });
            holding.recv_timeout(Duration::from_secs(5)).unwrap();
            let result = selector.select_native_custom_language(Some("ja"));
            let before_release = std::fs::read(&settings).unwrap();
            let active_before_release = selector.native_active_custom_language();
            allow_remove.send(()).unwrap();
            worker.join().unwrap().unwrap();
            assert_eq!(result, Err("The language pack catalog is busy.".to_owned()));
            assert_eq!(before_release, initial);
            assert!(active_before_release.is_none());
        });
        assert_eq!(std::fs::read(&settings).unwrap(), initial);
        assert!(open().native_active_custom_language().is_none());
        assert!(remover
            .read_native_installed_language_packs()
            .unwrap()
            .is_empty());

        // Reverse ordering: an independent adapter has an inactive review.
        // Once guarded selection commits, the same row is still installed,
        // but that prior removal decision must fail its active-status check.
        seed_pack();
        let reviewed = remover
            .read_native_installed_language_packs()
            .unwrap()
            .remove(0);
        selector.select_native_custom_language(Some("ja")).unwrap();
        let chosen = std::fs::read(&settings).unwrap();
        assert_eq!(
            remover.remove_native_language_pack(&reviewed, false),
            Err(NativeLanguagePackRemovalError::StaleReview)
        );
        assert_eq!(std::fs::read(&settings).unwrap(), chosen);
        assert_eq!(
            remover.read_native_installed_language_packs().unwrap(),
            vec![reviewed]
        );
        assert_eq!(open().native_active_custom_language().unwrap().code, "ja");
    }

    #[test]
    fn native_keymap_snapshot_and_writers_preserve_unknown_settings_and_survive_restart() {
        let root = tempfile::tempdir().expect("isolated keymap settings");
        let path = root.path().join("settings.json");
        let initial = serde_json::json!({
            "keymapPreset": "navicat",
            "customKeymap": {"saveQuery": "Alt-s", "futureAction": ["keep"]},
            "ui": {"language": "zh-CN"}
        });
        std::fs::write(&path, serde_json::to_vec(&initial).unwrap()).unwrap();
        let repo = Arc::new(
            FileConnectionRepository::open(&root.path().join("connections.json")).unwrap(),
        );
        let mut live = LiveAdapter::with_data_dir(repo.clone(), root.path());
        let snapshot = live.native_keymap_settings().unwrap();
        assert_eq!(snapshot.preset, KeymapPreset::Navicat);
        assert_eq!(snapshot.binding(KeymapAction::Execute), "Mod-r");
        assert_eq!(snapshot.binding(KeymapAction::SaveQuery), "Alt-s");
        assert_eq!(
            std::fs::read(&path).unwrap(),
            serde_json::to_vec(&initial).unwrap()
        );

        live.write_native_keymap_preset(KeymapPreset::Dbeaver)
            .unwrap();
        live.write_native_keymap_override(KeymapAction::CloseTab, Some("Alt-w"))
            .unwrap();
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["keymapPreset"], "dbeaver");
        assert_eq!(saved["customKeymap"]["saveQuery"], "Alt-s");
        assert_eq!(saved["customKeymap"]["closeTab"], "Alt-w");
        assert_eq!(saved["customKeymap"]["futureAction"][0], "keep");
        assert_eq!(saved["ui"]["language"], "zh-CN");

        let reopened = LiveAdapter::with_data_dir(repo.clone(), root.path());
        let snapshot = reopened.native_keymap_settings().unwrap();
        assert_eq!(snapshot.preset, KeymapPreset::Dbeaver);
        assert_eq!(snapshot.binding(KeymapAction::ExecuteAll), "Alt-x");
        assert_eq!(snapshot.binding(KeymapAction::CloseTab), "Alt-w");

        let saved_bytes = std::fs::read(&path).unwrap();
        assert!(live
            .write_native_keymap_override(KeymapAction::CloseTab, Some("\n"))
            .is_err());
        assert_eq!(std::fs::read(&path).unwrap(), saved_bytes);
        live.write_native_keymap_override(KeymapAction::CloseTab, None)
            .unwrap();
        assert_eq!(
            LiveAdapter::with_data_dir(repo, root.path())
                .native_keymap_settings()
                .unwrap()
                .binding(KeymapAction::CloseTab),
            "Mod-w"
        );
    }

    #[test]
    fn native_execute_shortcut_preserves_other_keys_and_only_publishes_atomic_write() {
        use datazen_ui_api::NativeExecuteShortcut::{ModEnter, ModR};
        let root = tempfile::tempdir().expect("disposable settings");
        let path = root.path().join("settings.json");
        let mut fixture = serde_json::json!({
            "keymapPreset": "custom-unsupported",
            "ui": {"language": "en"},
            "customKeymap": {"execute": "Alt-x", "saveQuery": "Mod-s", "futureBinding": ["keep"]},
        });
        let before = fixture.to_string();
        std::fs::write(&path, &before).unwrap();
        let repo = Arc::new(
            FileConnectionRepository::open(&root.path().join("connections.json")).unwrap(),
        );
        let mut live = LiveAdapter::with_data_dir(repo.clone(), root.path());
        assert_eq!(live.native_execute_shortcut(), Some(ModEnter));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);

        // The explicit save reads the latest document, not the boot snapshot.
        fixture["externalKeep"] = serde_json::json!({"added": true});
        std::fs::write(&path, fixture.to_string()).unwrap();
        live.write_native_execute_shortcut(ModR).unwrap();
        fixture["customKeymap"]["execute"] = serde_json::json!("Mod-r");
        let saved = std::fs::read(&path).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&saved).unwrap(),
            fixture
        );
        assert_eq!(live.native_execute_shortcut(), Some(ModR));

        let tmp = root.path().join("settings.json.tmp");
        std::fs::create_dir(&tmp).unwrap();
        assert!(live.write_native_execute_shortcut(ModEnter).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), saved);
        assert_eq!(
            live.native_execute_shortcut(),
            Some(ModR),
            "failed write cannot leak into runtime"
        );
        drop(live);
        let mut fresh = LiveAdapter::with_data_dir(repo, root.path());
        assert_eq!(fresh.native_execute_shortcut(), Some(ModR));

        let wrong_shape = br#"{"customKeymap":[],"unrelated":"keep"}"#;
        std::fs::write(&path, wrong_shape).unwrap();
        std::fs::remove_dir(&tmp).unwrap();
        assert!(fresh.write_native_execute_shortcut(ModEnter).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), wrong_shape);
        assert_eq!(fresh.native_execute_shortcut(), Some(ModR));

        for malformed in [b"".as_slice(), b" \n\t".as_slice(), b"{broken".as_slice()] {
            std::fs::write(&path, malformed).unwrap();
            assert!(fresh.write_native_execute_shortcut(ModEnter).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), malformed);
            assert_eq!(fresh.native_execute_shortcut(), Some(ModR));
        }
        std::fs::remove_file(&path).unwrap();
        fresh
            .write_native_execute_shortcut(ModEnter)
            .expect("a missing file is a new install");
        assert_eq!(fresh.native_execute_shortcut(), Some(ModEnter));
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap(),
            serde_json::json!({"customKeymap": {"execute": "Mod-Enter"}})
        );
    }

    #[test]
    fn native_select_limit_preserves_legacy_and_validates_explicit_overrides() {
        let cap = |settings| effective_native_select_limit(&settings).effective_rows;
        for (settings, expected) in [
            (serde_json::json!({}), None),
            (serde_json::json!({"queryResultLimit": 7}), None),
            (
                serde_json::json!({"limitSelectResults":"false","ui":{"queryMaxRows":21}}),
                Some(21),
            ),
            (
                serde_json::json!({"ui":{"queryMaxRows":13},"queryResultLimit":7}),
                Some(13),
            ),
            (
                serde_json::json!({"limitSelectResults":false,"ui":{"queryMaxRows":13},"queryResultLimit":7}),
                None,
            ),
            (
                serde_json::json!({"limitSelectResults":true,"ui":{"queryMaxRows":13},"queryResultLimit":7}),
                Some(13),
            ),
            (
                serde_json::json!({"limitSelectResults":true,"ui":{"queryMaxRows":0},"queryResultLimit":7}),
                Some(7),
            ),
            (
                serde_json::json!({"limitSelectResults":true,"queryResultLimit":10000}),
                Some(10000),
            ),
            (
                serde_json::json!({"limitSelectResults":true,"queryResultLimit":10001}),
                Some(5000),
            ),
            (
                serde_json::json!({"limitSelectResults":true,"queryResultLimit":50000}),
                Some(5000),
            ),
            (
                serde_json::json!({"limitSelectResults":true,"queryResultLimit":"7"}),
                Some(5000),
            ),
            (serde_json::json!({"limitSelectResults":true}), Some(5000)),
        ] {
            assert_eq!(cap(settings), expected);
        }
    }

    #[test]
    fn native_select_limit_persists_top_level_and_refuses_corrupt_save() {
        let root = tempfile::tempdir().expect("isolated settings");
        let path = root.path().join("settings.json");
        let initial = serde_json::json!({
            "queryResultLimit": 7,
            "ui": {"queryMaxRows": 13, "language": "en"},
            "unrelated": ["keep"],
        });
        std::fs::write(&path, initial.to_string()).unwrap();
        let repo = Arc::new(
            FileConnectionRepository::open(&root.path().join("connections.json")).unwrap(),
        );
        let mut live = LiveAdapter::with_data_dir(repo.clone(), root.path());
        assert_eq!(
            live.read_native_select_limit().unwrap().effective_rows,
            Some(13)
        );
        live.write_native_select_limit(false).unwrap();
        assert_eq!(
            live.read_native_select_limit().unwrap().effective_rows,
            None
        );
        let mut expected = initial;
        expected["limitSelectResults"] = serde_json::json!(false);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap(),
            expected,
        );

        drop(live);
        let mut reopened = LiveAdapter::with_data_dir(repo, root.path());
        assert_eq!(
            reopened.read_native_select_limit().unwrap().explicit,
            Some(false)
        );
        let corrupt = b"{keep this invalid document";
        std::fs::write(&path, corrupt).unwrap();
        assert!(reopened.write_native_select_limit(true).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), corrupt);
        assert_eq!(
            reopened.read_native_select_limit().unwrap().effective_rows,
            None
        );
    }

    #[test]
    fn row_count_modes_persist_and_change_the_real_sqlite_read_job() {
        use datazen_ui_api::types::RowCountMode::{Auto, Estimated, Exact, None as DoNotCount};

        let root = tempfile::tempdir().expect("disposable settings and database");
        let path = root.path().join("settings.json");
        let initial = serde_json::json!({
            "rowCountMode": "future-mode",
            "rowCountEstimateThreshold": 100,
            "defaultTableSort": "primaryKeyAsc",
            "ui": {"language": "en", "tablePageSize": 25},
            "unrelated": ["keep"],
        });
        std::fs::write(&path, initial.to_string()).unwrap();
        let before = std::fs::read(&path).unwrap();
        let mut adapter = opened_adapter(root.path());
        assert_eq!(adapter.read_native_row_count_mode().unwrap(), Auto);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let database_before = std::fs::read(root.path().join("live.db")).unwrap();

        let read_job = |generation, page| AdapterJob::ReadTable {
            generation,
            table: "users".into(),
            page,
            page_size: 25,
            sort: None,
            filter: None,
            structured: vec![],
        };
        adapter.write_native_row_count_mode(DoNotCount).unwrap();
        assert!(adapter.begin_job(read_job(2, 0)));
        // Already enqueued reads retain the mode snapshotted at enqueue.
        adapter.write_native_row_count_mode(Exact).unwrap();
        let rows_only = poll_native_read(&mut adapter).unwrap();
        assert_eq!(rows_only.row_count, NativeTableRowCount::Unknown);
        assert!(
            rows_only.bounded_offset,
            "SQLite's first page can continue by offset"
        );
        assert_eq!(rows_only.page.rows.len(), 25);
        assert_eq!(rows_only.page.rows[0][1], "user-00");
        assert!(adapter.begin_job(read_job(3, 1)));
        let exact = poll_native_read(&mut adapter).unwrap();
        assert_eq!(exact.row_count, NativeTableRowCount::Exact(60));
        assert_eq!(exact.page.rows[0][1], "user-25");

        adapter.write_native_row_count_mode(Estimated).unwrap();
        assert!(adapter.begin_job(read_job(4, 2)));
        let fallback = poll_native_read(&mut adapter).unwrap();
        assert_eq!(
            fallback.row_count,
            NativeTableRowCount::Exact(60),
            "SQLite cannot estimate"
        );
        assert_eq!(fallback.page.rows.len(), 10);
        let mut expected = initial;
        expected["rowCountMode"] = serde_json::json!("estimated");
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap(),
            expected,
        );
        assert_eq!(
            std::fs::read(root.path().join("live.db")).unwrap(),
            database_before
        );

        drop(adapter);
        let repo = Arc::new(
            FileConnectionRepository::open(&root.path().join("connections.json")).unwrap(),
        );
        let mut reopened = LiveAdapter::with_data_dir(repo, root.path());
        assert_eq!(reopened.read_native_row_count_mode().unwrap(), Estimated);
        let corrupt = b"{not valid JSON";
        std::fs::write(&path, corrupt).unwrap();
        assert!(reopened.write_native_row_count_mode(Auto).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), corrupt);
        assert_eq!(reopened.read_native_row_count_mode().unwrap(), Estimated);
    }

    #[test]
    fn read_jobs_serve_real_pages_sorts_and_filters_from_sqlite() {
        let dir = temp_dir("read");
        let mut adapter = opened_adapter(&dir);

        // Page 2 of 25: the second half of the 60 fixture rows, in id order
        // (the read's default order).
        assert!(adapter.begin_job(AdapterJob::ReadTable {
            generation: 2,
            table: "users".into(),
            page: 1,
            page_size: 25,
            sort: None,
            filter: None,
            structured: vec![],
        }));
        let page = poll_read(&mut adapter).expect("the read answers");
        assert_eq!(page.table, "users");
        assert_eq!(page.columns, vec!["id".to_string(), "name".to_string()]);
        assert_eq!(page.rows.len(), 25, "the second page is full");
        assert_eq!(page.rows[0][1], "user-25", "page 2 starts at row 25");
        assert_eq!(page.rows[24][1], "user-49", "page 2 ends at row 49");
        assert_eq!(page.total_rows, 60, "the count is exact");

        // A descending sort is served by SQL: the last page's first row is
        // the highest id.
        assert!(adapter.begin_job(AdapterJob::ReadTable {
            generation: 3,
            table: "users".into(),
            page: 1,
            page_size: 25,
            sort: Some(ColumnSort {
                column: "id".into(),
                descending: true
            }),
            filter: None,
            structured: vec![],
        }));
        let page = poll_read(&mut adapter).expect("the sorted read answers");
        assert_eq!(
            page.rows[0][1], "user-34",
            "descending id: page 2 starts at 34"
        );
        assert_eq!(
            page.rows[24][1], "user-10",
            "descending id: page 2 ends at 10"
        );

        // A contains filter is served by SQL too: only the matching rows.
        assert!(adapter.begin_job(AdapterJob::ReadTable {
            generation: 4,
            table: "users".into(),
            page: 0,
            page_size: 25,
            sort: None,
            filter: Some(ColumnFilter {
                column: "name".into(),
                contains: "user-5".into()
            }),
            structured: vec![],
        }));
        let page = poll_read(&mut adapter).expect("the filtered read answers");
        let names: Vec<&str> = page.rows.iter().map(|row| row[1].as_str()).collect();
        assert_eq!(
            names,
            vec![
                "user-50", "user-51", "user-52", "user-53", "user-54", "user-55", "user-56",
                "user-57", "user-58", "user-59"
            ],
            "the fixture's user-5x decade (user-05 does not contain 'user-5'), in id order"
        );
        assert_eq!(page.total_rows, 10, "the count follows the filter");

        // An unknown table is a failure, not an empty page.
        assert!(adapter.begin_job(AdapterJob::ReadTable {
            generation: 5,
            table: "nope".into(),
            page: 0,
            page_size: 25,
            sort: None,
            filter: None,
            structured: vec![],
        }));
        let error = poll_read(&mut adapter).expect_err("an unknown table fails");
        assert!(!error.is_empty(), "the failure carries a sentence: {error}");
    }

    #[test]
    fn native_default_table_order_cold_read_refresh_and_manual_sort_use_real_sqlite() {
        let root = tempfile::tempdir().expect("disposable profile");
        let settings = root.path().join("settings.json");
        let saved = br#"{"defaultTableSort":"primaryKeyDesc","unrelated":true}"#;
        std::fs::write(&settings, saved).expect("preseed the existing React-compatible preference");
        let mut adapter = opened_adapter(root.path());
        let read = |adapter: &mut LiveAdapter, generation, page, sort| {
            assert!(adapter.begin_job(AdapterJob::ReadTable {
                generation,
                table: "users".into(),
                page,
                page_size: 2,
                sort,
                filter: None,
                structured: vec![],
            }));
            poll_read(adapter).expect("real SQLite table read")
        };
        assert_eq!(read(&mut adapter, 2, 0, None).rows[0][1], "user-59");
        assert_eq!(read(&mut adapter, 3, 1, None).rows[0][1], "user-57");
        assert_eq!(read(&mut adapter, 4, 1, None).rows[0][1], "user-57");
        let authored = ColumnSort {
            column: "name".into(),
            descending: false,
        };
        let manual = read(&mut adapter, 5, 0, Some(authored.clone()));
        assert_eq!(manual.rows[0][1], "user-00");
        assert_eq!(manual.sort, Some(authored));
        assert!(
            read(&mut adapter, 6, 0, None).sort.is_none(),
            "an inherited default is not a UI manual-sort arrow"
        );
        assert_eq!(std::fs::read(&settings).unwrap(), saved);

        let default_root = tempfile::tempdir().expect("independent default profile");
        let mut default_adapter = opened_adapter(default_root.path());
        assert_eq!(read(&mut default_adapter, 2, 0, None).rows[0][1], "user-00");
        assert!(!default_root.path().join("settings.json").exists());
    }

    #[test]
    fn native_default_table_order_none_reads_keyless_sqlite_like_the_unordered_local_oracle() {
        let root = tempfile::tempdir().expect("disposable SQLite owned by this test");
        let database = root.path().join("sort-oracle.sqlite");
        std::fs::File::create(&database).expect("create only our fixture");
        let registry = host_registry();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("fixture runtime starts");
        let mut config = sqlite_config("local-none", Some(database.to_string_lossy().into_owned()));
        let (natural, ordered, descending) = runtime.block_on(async {
            let driver = registry.get(&"sqlite".into()).await.expect("linked SQLite");
            let seed = driver.connect(&config).await.expect("open fixture to seed");
            driver.execute(&seed, "CREATE TABLE keyless (label TEXT NOT NULL, payload TEXT NOT NULL)")
                .await.expect("real keyless table without indexes");
            driver.execute(
                &seed,
                "INSERT INTO keyless VALUES ('zulu','first'),('alpha','second'),('mike','third'),('bravo','fourth')",
            ).await.expect("deliberately nonalphabetical insertion");
            driver.disconnect(seed).await.expect("flush and close seeding connection");

            config.read_only = true;
            let oracle = driver.connect(&config).await.expect("independent read-only SQLite connection");
            let mut results = Vec::new();
            for sql in [
                "SELECT label, payload FROM keyless LIMIT 2 OFFSET 0",
                "SELECT label, payload FROM keyless LIMIT 2 OFFSET 2",
                "SELECT label, payload FROM keyless ORDER BY label ASC LIMIT 2 OFFSET 0",
                "SELECT label, payload FROM keyless ORDER BY label ASC LIMIT 2 OFFSET 2",
                "SELECT label, payload FROM keyless ORDER BY label DESC LIMIT 2 OFFSET 0",
            ] {
                let result = driver.query(&oracle, sql).await.expect("execute independent local SQL");
                results.push(result.rows.into_iter().map(|row| row.into_iter().map(|value| {
                    match value {
                        Some(Cell::String(text)) => text,
                        other => panic!("expected a fixture TEXT cell, got {other:?}"),
                    }
                }).collect::<Vec<_>>()).collect::<Vec<_>>());
            }
            driver.disconnect(oracle).await.expect("close independent SQLite connection");
            let [natural_first, natural_second, ordered_first, ordered_second, descending] =
                <[_; 5]>::try_from(results).expect("five direct SQL results");
            ([natural_first, natural_second], [ordered_first, ordered_second], descending)
        });
        // This is a constraint of the controlled SQLite fixture and plan,
        // not a product promise that unordered rows follow insertion order.
        assert_ne!(
            natural[0], ordered[0],
            "this fixture distinguishes unordered from fallback ASC"
        );
        let original_db = std::fs::read(&database).expect("freeze unchanged fixture bytes");

        let read_profile = |name: &str, value: Option<&[u8]>| {
            let dir = root.path().join(name);
            std::fs::create_dir(&dir).expect("separate disposable profile");
            let settings = dir.join("settings.json");
            if let Some(bytes) = value {
                std::fs::write(&settings, bytes)
                    .expect("isolated persisted setting for this worker");
            }
            let connections = dir.join("connections.json");
            save_connection(&connections, config.clone());
            let mut host = LiveAdapter::with_data_dir(
                Arc::new(
                    FileConnectionRepository::open(&connections).expect("read fixture profiles"),
                ),
                &dir,
            );
            assert!(host.begin_job(AdapterJob::OpenConnection {
                generation: 1,
                id: config.id.clone()
            }));
            poll_open(&mut host).expect("worker opens real SQLite");
            (host, settings)
        };
        let read = |host: &mut LiveAdapter, generation, page, sort: Option<ColumnSort>| {
            assert!(host.begin_job(AdapterJob::ReadTable {
                generation,
                table: "keyless".into(),
                page,
                page_size: 2,
                sort: sort.clone(),
                filter: None,
                structured: vec![],
            }));
            let actual = poll_read(host).expect("actual native ReadTable job");
            assert_eq!(actual.page, page);
            assert_eq!(actual.page_size, 2);
            assert_eq!(actual.total_rows, 4);
            assert!(actual.primary_key.is_empty());
            assert!(actual.read_only.is_some());
            assert_eq!(actual.sort, sort);
            actual.rows
        };

        let (mut legacy, absent_settings) = read_profile("stock", None);
        assert_eq!(read(&mut legacy, 2, 0, None), ordered[0]);
        assert_eq!(read(&mut legacy, 3, 1, None), ordered[1]);
        assert!(!absent_settings.exists());
        drop(legacy);

        let saved = br#"{"defaultTableSort":"none","unrelated":true}"#;
        let (mut none, saved_settings) = read_profile("none", Some(saved));
        assert_eq!(read(&mut none, 2, 0, None), natural[0]);
        assert_eq!(read(&mut none, 3, 1, None), natural[1]);
        assert_eq!(
            read(&mut none, 4, 1, None),
            natural[1],
            "repeat the same native page"
        );
        let manual = ColumnSort {
            column: "label".into(),
            descending: true,
        };
        assert_eq!(
            read(&mut none, 5, 0, Some(manual)),
            descending,
            "manual sort wins"
        );
        assert_eq!(
            read(&mut none, 6, 0, None),
            natural[0],
            "clear the manual sort"
        );
        drop(none);
        assert_eq!(std::fs::read(&saved_settings).unwrap(), saved);
        assert_eq!(
            std::fs::read(&database).unwrap(),
            original_db,
            "this journey is read-only"
        );
    }

    #[test]
    fn native_default_table_sort_persists_typed_and_refuses_a_corrupt_document() {
        use datazen_ui_api::DefaultTableSort::{None as Unordered, PrimaryKeyAsc, PrimaryKeyDesc};
        let root = tempfile::tempdir().expect("disposable settings root");
        let path = root.path().join("settings.json");
        let current = br#"{"defaultTableSort":"future","ui":{"language":"en"},"other":[1,2]}"#;
        std::fs::write(&path, current).unwrap();
        let repo = Arc::new(
            FileConnectionRepository::open(&root.path().join("connections.json")).unwrap(),
        );
        let mut live = LiveAdapter::with_data_dir(repo.clone(), root.path());
        assert_eq!(
            live.read_native_default_table_sort().unwrap(),
            PrimaryKeyAsc
        );
        assert_eq!(std::fs::read(&path).unwrap(), current);
        for order in [PrimaryKeyDesc, Unordered, PrimaryKeyAsc] {
            live.write_native_default_table_sort(order)
                .expect("actual persisted change");
            assert_eq!(live.read_native_default_table_sort().unwrap(), order);
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap())
                    .unwrap(),
                serde_json::json!({"defaultTableSort":order.as_str(),"ui":{"language":"en"},"other":[1,2]})
            );
        }
        drop(live);
        let mut reopened = LiveAdapter::with_data_dir(repo, root.path());
        assert_eq!(
            reopened.read_native_default_table_sort().unwrap(),
            PrimaryKeyAsc
        );
        let corrupt = b"{replace nothing";
        std::fs::write(&path, corrupt).unwrap();
        assert!(reopened.write_native_default_table_sort(Unordered).is_err());
        assert_eq!(
            reopened.read_native_default_table_sort().unwrap(),
            PrimaryKeyAsc
        );
        assert_eq!(std::fs::read(&path).unwrap(), corrupt);
    }

    #[test]
    fn native_default_table_order_recognizes_only_exact_flat_persisted_values() {
        use NativeTableDefaultOrder as Order;
        for (document, expected) in [
            (serde_json::json!({}), Order::Driver),
            (
                serde_json::json!({"defaultTableSort": "primaryKeyAsc"}),
                Order::Driver,
            ),
            (
                serde_json::json!({"defaultTableSort": "primaryKeyDesc"}),
                Order::SinglePrimaryKeyDescending,
            ),
            (
                serde_json::json!({"defaultTableSort": "none"}),
                Order::Unordered,
            ),
            (
                serde_json::json!({"defaultTableSort": "inherit"}),
                Order::Driver,
            ),
            (
                serde_json::json!({"defaultTableSort": "None"}),
                Order::Driver,
            ),
            (serde_json::json!({"defaultTableSort": 1}), Order::Driver),
            (
                serde_json::json!({"ui": {"defaultTableSort": "none"}}),
                Order::Driver,
            ),
        ] {
            assert_eq!(native_table_default_order(&document), expected);
        }
    }

    #[test]
    fn a_read_without_a_session_answers_a_sentence() {
        let dir = temp_dir("read-closed");
        let store_path = dir.join("connections.json");
        let mut adapter = LiveAdapter::new(Arc::new(
            FileConnectionRepository::open(&store_path).unwrap(),
        ));
        assert!(adapter.begin_job(AdapterJob::ReadTable {
            generation: 1,
            table: "users".into(),
            page: 0,
            page_size: 25,
            sort: None,
            filter: None,
            structured: vec![],
        }));
        let error = poll_read(&mut adapter).expect_err("no session, no read");
        assert!(
            error.contains("session"),
            "the sentence names the state: {error}"
        );
    }

    /// Poll the adapter until its commit job answers.
    fn poll_commit(adapter: &mut LiveAdapter) -> Result<u32, String> {
        for _ in 0..300 {
            for delivery in adapter.poll_jobs() {
                if let AdapterDelivery::CommitCount { count, .. } = delivery {
                    return count;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the commit job never answered");
    }

    #[test]
    fn commit_jobs_write_through_the_use_case_and_read_back() {
        let dir = temp_dir("commit");
        let mut adapter = opened_adapter(&dir);

        // The page the grid would have loaded: the driver's primary key rides
        // along (N6).
        assert!(adapter.begin_job(AdapterJob::ReadTable {
            generation: 2,
            table: "users".into(),
            page: 0,
            page_size: 25,
            sort: None,
            filter: None,
            structured: vec![],
        }));
        let page = poll_read(&mut adapter).expect("the read answers");
        assert_eq!(
            page.primary_key,
            vec!["id".to_string()],
            "the driver's PK rides the page"
        );

        // One edited row, as the grid's commit batch would build it: the PK
        // value the page showed, the original the page loaded, the new value.
        let batch = datazen_ui_api::CellEditBatch {
            table: "users".into(),
            page: 0,
            page_size: 25,
            sort: None,
            filter: None,
            rows: vec![datazen_ui_api::RowEdit {
                delete_originals: None,
                binary_changes: Vec::new(),
                index: 0,
                identity: vec![("id".into(), page.rows[0][0].clone())],
                changes: vec![(
                    "name".into(),
                    Some(page.rows[0][1].clone()),
                    Some("renamed".into()),
                )],
            }],
        };
        assert!(adapter.begin_job(AdapterJob::CommitCells {
            generation: 3,
            batch
        }));
        let landed = poll_commit(&mut adapter).expect("the commit lands");
        assert_eq!(landed, 1, "one row landed");

        // The next read shows the stored value: a real UPDATE went through.
        assert!(adapter.begin_job(AdapterJob::ReadTable {
            generation: 4,
            table: "users".into(),
            page: 0,
            page_size: 25,
            sort: None,
            filter: None,
            structured: vec![],
        }));
        let page = poll_read(&mut adapter).expect("the read-back answers");
        assert_eq!(page.rows[0][1], "renamed", "the committed value reads back");
        assert_eq!(page.rows[1][1], "user-01", "the other rows are untouched");

        // A change to a column the table does not have is a failure sentence,
        // not a silent no-op.
        let bad = datazen_ui_api::CellEditBatch {
            table: "users".into(),
            page: 0,
            page_size: 25,
            sort: None,
            filter: None,
            rows: vec![datazen_ui_api::RowEdit {
                delete_originals: None,
                binary_changes: Vec::new(),
                index: 1,
                identity: vec![("id".into(), "1".into())],
                changes: vec![(
                    "no_such_column".into(),
                    Some(String::new()),
                    Some("x".into()),
                )],
            }],
        };
        assert!(adapter.begin_job(AdapterJob::CommitCells {
            generation: 5,
            batch: bad
        }));
        let error = poll_commit(&mut adapter).expect_err("an unknown column fails");
        assert!(!error.is_empty(), "the failure carries a sentence: {error}");
    }

    #[test]
    fn reviewed_edit_cannot_follow_a_reopened_same_id_sqlite_pool() {
        let dir = temp_dir("review-owner-reopened");
        let mut adapter = opened_adapter(&dir);
        let batch = datazen_ui_api::CellEditBatch {
            table: "users".into(),
            page: 0,
            page_size: 25,
            sort: None,
            filter: None,
            rows: vec![datazen_ui_api::RowEdit {
                delete_originals: None,
                binary_changes: Vec::new(),
                index: 0,
                identity: vec![("id".into(), "0".into())],
                changes: vec![(
                    "name".into(),
                    Some("user-00".into()),
                    Some("reviewed-name".into()),
                )],
            }],
        };
        let preview = |adapter: &mut LiveAdapter, nonce| {
            assert!(adapter.begin_job(AdapterJob::PreviewCells {
                nonce,
                batch: batch.clone()
            }));
            for _ in 0..300 {
                for answer in adapter.poll_jobs() {
                    if let AdapterDelivery::CellPreviewRead {
                        nonce: answered,
                        result,
                    } = answer
                    {
                        assert_eq!(answered, nonce);
                        return result.unwrap().review;
                    }
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("review preview did not deliver");
        };
        let previous = preview(&mut adapter, 20);
        assert!(adapter.begin_job(AdapterJob::OpenConnection {
            generation: 1,
            id: "live".into()
        }));
        poll_open(&mut adapter).expect("the same profile opens a different driver pool");
        let current = preview(&mut adapter, 21);
        // Same plan digest and profile revision, but different ownership.
        assert_eq!(current.config_revision, previous.config_revision);
        assert_eq!(
            current.fingerprint.rsplit(':').next(),
            previous.fingerprint.rsplit(':').next()
        );
        assert_ne!(current.fingerprint, previous.fingerprint);
        assert!(adapter.begin_job(AdapterJob::CommitReviewedCells {
            generation: 22,
            batch: batch.clone(),
            review: previous,
        }));
        assert_eq!(
            poll_commit(&mut adapter).unwrap_err(),
            "The reviewed connection changed. Preview the changes again."
        );
        assert!(adapter.begin_job(AdapterJob::CommitReviewedCells {
            generation: 23,
            batch,
            review: current
        }));
        assert_eq!(poll_commit(&mut adapter).unwrap(), 1);
    }

    #[test]
    fn edit_fifo_refuses_superseded_pool_before_preview_or_either_commit_route() {
        let dir = temp_dir("edit-admission-stale-pool");
        let mut adapter = opened_adapter(&dir);
        let batch = datazen_ui_api::CellEditBatch {
            table: "users".into(),
            page: 0,
            page_size: 25,
            sort: None,
            filter: None,
            rows: vec![datazen_ui_api::RowEdit {
                delete_originals: None,
                binary_changes: Vec::new(),
                index: 0,
                identity: vec![("id".into(), "0".into())],
                changes: vec![(
                    "name".into(),
                    Some("user-00".into()),
                    Some("must-not-commit".into()),
                )],
            }],
        };
        let stale = || {
            let mut owner = QueuedSqlAdmission::snapshot(&adapter.session.lock().unwrap()).unwrap();
            owner.pool_id.push_str("-superseded");
            QueuedSqlAdmission::ExactSql(Some(owner))
        };
        for job in [
            HostJob::PreviewCells {
                nonce: 20,
                session: stale(),
                batch: batch.clone(),
            },
            HostJob::CommitCells {
                generation: 21,
                session: stale(),
                batch: batch.clone(),
                review: None,
            },
            HostJob::CommitCells {
                generation: 22,
                session: stale(),
                batch: batch.clone(),
                review: Some(datazen_ui_api::CellEditReview {
                    fingerprint: "not-the-issue".into(),
                    config_revision: 0,
                }),
            },
        ] {
            adapter.jobs.lock().unwrap().send(job).unwrap();
        }
        let mut replies = [false; 3];
        for _ in 0..300 {
            for answer in adapter.poll_jobs() {
                let (i, error) = match answer {
                    AdapterDelivery::CellPreviewRead { nonce: 20, result } => (0, result.err()),
                    AdapterDelivery::CommitCount {
                        generation: 21,
                        count,
                    } => (1, count.err()),
                    AdapterDelivery::CommitCount {
                        generation: 22,
                        count,
                    } => (2, count.err()),
                    _ => continue,
                };
                assert!(error.unwrap().starts_with("The SQL connection changed"));
                replies[i] = true;
            }
            if replies.iter().all(|received| *received) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(replies, [true; 3]);
        assert!(adapter.begin_job(AdapterJob::ReadTable {
            generation: 23,
            table: "users".into(),
            page: 0,
            page_size: 25,
            sort: None,
            filter: None,
            structured: vec![],
        }));
        assert_eq!(poll_read(&mut adapter).unwrap().rows[0][1], "user-00");
    }

    #[test]
    fn a_commit_without_identity_is_refused() {
        let dir = temp_dir("commit-no-identity");
        let mut adapter = opened_adapter(&dir);
        // The PK column missing from the identity: the use case's own gate
        // refuses it (grid.cell.noRowIdentity), not a host re-implementation.
        let batch = datazen_ui_api::CellEditBatch {
            table: "users".into(),
            page: 0,
            page_size: 25,
            sort: None,
            filter: None,
            rows: vec![datazen_ui_api::RowEdit {
                delete_originals: None,
                binary_changes: Vec::new(),
                index: 0,
                identity: Vec::new(),
                changes: vec![("name".into(), Some("user-00".into()), Some("x".into()))],
            }],
        };
        assert!(adapter.begin_job(AdapterJob::CommitCells {
            generation: 2,
            batch
        }));
        let error = poll_commit(&mut adapter).expect_err("a keyless change cannot commit");
        assert!(
            error.contains("noRowIdentity") || error.contains("primary key"),
            "the refusal names the missing identity: {error}"
        );
    }

    /// Poll the adapter until its query job answers.
    fn poll_query(adapter: &mut LiveAdapter) -> Result<TablePage, String> {
        poll_native_query(adapter).map(|result| result.page)
    }

    fn poll_native_query(adapter: &mut LiveAdapter) -> Result<NativeQueryPage, String> {
        for _ in 0..300 {
            for delivery in adapter.poll_jobs() {
                if let AdapterDelivery::QueryPage { page, .. } = delivery {
                    return page;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the query job never answered");
    }

    #[test]
    fn scoped_query_worker_drops_retired_or_cancelled_owner_before_dispatch() {
        let root = tempfile::tempdir().unwrap();
        let mut adapter = opened_sqlite_adapter(root.path(), "readonly.sqlite", true);
        // Stock SQLite does not advertise the PostgreSQL database picker.
        // This exercise uses the genuine SQLite worker and a test-owned
        // database choice so it proves dispatch/ownership, not stock UI.
        assert!(adapter.native_query_database_context().is_none());
        let target = adapter.native_from_catalog_target().unwrap();
        let db = root.path().join("readonly.sqlite");
        let db_before = std::fs::read(&db).unwrap();
        let history = root.path().join("query-history.json");
        let before = std::fs::read(&history).ok();
        assert!(adapter.begin_job(AdapterJob::OpenConnection {
            generation: 7,
            id: target.connection_id.clone(),
        }));
        poll_open(&mut adapter).unwrap(); // Same profile and database, newer owner.
        assert!(adapter.native_query_database_context().is_none());
        assert!(!adapter.begin_native_query_at(6, "SELECT 1".into(), target.clone(), false));
        {
            let mut session = adapter.session.lock().unwrap();
            assert_eq!(session.generation, 7);
            assert!(session.read_only);
            assert_eq!(
                session.connection.as_deref(),
                Some(target.connection_id.as_str())
            );
            assert_eq!(session.database.as_deref(), Some(target.database.as_str()));
            session.query_databases = Some(datazen_ui_api::QueryDatabaseContext {
                current: target.clone(),
                choices: vec![target.database.clone()],
            });
        }
        for (session_generation, cancelled, expected) in [
            (1, false, "The selected query session is no longer current."),
            (7, true, "The query was cancelled before execution."),
        ] {
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(cancelled));
            adapter
                .jobs
                .lock()
                .unwrap()
                .send(HostJob::RunQuery {
                    generation: 8,
                    session: QueuedSqlAdmission::capture(&adapter.session),
                    sql: "SELECT 17 AS scoped_value".into(),
                    history_sql: None,
                    stop,
                    script: false,
                    scope: Some(ScopedQuery {
                        target: target.clone(),
                        session_generation,
                        editor_tab: None,
                        attachment: None,
                    }),
                    configured_limit: None,
                })
                .unwrap();
            assert_eq!(poll_query(&mut adapter).unwrap_err(), expected);
            assert_eq!(std::fs::read(&history).ok(), before);
        }
        assert!(adapter.begin_native_query_at(
            9,
            "SELECT 23 AS scoped_value".into(),
            target,
            false
        ));
        assert_eq!(
            poll_query(&mut adapter).unwrap().rows,
            vec![vec!["23".to_owned()]]
        );
        assert_eq!(std::fs::read(&db).unwrap(), db_before);
    }

    #[test]
    fn ordinary_and_script_query_fifo_reject_stale_pool_but_accept_current_dispatch() {
        let dir = temp_dir("query-admission-stale-pool");
        let mut adapter = opened_adapter(&dir);
        for (generation, script) in [(20, false), (21, true)] {
            let mut expected =
                QueuedSqlAdmission::snapshot(&adapter.session.lock().unwrap()).unwrap();
            expected.pool_id.push_str("-superseded");
            adapter
                .jobs
                .lock()
                .unwrap()
                .send(HostJob::RunQuery {
                    generation,
                    session: QueuedSqlAdmission::ExactSql(Some(expected)),
                    sql: "SELECT 17 AS wrong_session".into(),
                    history_sql: None,
                    stop: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                    script,
                    scope: None,
                    configured_limit: None,
                })
                .unwrap();
        }
        let mut replies = [false; 2];
        for _ in 0..300 {
            for answer in adapter.poll_jobs() {
                let (i, error) = match answer {
                    AdapterDelivery::QueryPage {
                        generation: 20,
                        page,
                        artifact: None,
                        ..
                    } => (0, page.err()),
                    AdapterDelivery::QueryScriptPages {
                        generation: 21,
                        pages,
                    } => (1, pages.err()),
                    _ => continue,
                };
                assert_eq!(
                    error.as_deref(),
                    Some("The selected query session is no longer current.")
                );
                replies[i] = true;
            }
            if replies.iter().all(|received| *received) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(replies, [true; 2]);
        assert!(adapter.begin_job(AdapterJob::RunQuery {
            generation: 22,
            sql: "SELECT 23 AS current_session".into()
        }));
        assert_eq!(
            poll_query(&mut adapter).unwrap().rows,
            vec![vec!["23".to_owned()]]
        );
    }

    #[test]
    fn query_job_keeps_sqlite_driver_type_names_even_for_identical_display_text() {
        let dir = temp_dir("query-column-type-receipt");
        let mut adapter = opened_adapter(&dir);
        assert!(adapter.begin_job(AdapterJob::RunQuery {
            generation: 2,
            sql: "UPDATE users SET name = '0' WHERE id = 0".into(),
        }));
        poll_native_query(&mut adapter).expect("fixture update finishes");
        assert!(adapter.begin_job(AdapterJob::RunQuery {
            generation: 3,
            sql: "SELECT id AS value, name AS value FROM users WHERE id = 0".into(),
        }));
        let result = poll_native_query(&mut adapter).expect("real SQLite job returns");
        assert_eq!(result.page.columns, ["value", "value"]);
        assert_eq!(result.page.rows.len(), 1);
        assert_eq!(result.page.rows[0], ["0", "0"]);
        assert_eq!(result.column_types.len(), 2);
        assert!(result.column_types[0].eq_ignore_ascii_case("integer"));
        assert!(result.column_types[1].eq_ignore_ascii_case("text"));
    }

    #[test]
    fn query_jobs_run_real_sql_and_answer_real_rows() {
        let dir = temp_dir("query");
        let mut adapter = opened_adapter(&dir);

        // A real SELECT through the runtime: the columns and the rows are the
        // driver's answer.
        assert!(adapter.begin_job(AdapterJob::RunQuery {
            generation: 2,
            sql: "SELECT id, name FROM users WHERE id < 3 ORDER BY id".into(),
        }));
        let page = poll_query(&mut adapter).expect("the query answers");
        assert_eq!(page.columns, vec!["id".to_string(), "name".to_string()]);
        assert_eq!(page.rows.len(), 3, "three rows match the WHERE");
        assert_eq!(page.rows[0], vec!["0".to_string(), "user-00".to_string()]);
        assert_eq!(page.rows[2], vec!["2".to_string(), "user-02".to_string()]);
        assert_eq!(page.total_rows, 3);
        assert!(page.read_only.is_some(), "the result page is read-only");

        // A write statement works through the same path: the rows affected
        // come back as the driver's report (the page is empty, the write
        // happened - the next query sees it).
        assert!(adapter.begin_job(AdapterJob::RunQuery {
            generation: 3,
            sql: "UPDATE users SET name = 'touched' WHERE id = 1".into(),
        }));
        let page = poll_query(&mut adapter).expect("the write answers");
        assert!(page.rows.is_empty(), "an UPDATE answers no rows");

        assert!(adapter.begin_job(AdapterJob::RunQuery {
            generation: 4,
            sql: "SELECT name FROM users WHERE id = 1".into(),
        }));
        let page = poll_query(&mut adapter).expect("the read-back answers");
        assert_eq!(page.rows[0][0], "touched", "the write really landed");

        // A broken statement is a failure sentence, not an empty page.
        assert!(adapter.begin_job(AdapterJob::RunQuery {
            generation: 5,
            sql: "SELECT no_such_column FROM users".into(),
        }));
        let error = poll_query(&mut adapter).expect_err("a broken statement fails");
        assert!(!error.is_empty(), "the failure carries a sentence: {error}");
    }

    #[test]
    fn a_query_without_a_session_answers_a_sentence() {
        let dir = temp_dir("query-closed");
        let store_path = dir.join("connections.json");
        let mut adapter = LiveAdapter::new(Arc::new(
            FileConnectionRepository::open(&store_path).unwrap(),
        ));
        assert!(adapter.begin_job(AdapterJob::RunQuery {
            generation: 1,
            sql: "SELECT 1".into(),
        }));
        let error = poll_query(&mut adapter).expect_err("no session, no query");
        assert!(
            error.contains("session"),
            "the sentence names the state: {error}"
        );
    }

    #[test]
    fn editor_font_size_round_trips_the_app_preference_and_rejects_invalid_ranges() {
        use datazen_ui_api::Setting;

        let dir = temp_dir("editor-font-size");
        let path = dir.join("settings.json");
        std::fs::write(&path, r#"{"editorFontSize":17,"otherField":true}"#).unwrap();
        let repository =
            Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap());
        let mut adapter = LiveAdapter::with_data_dir(repository.clone(), &dir);
        assert_eq!(
            adapter.read_ui_settings().unwrap(),
            vec![Setting::EditorFontSize { points: 17 }]
        );

        for points in [10, 24, 20] {
            adapter
                .write_ui_setting(Setting::EditorFontSize { points })
                .unwrap();
        }
        let before = std::fs::read(&path).unwrap();
        for points in [0, 9, 25, u32::MAX] {
            assert!(adapter
                .write_ui_setting(Setting::EditorFontSize { points })
                .is_err());
        }
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let document: serde_json::Value = serde_json::from_slice(&before).unwrap();
        assert_eq!(document["editorFontSize"], serde_json::json!(20));
        assert_eq!(document["otherField"], serde_json::json!(true));
        assert!(
            document.get("ui").is_none(),
            "no shadow copy of the React preference"
        );
        drop(adapter);
        let reopened = LiveAdapter::with_data_dir(repository, &dir);
        assert_eq!(
            reopened.read_ui_settings().unwrap(),
            vec![Setting::EditorFontSize { points: 20 }]
        );
    }

    #[test]
    fn editor_font_family_uses_the_same_app_field_and_preserves_unknown_until_chosen() {
        use datazen_ui_api::{EditorFontFamily, Setting};

        let dir = temp_dir("editor-font-family");
        let path = dir.join("settings.json");
        let old =
            br#"{"editorFontFamily":"Example Custom, monospace","editorFontSize":17,"keep":true}"#;
        std::fs::write(&path, old).unwrap();
        let repo = Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap());
        let mut app = LiveAdapter::with_data_dir(repo.clone(), &dir);
        assert_eq!(
            app.read_ui_settings().unwrap(),
            vec![Setting::EditorFontSize { points: 17 }]
        );
        assert_eq!(std::fs::read(&path).unwrap(), old);

        for family in [EditorFontFamily::System, EditorFontFamily::Bundled] {
            let preference = Setting::EditorFontFamily { family };
            app.write_ui_setting(preference.clone()).unwrap();
            let doc: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(
                doc,
                serde_json::json!({
                    "editorFontFamily": family.css_family(), "editorFontSize": 17, "keep": true,
                })
            );
            drop(app);
            app = LiveAdapter::with_data_dir(repo.clone(), &dir);
            assert!(app.read_ui_settings().unwrap().contains(&preference));
        }
    }

    #[test]
    fn editor_soft_wrap_pref_defaults_on_and_persists_off_after_strict_peer_safe_write() {
        let profile = tempfile::tempdir().unwrap();
        let path = profile.path().join("settings.json");
        let repo = Arc::new(
            FileConnectionRepository::open(&profile.path().join("connections.json")).unwrap(),
        );
        {
            let live = LiveAdapter::with_data_dir(repo.clone(), profile.path());
            assert_eq!(live.read_native_editor_soft_wrap().unwrap(), Some(true));
            assert!(!path.exists(), "a fresh read must not seed settings");
        }

        let old = br#"{"editorSoftWrap":"invalid","ui":{"language":"en","tablePageSize":50}}"#;
        std::fs::write(&path, old).unwrap();
        let mut live = LiveAdapter::with_data_dir(repo.clone(), profile.path());
        assert_eq!(live.read_native_editor_soft_wrap().unwrap(), Some(true));
        assert_eq!(std::fs::read(&path).unwrap(), old);

        let peer = br#"{"editorSoftWrap":"invalid","ui":{"language":"en","tablePageSize":100},"peer":{"keep":7}}"#;
        std::fs::write(&path, peer).unwrap();
        let temp = path.with_extension("json.tmp");
        std::fs::create_dir(&temp).unwrap();
        assert!(live.write_native_editor_soft_wrap(false).is_err());
        assert_eq!(live.read_native_editor_soft_wrap().unwrap(), Some(true));
        assert_eq!(std::fs::read(&path).unwrap(), peer);
        std::fs::remove_dir(&temp).unwrap();

        live.write_native_editor_soft_wrap(false).unwrap();
        assert_eq!(live.read_native_editor_soft_wrap().unwrap(), Some(false));
        let saved = std::fs::read(&path).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&saved).unwrap(),
            serde_json::json!({"editorSoftWrap":false,"ui":{"language":"en","tablePageSize":100},"peer":{"keep":7}})
        );
        drop(live);
        let restarted = LiveAdapter::with_data_dir(repo, profile.path());
        assert_eq!(
            restarted.read_native_editor_soft_wrap().unwrap(),
            Some(false)
        );
        assert_eq!(std::fs::read(&path).unwrap(), saved);
    }

    #[test]
    fn editor_completion_quote_policy_round_trips_without_rewriting_legacy_values() {
        use datazen_ui_api::{NativeEditorCompletionQuotePolicy as Policy, Setting};

        let dir = temp_dir("editor-completion-quote-policy");
        let path = dir.join("settings.json");
        let repo = Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap());
        for old in [
            br#"{"editorFontSize":17,"keep":true}"#.as_slice(),
            br#"{"editorCompletionQuotePolicy":"future-unknown","editorFontSize":17,"keep":true}"#
                .as_slice(),
        ] {
            std::fs::write(&path, old).unwrap();
            let app = LiveAdapter::with_data_dir(repo.clone(), &dir);
            assert_eq!(
                app.read_ui_settings().unwrap(),
                vec![Setting::EditorFontSize { points: 17 }]
            );
            assert_eq!(std::fs::read(&path).unwrap(), old);
        }
        assert_eq!(Policy::default(), Policy::Unquoted);
        assert_eq!(Policy::from_wire("ALWAYS"), None);
        let mut app = LiveAdapter::with_data_dir(repo.clone(), &dir);
        for (policy, wire) in [
            (Policy::Always, "always"),
            (Policy::Both, "both"),
            (Policy::Unquoted, "unquoted"),
        ] {
            let preference = Setting::EditorCompletionQuotePolicy { policy };
            app.write_ui_setting(preference.clone()).unwrap();
            let doc: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(
                doc,
                serde_json::json!({
                    "editorCompletionQuotePolicy": wire, "editorFontSize": 17, "keep": true,
                })
            );
            drop(app);
            app = LiveAdapter::with_data_dir(repo.clone(), &dir);
            assert!(app.read_ui_settings().unwrap().contains(&preference));
        }
    }

    #[test]
    fn editor_completion_table_prefix_round_trips_and_keeps_unknown_values_untouched() {
        use datazen_ui_api::Setting;

        let dir = temp_dir("editor-completion-table-prefix");
        let path = dir.join("settings.json");
        let repo = Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap());
        let old = br#"{"editorCompletionIncludeTablePrefix":"future","ui":{"language":"en"},"keep":true}"#;
        std::fs::write(&path, old).unwrap();
        let mut app = LiveAdapter::with_data_dir(repo.clone(), &dir);
        assert_eq!(
            app.read_ui_settings().unwrap(),
            vec![Setting::BuiltinLanguage {
                locale: datazen_ui_api::BuiltinLanguage::English,
            }]
        );
        assert_eq!(std::fs::read(&path).unwrap(), old);

        for enabled in [false, true] {
            let preference = Setting::EditorCompletionIncludeTablePrefix { enabled };
            app.write_ui_setting(preference.clone()).unwrap();
            let document: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(document["editorCompletionIncludeTablePrefix"], enabled);
            assert_eq!(document["keep"], true);
            drop(app);
            app = LiveAdapter::with_data_dir(repo.clone(), &dir);
            assert!(app.read_ui_settings().unwrap().contains(&preference));
        }
    }

    #[test]
    fn sql_syntax_theme_uses_the_flat_compatible_slot_and_recovers_from_unknown() {
        use datazen_ui_api::{Setting, SqlSyntaxTheme};

        let dir = temp_dir("editor-syntax-theme");
        let path = dir.join("settings.json");
        let old = br#"{"sqlSyntaxTheme":"future-unknown","editorFontSize":17,"keep":true}"#;
        std::fs::write(&path, old).unwrap();
        let repository =
            Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap());
        let mut app = LiveAdapter::with_data_dir(repository.clone(), &dir);
        assert_eq!(
            app.read_ui_settings().unwrap(),
            vec![Setting::EditorFontSize { points: 17 }]
        );
        assert_eq!(std::fs::read(&path).unwrap(), old);

        let theme = SqlSyntaxTheme::from_id("dracula").unwrap();
        app.write_ui_setting(Setting::SqlSyntaxTheme { theme })
            .unwrap();
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "sqlSyntaxTheme": "dracula", "editorFontSize": 17, "keep": true,
            })
        );
        drop(app);

        let mut app = LiveAdapter::with_data_dir(repository.clone(), &dir);
        assert!(app
            .read_ui_settings()
            .unwrap()
            .contains(&Setting::SqlSyntaxTheme { theme }));
        app.write_ui_setting(Setting::SqlSyntaxTheme {
            theme: SqlSyntaxTheme::DEFAULT,
        })
        .unwrap();
        drop(app);
        let app = LiveAdapter::with_data_dir(repository, &dir);
        assert!(app
            .read_ui_settings()
            .unwrap()
            .contains(&Setting::SqlSyntaxTheme {
                theme: SqlSyntaxTheme::DEFAULT,
            }));
    }

    #[test]
    fn workflow_sidebar_drag_commits_to_file_and_remounts_at_the_saved_width() {
        fn mount_workflow(dir: &std::path::Path) -> rune::Runtime<datazen_ui::AppState> {
            let mut rt = datazen_ui::test_support::runtime();
            let repo = FileConnectionRepository::open(&dir.join("connections.json"))
                .expect("isolated connection repository");
            rt.state.desktop = Box::new(LiveAdapter::with_data_dir(Arc::new(repo), dir));
            rt.frame(0.0);
            let (x, y) = rt.find("rail-workflows").expect("live Workflow rail route");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0);
            rt
        }

        let dir = tempfile::tempdir().expect("isolated native data folder");
        let settings = dir.path().join("settings.json");
        let initial_layout = serde_json::json!({
            "sidebar-rail-width": 112,
            "navigator-width": 334,
        });
        std::fs::write(
            &settings,
            serde_json::json!({ "ui": { "layout": initial_layout.clone() } }).to_string(),
        )
        .expect("seed unrelated layout settings");
        let read_layout = || {
            let raw = std::fs::read_to_string(&settings).expect("real settings file");
            let doc: serde_json::Value = serde_json::from_str(&raw).expect("valid settings JSON");
            doc["ui"]["layout"].clone()
        };
        let width = |rt: &rune::Runtime<datazen_ui::AppState>| {
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some("workflow-sidebar"))
                .expect("real workflow pane")
                .rect[2]
        };

        let mut app = mount_workflow(dir.path());
        assert_eq!(width(&app), 256.0);
        let (x, y) = app
            .find("splitter:workflow.sidebar")
            .expect("unchanged drag handle");
        app.pointer_down(x, y);
        app.frame(1.0 / 60.0);
        app.pointer_move(x + 100.0, y);
        app.frame(1.0 / 60.0);
        assert_eq!(width(&app), 356.0, "actual rendered drag preview");
        assert_eq!(
            read_layout(),
            initial_layout,
            "drag preview is not a durable write"
        );

        app.pointer_up(x + 100.0, y);
        app.frame(1.0 / 60.0);
        app.settle_all();
        app.frame(1.0 / 60.0);
        assert_eq!(width(&app), 356.0, "no snap-back on release");
        assert_eq!(
            app.state.splitter_preview, None,
            "no preview is propping up the width"
        );
        assert_eq!(
            read_layout(),
            serde_json::json!({
                "sidebar-rail-width": 112,
                "navigator-width": 334,
                "workflow-sidebar-width": 356,
            }),
            "native disk write changes only the Workflow width",
        );

        drop(app);
        // Rebuild both host and UI; neither shares the old settings cache,
        // pane layout, drag state, or any AppState from the first mount.
        let reopened = mount_workflow(dir.path());
        assert_eq!(reopened.state.splitter_preview, None);
        assert_eq!(
            width(&reopened),
            356.0,
            "new mount reads the committed disk value"
        );
        assert_eq!(reopened.state.sidebar_rail_width(), 112);
        assert_eq!(reopened.state.navigator_width(), 334);
    }

    #[test]
    fn ui_settings_persist_through_the_file_and_survive_a_reopen() {
        let dir = temp_dir("settings");
        let store_path = dir.join("connections.json");
        let repository = Arc::new(FileConnectionRepository::open(&store_path).unwrap());

        // A fresh adapter: no ui settings yet (the memory port's defaults
        // answer the UI), a write lands in the file, a read answers it.
        let mut adapter = LiveAdapter::with_data_dir(repository.clone(), &dir);
        assert!(
            adapter.read_ui_settings().is_err(),
            "a fresh install has no ui settings"
        );
        assert_eq!(
            adapter.native_context_directory().unwrap(),
            dir.join("contexts").to_string_lossy()
        );
        let context_dir = datazen_ui_api::Setting::ContextDir {
            path: "/tmp/datazen-context-fixture".into(),
        };
        adapter.write_ui_setting(context_dir.clone()).unwrap();
        assert_eq!(
            adapter.native_context_directory().unwrap(),
            "/tmp/datazen-context-fixture"
        );
        adapter
            .write_ui_setting(datazen_ui_api::Setting::TablePageSize { rows: 50 })
            .unwrap();
        adapter
            .write_ui_setting(datazen_ui_api::Setting::Theme { dark: false })
            .unwrap();
        let settings = adapter.read_ui_settings().unwrap();
        assert!(settings.contains(&context_dir));
        assert!(settings.contains(&datazen_ui_api::Setting::TablePageSize { rows: 50 }));
        assert!(settings.contains(&datazen_ui_api::Setting::Theme { dark: false }));
        assert!(
            dir.join("settings.json").exists(),
            "the settings file exists"
        );

        // A fresh adapter over the same data dir sees them: persistence.
        let mut reopened = LiveAdapter::with_data_dir(repository.clone(), &dir);
        let settings = reopened.read_ui_settings().unwrap();
        assert!(settings.contains(&context_dir));
        assert!(settings.contains(&datazen_ui_api::Setting::TablePageSize { rows: 50 }));

        // The validation rules are the product's, not the store's: an
        // out-of-range page size is refused and nothing is written.
        let before = dir.join("settings.json");
        let before = std::fs::read_to_string(&before).unwrap();
        let error = reopened
            .write_ui_setting(datazen_ui_api::Setting::TablePageSize { rows: 999 })
            .unwrap_err();
        assert!(
            error.contains("1..=500"),
            "the refusal names the rule: {error}"
        );
        let after = std::fs::read_to_string(&dir.join("settings.json")).unwrap();
        assert_eq!(before, after, "a refused write changes nothing on disk");

        // Layout sizes (L1) land in the ui object's layout sub-object and
        // survive a reopen; a second write to the same region replaces in
        // place, another region coexists.
        let size = |key: &str, points: u32| datazen_ui_api::Setting::Layout {
            key: key.into(),
            value: points,
        };
        reopened
            .write_ui_setting(size("navigator-width", 280))
            .unwrap();
        reopened
            .write_ui_setting(size("navigator-width", 312))
            .unwrap();
        reopened
            .write_ui_setting(size("editor-height", 320))
            .unwrap();
        let settings = reopened.read_ui_settings().unwrap();
        assert!(settings.contains(&size("navigator-width", 312)));
        assert!(settings.contains(&size("editor-height", 320)));
        let mut fresh = LiveAdapter::with_data_dir(repository, &dir);
        assert!(
            fresh
                .read_ui_settings()
                .unwrap()
                .contains(&size("navigator-width", 312)),
            "the layout size survives a reopen"
        );

        // The shared validation refuses a bad layout key and a bad size, and
        // the file stays as it was.
        let before = std::fs::read_to_string(&dir.join("settings.json")).unwrap();
        let error = fresh.write_ui_setting(size("Navigator", 280)).unwrap_err();
        assert!(
            error.contains("layout key"),
            "the refusal names the rule: {error}"
        );
        let error = fresh
            .write_ui_setting(size("navigator-width", 0))
            .unwrap_err();
        assert!(
            error.contains("1..=10000"),
            "the refusal names the rule: {error}"
        );
        let after = std::fs::read_to_string(&dir.join("settings.json")).unwrap();
        assert_eq!(
            before, after,
            "a refused layout write changes nothing on disk"
        );
    }

    #[test]
    fn executed_statements_land_in_the_history_file() {
        let dir = temp_dir("history");
        let mut adapter = opened_adapter(&dir);

        // One successful query and one failed one — both belong in history.
        assert!(adapter.begin_job(AdapterJob::RunQuery {
            generation: 2,
            sql: "SELECT id FROM users WHERE id = 0".into(),
        }));
        poll_query(&mut adapter).expect("the good query answers");
        assert!(adapter.begin_job(AdapterJob::RunQuery {
            generation: 3,
            sql: "SELECT no_such_column FROM users".into(),
        }));
        poll_query(&mut adapter).expect_err("the broken statement fails");

        // The history file holds both, with their verdicts and timing.
        let path = dir.join("query-history.json");
        let raw = std::fs::read_to_string(&path).expect("the history file exists");
        let entries: Vec<datazen::history::QueryHistoryEntry> =
            serde_json::from_str(&raw).expect("the history parses");
        assert_eq!(entries.len(), 2, "both statements are recorded");
        assert!(entries.iter().all(|entry| entry.connection_id == "live"));
        let good = entries
            .iter()
            .find(|entry| entry.sql.contains("id = 0"))
            .unwrap();
        assert!(good.success, "the successful query is marked");
        let bad = entries
            .iter()
            .find(|entry| entry.sql.contains("no_such_column"))
            .unwrap();
        assert!(!bad.success, "the failed query is marked");
        assert!(
            bad.error_message.is_some(),
            "the failure carries its sentence"
        );
        assert!(
            good.execution_time_ms > 0 || bad.execution_time_ms > 0,
            "the timing was measured"
        );
    }

    #[test]
    fn sensitive_bind_execution_keeps_placeholders_in_query_history() {
        let dir = temp_dir("history-sensitive-bind");
        let mut adapter = opened_adapter(&dir);
        let target = adapter
            .native_from_catalog_target()
            .expect("the open SQLite profile supplies an exact target");
        assert!(adapter.begin_owned_native_query_with_history(
            1,
            4,
            "SELECT 'hidden-secret' AS token".into(),
            target,
            None,
            false,
            Some("SELECT :token AS token".into()),
        ));
        assert!(poll_query(&mut adapter).is_ok());

        let path = dir.join("query-history.json");
        let raw = std::fs::read_to_string(path).expect("the history file exists");
        let entries: Vec<datazen::history::QueryHistoryEntry> =
            serde_json::from_str(&raw).expect("the history parses");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].sql, "SELECT :token AS token");
        assert!(!entries[0].sql.contains("hidden-secret"));
    }

    #[test]
    fn sqlite_er_bundle_is_complete_owner_scoped_and_does_not_warm_structure_cache() {
        use datazen_ui_api::native_er_catalog::{Error, Request};
        let dir = temp_dir("er-bulk-readonly");
        let mut adapter = opened_sqlite_adapter(&dir, "er.sqlite", true);
        let db = dir.join("er.sqlite");
        let before = std::fs::read(&db).unwrap();
        let owner = adapter.native_navigator_objects_attachment().unwrap();
        let request = Request {
            attachment: owner,
            epoch: 6,
            database: "main".into(),
            display_schema: "main".into(),
            tables: vec!["events".into(), "orders".into(), "users".into()],
        };
        let mut partial = request.clone();
        partial.tables.pop();
        assert_eq!(
            adapter
                .begin_native_er_catalog(partial)
                .unwrap()
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap()
                .result,
            Err(Error::Stale)
        );
        let reply = adapter
            .begin_native_er_catalog(request.clone())
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        assert_eq!(reply.request, request);
        let rows = reply.result.unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1].relation.table, "orders");
        assert_eq!(rows[1].primary_keys, ["id"]);
        assert_eq!(rows[1].foreign_keys[0].target.table, "users");
        assert_eq!(
            rows[1].foreign_keys[0].target_columns,
            [Some("id".to_owned())]
        );
        assert!(adapter.schemas.lock().unwrap().is_empty());
        assert!(adapter.begin_job(AdapterJob::OpenConnection {
            generation: 2,
            id: "live".into()
        }));
        poll_open(&mut adapter).unwrap();
        assert!(matches!(
            adapter.begin_native_er_catalog(request),
            Err(Error::Stale)
        ));
        assert_eq!(std::fs::read(&db).unwrap(), before);
    }

    #[test]
    fn structure_reads_answer_the_real_catalog() {
        let dir = temp_dir("structure-warm-catalog");
        let mut adapter = opened_adapter(&dir);

        // Warm the cache through a read (the page the grid would load).
        assert!(adapter.begin_job(AdapterJob::ReadTable {
            generation: 2,
            table: "orders".into(),
            page: 0,
            page_size: 25,
            sort: None,
            filter: None,
            structured: vec![],
        }));
        poll_read(&mut adapter).expect("the read answers");

        // The columns page: the driver's names, types, nullability.
        let columns = adapter.table_columns("orders").expect("the columns answer");
        assert_eq!(columns.len(), 3);
        assert_eq!(columns[0].name, "id");
        assert_eq!(columns[1].name, "user_id");
        assert!(!columns[1].nullable, "user_id is NOT NULL");
        assert!(columns[2].nullable, "note is nullable");

        // The index list keeps the compound-free but real index, with its
        // uniqueness.
        let indexes = adapter.table_indexes("orders").expect("the indexes answer");
        let unique = indexes
            .iter()
            .find(|index| index.name == "idx_orders_note")
            .expect("the created index is listed");
        assert!(unique.unique, "the index was created UNIQUE");
        assert_eq!(unique.columns, vec!["note".to_string()]);

        // The foreign key list keeps the reference whole.
        let keys = adapter
            .table_foreign_keys("orders")
            .expect("the keys answer");
        let fk = keys
            .iter()
            .find(|key| key.columns == vec!["user_id".to_string()])
            .expect("the FK is listed");
        assert_eq!(fk.target_table, "users");
        assert_eq!(fk.target_columns, vec!["id".to_string()]);

        // The DDL travels with the structure job (E1); its synchronous
        // path is closed (E3).
        assert!(adapter.begin_job(AdapterJob::ReadStructure {
            generation: 3,
            table: "orders".into(),
        }));
        let structure = poll_structure(&mut adapter, "orders").expect("the structure answers");
        let ddl = &structure.ddl;
        assert!(
            ddl.to_lowercase().contains("create table"),
            "the DDL names the object: {ddl}"
        );
        assert!(ddl.contains("orders"), "the DDL is about this table: {ddl}");

        // A table the catalog does not know is a failure sentence — the
        // cache-miss sentence now that the jobs own the reads (E3).
        let error = adapter.table_columns("nope").unwrap_err();
        assert!(!error.is_empty(), "the failure carries a sentence: {error}");
    }

    /// Wait for a workflow run job's delivery (T8).
    fn poll_workflow_run(
        adapter: &mut LiveAdapter,
        generation: u32,
    ) -> Option<Result<Vec<WorkflowStepResult>, String>> {
        for _ in 0..300 {
            for delivery in adapter.poll_jobs() {
                if let AdapterDelivery::NativeWorkflowRun {
                    generation: g,
                    results,
                } = delivery
                {
                    if g == generation {
                        return Some(results.map(|result| result.summaries));
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    }

    /// Wait for a value search job's delivery (T4).
    fn poll_value_search(
        adapter: &mut LiveAdapter,
        generation: u32,
    ) -> Option<Vec<ValueSearchHit>> {
        for _ in 0..300 {
            for delivery in adapter.poll_jobs() {
                if let AdapterDelivery::ValueSearched {
                    generation: g,
                    hits,
                } = delivery
                {
                    if g == generation {
                        return Some(hits.expect("the scan succeeded"));
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    }

    /// Wait for a host job to reach a terminal status.
    fn wait_job(adapter: &LiveAdapter, job: u64) -> datazen_ui_api::ProgressSnapshot {
        for _ in 0..300 {
            if let Some(snapshot) = adapter.host_job_progress(job) {
                if snapshot.status != "running" {
                    return snapshot;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the job never finished");
    }

    #[test]
    fn export_jobs_write_real_csv_and_json() {
        let dir = temp_dir("export");
        let mut adapter = opened_adapter(&dir);

        // CSV: the whole table, header and every row, quoted where needed.
        let job = adapter
            .start_export("users", "csv", "", None)
            .expect("the export starts");
        let snapshot = wait_job(&adapter, job);
        assert_eq!(snapshot.status, "completed", "log: {:?}", snapshot.log);
        let exports = std::fs::read_dir(dir.join("exports")).expect("the exports dir exists");
        let csv = exports
            .filter_map(|entry| entry.ok())
            .find(|entry| entry.path().extension().is_some_and(|ext| ext == "csv"))
            .expect("a csv file was written");
        let body = std::fs::read_to_string(csv.path()).unwrap();
        let lines: Vec<&str> = body.lines().collect();
        assert_eq!(lines[0], "id,name", "the header names the columns");
        assert_eq!(lines.len(), 61, "60 rows plus the header");
        assert_eq!(lines[1], "0,user-00", "the first row");
        assert_eq!(lines[60], "59,user-59", "the last row");

        // A range the host cannot serve is refused honestly.
        let job = adapter
            .start_export("users", "csv", "rows 1-5", None)
            .expect("the job starts");
        let snapshot = wait_job(&adapter, job);
        assert_eq!(
            snapshot.status, "failed",
            "an unsupported range fails: {:?}",
            snapshot.log
        );

        // A format the host has not wired is refused honestly.
        let job = adapter
            .start_export("users", "sql", "", None)
            .expect("the job starts");
        let snapshot = wait_job(&adapter, job);
        assert_eq!(
            snapshot.status, "failed",
            "sql export is not wired: {:?}",
            snapshot.log
        );

        // T2: a picked save path wins over the default directory naming.
        let picked = dir.join("picked-exports").join("users.csv");
        let job = adapter
            .start_export("users", "csv", "", Some(picked.to_str().unwrap()))
            .expect("the export starts");
        let snapshot = wait_job(&adapter, job);
        assert_eq!(snapshot.status, "completed", "log: {:?}", snapshot.log);
        let body = std::fs::read_to_string(&picked).expect("the picked file was written");
        assert_eq!(
            body.lines().count(),
            61,
            "the same whole-table export lands at the picked path"
        );
    }

    #[test]
    fn backup_jobs_write_the_dump_to_the_chosen_path() {
        let dir = temp_dir("backup");
        let mut adapter = opened_adapter(&dir);
        let source = adapter.native_backup_source().unwrap();
        let picked = dir.join("picked-backup.sql");
        let job = adapter
            .start_native_backup(&source, &picked)
            .expect("the backup starts");
        let snapshot = wait_job(&adapter, job);
        assert_eq!(snapshot.status, "completed", "log: {:?}", snapshot.log);
        let body = std::fs::read_to_string(&picked).expect("the picked file was written");
        assert!(body.to_lowercase().contains("create table") && body.contains("users"));
        assert!(
            !dir.join("backups").exists(),
            "the worker never chooses a default"
        );
    }

    #[test]
    fn sqlite_backup_preserves_source_and_aliases_in_writable_and_read_only_modes() {
        for read_only in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let source = dir.path().join("source.sql");
            let mut adapter = opened_sqlite_adapter(dir.path(), "source.sql", read_only);
            let scope = adapter.native_backup_source().unwrap();
            let original = std::fs::read(&source).unwrap();
            let hardlink = dir.path().join("hardlink.sql");
            std::fs::hard_link(&source, &hardlink).unwrap();

            let mut forbidden = vec![source.clone(), hardlink];
            #[cfg(unix)]
            {
                let link = dir.path().join("symlink.sql");
                std::os::unix::fs::symlink(&source, &link).unwrap();
                forbidden.push(link);
            }
            for path in &forbidden {
                let job = adapter.start_native_backup(&scope, path).unwrap();
                let failed = wait_job(&adapter, job);
                assert_eq!(failed.status, "failed", "{path:?}: {:?}", failed.log);
                assert!(
                    failed
                        .log
                        .iter()
                        .any(|msg| msg.contains("different from the SQLite source")),
                    "{path:?}: {:?}",
                    failed.log
                );
                assert_eq!(
                    std::fs::read(path).unwrap(),
                    original,
                    "alias content was unchanged"
                );
            }

            let destination = dir.path().join("previous-backup.sql");
            std::fs::write(&destination, "an older dump").unwrap();
            let job = adapter.start_native_backup(&scope, &destination).unwrap();
            let snapshot = wait_job(&adapter, job);
            assert_eq!(snapshot.status, "completed", "{:?}", snapshot.log);
            let text = std::fs::read_to_string(destination).unwrap();
            assert!(text.to_lowercase().contains("create table") && text.contains("users"));
            for path in forbidden {
                assert_eq!(
                    std::fs::read(path).unwrap(),
                    original,
                    "the selected distinct output was the only write"
                );
            }
        }
    }

    #[test]
    fn connection_import_parses_previews_confirms_and_dedups() {
        let dir = temp_dir("import");
        // The store starts with one connection: "live".
        let store_path = dir.join("connections.json");
        save_connection(
            &store_path,
            sqlite_config(
                "live",
                Some(dir.join("live.db").to_string_lossy().into_owned()),
            ),
        );

        // A real-format export file: the TablePlus builder is the same
        // code path the desktop export uses.
        let export_configs = vec![
            sqlite_config("warehouse", Some("/data/warehouse.db".into())),
            sqlite_config(
                "live",
                Some(dir.join("live.db").to_string_lossy().into_owned()),
            ),
        ];
        let bytes =
            datazen::connection_import::build_tableplus_export(&export_configs, "import-password")
                .expect("the export builds");
        let export_path = dir.join("connections.tableplusconnection");
        std::fs::write(&export_path, bytes).unwrap();

        let mut adapter = LiveAdapter::with_data_dir(
            Arc::new(FileConnectionRepository::open(&store_path).unwrap()),
            &dir,
        );

        // Parse: the preview carries the format and the connections.
        let preview = adapter
            .parse_connections_import(export_path.to_str().unwrap(), "import-password")
            .expect("the export parses");
        assert_eq!(preview.format, "TablePlus");
        assert_eq!(
            preview.connections.len(),
            2,
            "both connections are in the preview"
        );
        assert!(
            preview
                .connections
                .iter()
                .any(|c| c.name == "warehouse" && c.engine == "sqlite"),
            "the sqlite engine is named: {:?}",
            preview.connections
        );

        // Nothing lands before the confirm.
        assert!(
            adapter.confirm_import(9999).is_err(),
            "an unknown handle is refused"
        );

        // Confirm: "warehouse" lands, "live" already exists and is skipped.
        let landed = adapter
            .confirm_import(preview.handle)
            .expect("the confirm saves");
        assert_eq!(landed, 1, "the duplicate name is skipped: {landed}");
        let listed = adapter.list_connections().expect("the store lists");
        assert_eq!(listed.len(), 2, "live + warehouse: {:?}", listed);
        assert!(listed.iter().any(|profile| profile.id == "warehouse"));

        // Importing the same file again lands nothing: every name is taken.
        let preview = adapter
            .parse_connections_import(export_path.to_str().unwrap(), "import-password")
            .expect("the export parses again");
        let landed = adapter
            .confirm_import(preview.handle)
            .expect("the confirm saves");
        assert_eq!(
            landed, 0,
            "a second import of the same file duplicates nothing"
        );
        let listed = adapter.list_connections().expect("the store lists");
        assert_eq!(listed.len(), 2, "still two: {:?}", listed);
    }

    #[test]
    fn a_bad_import_file_is_an_honest_error_and_nothing_lands() {
        let dir = temp_dir("import-bad");
        let store_path = dir.join("connections.json");
        save_connection(&store_path, sqlite_config("live", None));
        let mut adapter = LiveAdapter::with_data_dir(
            Arc::new(FileConnectionRepository::open(&store_path).unwrap()),
            &dir,
        );

        // Garbage: an honest parse error, nothing in the store.
        let bad = dir.join("garbage.tableplusconnection");
        std::fs::write(&bad, b"not an export at all").unwrap();
        let error = adapter
            .parse_connections_import(bad.to_str().unwrap(), "")
            .expect_err("the garbage is refused");
        assert!(!error.is_empty(), "the refusal carries a sentence: {error}");
        assert_eq!(
            adapter.list_connections().unwrap().len(),
            1,
            "nothing landed from the refused file"
        );

        // A missing file is the same honest shape.
        let error = adapter
            .parse_connections_import(dir.join("no-such.json").to_str().unwrap(), "")
            .expect_err("the missing file is refused");
        assert!(!error.is_empty(), "the refusal carries a sentence: {error}");
    }

    #[test]
    fn the_workflow_engine_runs_every_step_kind_over_the_live_session() {
        let dir = temp_dir("workflow-engine");
        let mut adapter = opened_adapter(&dir);

        // A definition with the step kinds the engine owns: a query, a
        // catalog read command, a condition on the query's answer, and a
        // foreach over the query's rows. The UI's save path writes
        // query-only definitions, so the test writes the definition into
        // the registry directly.
        let definition = WorkflowDefinition {
            database: None,
            id: "engine-test".into(),
            name: "engine test".into(),
            description: "written by the test".into(),
            version: None,
            author: None,
            variables: Vec::new(),
            connection: None,
            steps: vec![
                WorkflowStep::Query {
                    id: "count".into(),
                    sql: "SELECT id, name FROM users LIMIT 3".into(),
                    connection: None,
                    database: None,
                    timeout_secs: Some(60),
                    on_error: None,
                },
                WorkflowStep::Command {
                    id: "tables".into(),
                    command: "list_tables".into(),
                    connection: None,
                    input: serde_json::json!({}),
                    timeout_secs: Some(60),
                    on_error: None,
                },
                WorkflowStep::Condition {
                    id: "has_rows".into(),
                    expr: "steps.count.rows_count > 0".into(),
                    then_steps: vec![WorkflowStep::Query {
                        id: "first_row".into(),
                        sql: "SELECT name FROM users LIMIT 1".into(),
                        connection: None,
                        database: None,
                        timeout_secs: Some(60),
                        on_error: None,
                    }],
                    else_steps: None,
                },
                WorkflowStep::ForEach {
                    id: "each_user".into(),
                    items: "{{steps.count.rows}}".into(),
                    as_var: "user".into(),
                    steps: vec![WorkflowStep::Query {
                        id: "echo".into(),
                        sql: "SELECT '{{user.name}}' AS name".into(),
                        connection: None,
                        database: None,
                        timeout_secs: Some(60),
                        on_error: None,
                    }],
                    max_iterations: None,
                },
            ],
            blocks: Vec::new(),
            output: None,
            timeout_secs: Some(60),
            error_handling: None,
            schedule: None,
            visibility: WorkflowVisibility::User,
        };
        futures_executor::block_on(
            adapter
                .workflows
                .save(&crate::dashboards::host_scope(), &definition),
        )
        .unwrap();

        assert!(adapter.begin_job(AdapterJob::RunWorkflow {
            generation: 1,
            name: "engine test".into(),
            variables: Default::default(),
        }));
        let results = poll_workflow_run(&mut adapter, 1)
            .expect("the run answers")
            .expect("the engine ran the workflow");

        // count, tables, condition, first_row (the then branch), the three
        // echo iterations, the foreach's own row — in engine order.
        assert_eq!(results.len(), 8, "{results:?}");
        assert!(results.iter().all(|result| result.ok), "{results:?}");
        assert_eq!(results[0].step, "SELECT id, name FROM users LIMIT 3");
        assert_eq!(
            results[0].summary, "3 rows",
            "the query step reports its rows"
        );
        assert!(
            results[1].summary.contains("users"),
            "the list_tables command answered the real catalog: {}",
            results[1].summary
        );
        assert!(
            results[2].summary.contains("condition\":true"),
            "the condition matched: {}",
            results[2].summary
        );
        assert_eq!(
            results[3].summary, "1 rows",
            "the condition's then branch ran"
        );
        assert!(
            results[7].summary.contains("iterations_completed"),
            "the foreach reports its iterations: {}",
            results[7].summary
        );
    }

    #[test]
    fn an_ai_step_and_a_past_deadline_answer_honestly() {
        let dir = temp_dir("workflow-honest");
        let mut adapter = opened_adapter(&dir);

        // An AI step: the honest missing-backend sentence, and the workflow
        // report carries it as a failed step.
        let definition = WorkflowDefinition {
            database: None,
            id: "ai-test".into(),
            name: "ai test".into(),
            description: "written by the test".into(),
            version: None,
            author: None,
            variables: Vec::new(),
            connection: None,
            steps: vec![WorkflowStep::Ai {
                id: "ask".into(),
                prompt: "explain the users table".into(),
                timeout_secs: Some(60),
                on_error: None,
            }],
            blocks: Vec::new(),
            output: None,
            timeout_secs: Some(60),
            error_handling: None,
            schedule: None,
            visibility: WorkflowVisibility::User,
        };
        futures_executor::block_on(
            adapter
                .workflows
                .save(&crate::dashboards::host_scope(), &definition),
        )
        .unwrap();
        assert!(adapter.begin_job(AdapterJob::RunWorkflow {
            generation: 1,
            name: "ai test".into(),
            variables: Default::default(),
        }));
        let results = poll_workflow_run(&mut adapter, 1)
            .expect("the run answers")
            .expect("the engine ran the workflow");
        assert_eq!(results.len(), 1);
        assert!(!results[0].ok, "the AI step failed honestly");
        assert!(
            results[0].summary.contains("AI is not configured"),
            "the sentence names the missing backend: {}",
            results[0].summary
        );

        // A deadline already past: the host refuses before running anything.
        let host = LiveWorkflowHost {
            session: Arc::clone(&adapter.session),
            repository: Arc::new(
                FileConnectionRepository::open(&dir.join("connections.json")).unwrap(),
            ),
        };
        let step = datazen::workflow::domain::command::WorkflowCommandStep {
            id: "late".into(),
            command: "query".into(),
            connection: None,
            input: serde_json::json!({ "sql": "SELECT 1" }),
            timeout_secs: None,
            on_error: None,
        };
        let past = tokio::time::Instant::from_std(
            std::time::Instant::now() - std::time::Duration::from_secs(10),
        );
        let error = {
            use datazen::workflow::application::host::WorkflowHost as _;
            futures_executor::block_on(host.execute_command(&step, None, None, Some(past)))
                .expect_err("the past deadline is refused")
        };
        assert!(
            error.to_string().contains("deadline"),
            "the refusal names the deadline: {error}"
        );
    }

    /// Poll the adapter until its inbound job answers (E3).
    fn poll_inbound(adapter: &mut LiveAdapter, table: &str) -> Result<Vec<InboundRef>, String> {
        for _ in 0..300 {
            for delivery in adapter.poll_jobs() {
                if let AdapterDelivery::InboundRefsRead {
                    table: answered,
                    refs,
                    ..
                } = delivery
                {
                    if answered == table {
                        return refs;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the inbound job never answered");
    }

    #[test]
    fn inbound_references_answer_the_scan_over_the_live_session() {
        let dir = temp_dir("inbound");
        let mut adapter = opened_adapter(&dir);

        // The fixture: orders.user_id REFERENCES users(id).
        assert!(adapter.begin_job(AdapterJob::InboundRefs {
            generation: 2,
            table: "users".into(),
        }));
        let refs = poll_inbound(&mut adapter, "users").expect("the scan answers");
        assert_eq!(refs.len(), 1, "one referencing column: {refs:?}");
        assert_eq!(refs[0].table, "orders");
        assert_eq!(refs[0].column, "user_id");
        assert_eq!(refs[0].referenced_column, "id");

        // A table nothing references: the honest empty list.
        assert!(adapter.begin_job(AdapterJob::InboundRefs {
            generation: 3,
            table: "events".into(),
        }));
        let refs = poll_inbound(&mut adapter, "events").expect("the scan answers");
        assert!(refs.is_empty(), "no table references events: {refs:?}");

        // E3: the synchronous scan path stays closed — the catalog walk is
        // unbounded IO and never the frame loop's to wait for.
        let refused = adapter
            .table_inbound_references("users")
            .expect_err("the sync path refuses");
        assert!(
            refused.contains("inbound job"),
            "the sentence names the job path: {refused}"
        );
    }

    #[test]
    fn the_sync_structure_reads_serve_the_job_filled_cache_and_refuse_the_rest() {
        let dir = temp_dir("sync-teardown");
        let mut adapter = opened_adapter(&dir);

        // Before any job: a cache miss is an honest sentence, never a
        // synchronous fetch.
        let missing = adapter
            .table_columns("orders")
            .expect_err("the cache is empty");
        assert!(
            missing.contains("not loaded"),
            "the sentence names the cache: {missing}"
        );

        // One structure job fills the worker-maintained cache; the sync
        // reads answer from it afterwards.
        assert!(adapter.begin_job(AdapterJob::ReadStructure {
            generation: 2,
            table: "orders".into(),
        }));
        poll_structure(&mut adapter, "orders").expect("the structure reads");
        let columns = adapter
            .table_columns("orders")
            .expect("the cache serves the read");
        assert_eq!(columns.len(), 3, "{columns:?}");
        assert!(
            adapter.table_indexes("orders").is_ok(),
            "the same cache serves the indexes"
        );

        // The DDL read is part of the structure job; its sync path refuses.
        let ddl = adapter
            .table_ddl("orders")
            .expect_err("the sync DDL path refuses");
        assert!(
            ddl.contains("structure job"),
            "the sentence names the job: {ddl}"
        );
    }

    #[test]
    fn a_form_connection_lands_sealed_in_the_store() {
        let dir = temp_dir("form-save");
        let store_path = dir.join("connections.json");
        let mut adapter = LiveAdapter::with_data_dir(
            Arc::new(crate::store::test_support::file_store(&store_path)),
            &dir,
        );
        let draft = ConnectionDraft {
            name: "Warehouse".into(),
            engine: "postgresql".into(),
            address: "db.example.com:5432".into(),
            username: "app".into(),
            password: "s3cret".into(),
            database: "analytics".into(),
        };
        adapter.save_connection(&draft).expect("the form saves");

        // The file holds the config with the password sealed (T10), never
        // the plaintext; the remote fields all land.
        let raw = std::fs::read_to_string(&store_path).unwrap();
        assert!(raw.contains("postgresql"), "the engine lands: {raw}");
        assert!(raw.contains("db.example.com"), "the host lands: {raw}");
        assert!(raw.contains("analytics"), "the database lands: {raw}");
        assert!(
            !raw.contains("s3cret"),
            "the password never lands in plaintext: {raw}"
        );

        // The list serves it back under the slug the name mints.
        let listed = adapter.list_connections().unwrap();
        let saved = listed
            .iter()
            .find(|profile| profile.id == "warehouse")
            .expect("the slug id");
        assert_eq!(saved.engine, "postgresql");
        assert_eq!(saved.name, "Warehouse");
    }

    #[test]
    fn a_form_connection_refuses_what_the_host_does_not_link() {
        let dir = temp_dir("form-refuse");
        let store_path = dir.join("connections.json");
        let mut adapter = LiveAdapter::with_data_dir(
            Arc::new(crate::store::test_support::file_store(&store_path)),
            &dir,
        );
        // An engine outside the registry's admission is refused before
        // anything lands; the sentence names the linked set.
        let draft = ConnectionDraft {
            name: "Nope".into(),
            engine: "oracle".into(),
            address: "db.example.com".into(),
            ..ConnectionDraft::default()
        };
        let refused = adapter
            .save_connection(&draft)
            .expect_err("oracle is not linked");
        assert!(
            refused.contains("not among them"),
            "the sentence names it: {refused}"
        );
        // The empty engine has no default on the live host — the registry
        // admits types, not guesses.
        let empty = ConnectionDraft {
            engine: String::new(),
            ..draft
        };
        let refused = adapter
            .save_connection(&empty)
            .expect_err("an empty engine is not a linked type");
        assert!(
            refused.contains("not among them"),
            "the empty engine refuses: {refused}"
        );
        // A malformed port is a sentence, not a panic.
        let bad_port = ConnectionDraft {
            engine: "postgresql".into(),
            address: "db.example.com:not-a-port".into(),
            ..empty
        };
        let refused = adapter
            .save_connection(&bad_port)
            .expect_err("a malformed port refuses");
        assert_eq!(
            refused,
            "the address must be host or host:port with a numeric port"
        );
        assert!(
            adapter.list_connections().unwrap().is_empty(),
            "nothing landed"
        );

        // The whitelist answers the linked set — the same eleven the
        // registry admits (E4).
        assert!(adapter.available_engines().contains(&"sqlite".to_string()));
        assert!(adapter
            .available_engines()
            .contains(&"postgresql".to_string()));
        assert_eq!(adapter.available_engines().len(), 11);
    }

    #[test]
    fn remote_drivers_answer_honest_refusals_from_a_closed_port() {
        // Resolve the actual driver without contacting any database service the
        // developer may already have running on its usual port.
        let cases = [
            ("warehouse-pg", "postgresql"),
            ("warehouse-my", "mysql"),
            ("warehouse-redis", "redis"),
        ];
        for (id, engine) in cases {
            let port = {
                let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
                    .expect("reserve an unused loopback port");
                listener
                    .local_addr()
                    .expect("bound loopback address")
                    .port()
            };
            let dir = temp_dir(&format!("refused-{engine}"));
            let store_path = dir.join("connections.json");
            let mut config = sqlite_config(id, None);
            config.database_type = engine.into();
            config.host = Some("127.0.0.1".into());
            config.port = Some(port);
            config.username = Some("app".into());
            config.connection_timeout = 2;
            save_connection(&store_path, config);
            let mut adapter = LiveAdapter::with_data_dir(
                Arc::new(FileConnectionRepository::open(&store_path).unwrap()),
                &dir,
            );
            assert!(
                adapter.begin_job(AdapterJob::OpenConnection {
                    generation: 1,
                    id: id.into()
                }),
                "the host takes the open job"
            );
            let error = poll_open(&mut adapter).expect_err("a closed port cannot open");
            assert!(
                !error.contains("no driver"),
                "{engine}: the driver was resolved and invoked, not missing: {error}"
            );
            let lower = error.to_lowercase();
            assert!(
                lower.contains("connect") || lower.contains("refus"),
                "{engine}: the sentence is about the connection: {error}"
            );
        }
    }

    #[test]
    fn a_value_search_finds_the_columns_that_match() {
        let dir = temp_dir("value-search");
        let mut adapter = opened_adapter(&dir);

        // contains "user-4": the users.name column has ten matching rows
        // (user-40..user-49); events.label has none.
        assert!(adapter.begin_job(AdapterJob::ValueSearch {
            generation: 1,
            value: "user-4".into(),
            mode: "contains".into(),
        }));
        let hits = poll_value_search(&mut adapter, 1).expect("the scan answers");
        let users_name = hits
            .iter()
            .find(|hit| hit.table == "users" && hit.column == "name")
            .expect("users.name is a hit");
        assert_eq!(
            users_name.matches, 10,
            "user-40 through user-49: {:?}",
            hits
        );
        assert!(
            !hits.iter().any(|hit| hit.table == "events"),
            "events carries no matching value: {:?}",
            hits
        );

        // suffix "2": the names ending in 2 — user-02, 12, …, 52.
        assert!(adapter.begin_job(AdapterJob::ValueSearch {
            generation: 2,
            value: "2".into(),
            mode: "suffix".into(),
        }));
        let hits = poll_value_search(&mut adapter, 2).expect("the scan answers");
        let users_name = hits
            .iter()
            .find(|hit| hit.table == "users" && hit.column == "name")
            .expect("users.name is a hit");
        assert_eq!(users_name.matches, 6, "six names end in 2: {:?}", hits);

        // exact: one row.
        assert!(adapter.begin_job(AdapterJob::ValueSearch {
            generation: 3,
            value: "user-42".into(),
            mode: "exact".into(),
        }));
        let hits = poll_value_search(&mut adapter, 3).expect("the scan answers");
        assert_eq!(hits.len(), 1, "one column matches exactly: {:?}", hits);
        assert_eq!(hits[0].matches, 1);

        // A value nothing holds: the honest empty list.
        assert!(adapter.begin_job(AdapterJob::ValueSearch {
            generation: 4,
            value: "no such value".into(),
            mode: "contains".into(),
        }));
        let hits = poll_value_search(&mut adapter, 4).expect("the scan answers");
        assert!(hits.is_empty(), "no column matches: {:?}", hits);
    }

    #[test]
    fn scoped_navigator_search_accepts_current_sqlite_and_denies_old_session() {
        let dir = temp_dir("navigator-value-search");
        let mut adapter = opened_adapter(&dir);
        use datazen_ui_api::native_navigator_objects::{Operation, Reply, Request, ValueMatch};
        let attachment = adapter
            .native_navigator_objects_attachment()
            .expect("current SQLite attachment");
        let request = || Request {
            attachment: attachment.clone(),
            operation: Operation::SearchValues {
                target: datazen_ui_api::NativeStructureTarget {
                    connection: "live".into(),
                    session: 1,
                    database: "main".into(),
                    schema: "main".into(),
                    table: "users".into(),
                },
                mode: ValueMatch::Contains,
                value: "user-42".into(),
                cell_types: ["text"].into_iter().collect(),
            },
        };
        let pending = adapter.begin_native_navigator_objects(request()).unwrap();
        let answer = pending
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap();
        assert!(
            matches!(answer, Reply::ValueMatches { count: 1, columns } if columns.iter().any(|column| column == "name"))
        );

        assert!(adapter.begin_job(AdapterJob::OpenConnection {
            generation: 8,
            id: "live".into(),
        }));
        poll_open(&mut adapter).expect("the same profile opens a new session");
        assert!(adapter.begin_native_navigator_objects(request()).is_err());

        // A queued action is checked again against the actual worker session.
        let (reply, pending) = std::sync::mpsc::channel();
        adapter
            .jobs
            .lock()
            .unwrap()
            .send(HostJob::NavigatorObjects(request(), reply))
            .unwrap();
        assert!(pending
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .is_err());
    }

    #[test]
    fn snippets_persist_through_the_adapter_and_the_file() {
        let dir = temp_dir("snippets");
        let mut adapter = opened_adapter(&dir);

        // Create, refuse a duplicate, update, delete — through the adapter.
        adapter
            .save_snippet("top customers", "SELECT * FROM users")
            .unwrap();
        assert!(adapter.save_snippet("top customers", "SELECT 1").is_err());
        adapter
            .save_snippet("by name", "SELECT * FROM users ORDER BY name")
            .unwrap();
        adapter.update_snippet("by name", "SELECT 1").unwrap();
        let listed = adapter.snippets().unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[1].sql, "SELECT 1", "the update landed");
        adapter.delete_snippet("top customers").unwrap();
        assert_eq!(adapter.snippets().unwrap().len(), 1);

        // A fresh store over the same file reads the same snippets back:
        // the file is the store (the live session keeps the sqlite file
        // locked, so the reopen goes through the store, not the adapter).
        let store = crate::snippets::FileSnippets::open(&dir.join("snippets.json")).unwrap();
        let listed = store.list();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "by name");
        let on_disk = std::fs::read_to_string(dir.join("snippets.json")).unwrap();
        assert!(
            on_disk.contains("by name"),
            "the file carries the snippet: {on_disk}"
        );
    }

    #[test]
    fn sync_copies_a_table_and_compare_finds_the_missing_column() {
        let dir = temp_dir("sync");
        let store_path = dir.join("connections.json");
        // Source: the fixture database (users with 60 rows, orders with an
        // FK, events).
        let source_db = dir.join("live.db");
        create_sqlite_file(&source_db);
        let source_path = source_db.to_string_lossy().into_owned();
        // Target: a second real database. Its users table has the source's
        // shape (the sync's landing zone); its orders table is an older
        // shape — no note column — for the compare to find.
        let target_db = dir.join("target.db");
        std::fs::File::create(&target_db).expect("the empty target file");
        let target_path = target_db.to_string_lossy().into_owned();
        {
            let driver = crate::live::test_support::sqlite_driver();
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("the fixture runtime starts");
            let value = target_path.clone();
            runtime.block_on(async move {
                let config = sqlite_config("target", Some(value.clone()));
                let handle = driver.connect(&config).await.expect("the target opens");
                driver
                    .execute(
                        &handle,
                        "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)",
                    )
                    .await
                    .expect("the target users table is created");
                driver
                    .execute(
                        &handle,
                        "CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER)",
                    )
                    .await
                    .expect("the target orders table is created without the note column");
            });
        }

        // Both connections in the store; the adapter over them.
        let repository = Arc::new(FileConnectionRepository::open(&store_path).unwrap());
        let service = ConnectionService::new(repository.clone());
        futures_executor::block_on(service.save(
            &crate::host_connection_scope(),
            sqlite_config("source", Some(source_path.clone())),
        ))
        .unwrap();
        futures_executor::block_on(service.save(
            &crate::host_connection_scope(),
            sqlite_config("target", Some(target_path.clone())),
        ))
        .unwrap();
        let adapter = LiveAdapter::with_data_dir(repository, &dir);

        let host_runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("the host runtime starts");

        // The compare: the note column is missing on the target.
        let comparison = host_runtime
            .block_on(async {
                adapter
                    .compare_table("source", "orders", "target", "orders")
                    .await
            })
            .expect("the compare answers");
        assert!(
            comparison
                .missing_on_target
                .iter()
                .any(|column| column.name == "note"),
            "the missing column is found: {:?}",
            comparison.missing_on_target
        );

        // The sync: 60 rows land in the same-shape target table through the
        // read and execution use cases.
        let landed = host_runtime
            .block_on(async {
                let (runtime, _, _) = crate::backend::assemble_runtime(
                    Arc::new(host_registry()),
                    Arc::new(FileConnectionRepository::open(&store_path).unwrap()),
                    &dir,
                );
                adapter
                    .sync_table(&runtime, "source", "users", "target")
                    .await
            })
            .expect("the sync lands");
        assert_eq!(landed, 60, "every source row landed");

        // The target really has the rows.
        {
            let driver = crate::live::test_support::sqlite_driver();
            let value = target_path.clone();
            host_runtime.block_on(async move {
                let config = sqlite_config("target", Some(value.clone()));
                let handle = driver.connect(&config).await.expect("the target reopens");
                let result = driver
                    .query(&handle, "SELECT COUNT(*) FROM users")
                    .await
                    .expect("the count answers");
                let count = result
                    .rows
                    .first()
                    .and_then(|row| row.first())
                    .and_then(|cell| cell.as_ref())
                    .map(|cell| match cell {
                        Cell::Integer(value) => *value,
                        _ => 0,
                    })
                    .unwrap_or(0);
                assert_eq!(count, 60, "the target has the data");
            });
        }
    }

    #[test]
    fn a_saved_workflow_round_trips_and_survives_a_restart() {
        let dir = temp_dir("workflow-persist");
        let mut adapter = LiveAdapter::with_data_dir(
            Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap()),
            &dir,
        );
        // A fresh install lists no workflows.
        assert!(adapter.workflows().unwrap().is_empty());
        adapter
            .save_workflow("nightly etl", &["SELECT 1".into(), "SELECT 2".into()])
            .unwrap();
        let listed = adapter.workflows().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "nightly etl");
        assert_eq!(
            listed[0].steps,
            vec!["SELECT 1".to_owned(), "SELECT 2".to_owned()],
            "the UI's steps are the definition's query steps"
        );

        // A restart — a fresh adapter over the same data directory — still
        // lists it (the completion standard of N13).
        let mut adapter = LiveAdapter::with_data_dir(
            Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap()),
            &dir,
        );
        let listed = adapter.workflows().unwrap();
        assert_eq!(listed.len(), 1, "the workflow survived the restart");
        assert_eq!(
            listed[0].steps,
            vec!["SELECT 1".to_owned(), "SELECT 2".to_owned()]
        );

        // An edit replaces the stored steps; the list stays one workflow.
        adapter
            .save_workflow("nightly etl", &["SELECT 3".into()])
            .unwrap();
        let listed = adapter.workflows().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(
            listed[0].steps,
            vec!["SELECT 3".to_owned()],
            "the edit replaced the steps"
        );

        // The port's contract: an empty name is refused.
        assert!(adapter.save_workflow("   ", &[]).is_err());
    }

    #[test]
    fn dashboard_save_does_not_bind_an_unselected_catalog_fallback() {
        let catalog = ["sales".to_owned(), "inventory".to_owned()];
        assert!(!dashboard_save_namespace_is_verified(
            None,
            Some("sales"),
            &catalog
        ));
        assert!(!dashboard_save_namespace_is_verified(
            Some("deleted"),
            Some("sales"),
            &catalog
        ));
        assert!(!dashboard_save_namespace_is_verified(
            Some("invented"),
            Some("invented"),
            &catalog
        ));
        assert!(!dashboard_save_namespace_is_verified(None, None, &[]));
        assert!(dashboard_save_namespace_is_verified(
            Some("inventory"),
            Some("inventory"),
            &catalog
        ));
        assert!(dashboard_save_namespace_is_verified(
            None,
            Some("sales"),
            &catalog[..1]
        ));
    }

    #[test]
    fn stock_sql_add_saves_selected_recipe_without_executing_or_rewriting_neighbors() {
        use datazen_ui_api::native_dashboard_sql_add::{Error, Prepared, Request};
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("synthetic.db");
        create_sqlite_file(&database);
        let settings = dir.path().join("connections.json");
        save_connection(
            &settings,
            sqlite_config("synthetic", Some(database.to_string_lossy().into_owned())),
        );
        let mut adapter = LiveAdapter::with_data_dir(
            Arc::new(FileConnectionRepository::open(&settings).unwrap()),
            dir.path(),
        );
        let board = adapter.create_first_native_dashboard("My board").unwrap();
        assert!(adapter.prepare_native_dashboard_sql_add(&board.id).is_err());
        adapter.begin_job(AdapterJob::OpenConnection {
            generation: 1,
            id: "synthetic".into(),
        });
        poll_open(&mut adapter).unwrap();
        let req = |p: Prepared| Request {
            lease: p.lease,
            board_id: p.board_id,
            connection_id: p.connection_id,
            database: p.database_options.default.unwrap(),
            sql: "deliberately not executable!".into(),
            title: Some("Saved report".into()),
            view_mode: datazen_ui_api::dashboard_types::ViewMode::Table,
            chart_config: Some(datazen_ui_api::ChartConfig {
                show_grid: false,
                ..Default::default()
            }),
        };
        let path = dir.path().join("dashboards.json");
        let original = std::fs::read(&path).unwrap();
        let mut wrong = req(adapter.prepare_native_dashboard_sql_add(&board.id).unwrap());
        wrong.connection_id = "some-other-profile".into();
        assert_eq!(
            adapter.save_native_dashboard_sql_add(wrong),
            Err(Error::Stale)
        );
        assert_eq!(std::fs::read(&path).unwrap(), original);
        let old = req(adapter.prepare_native_dashboard_sql_add(&board.id).unwrap());
        let fresh = req(adapter.prepare_native_dashboard_sql_add(&board.id).unwrap());
        adapter.release_native_dashboard_sql_add(&old.lease);
        assert_eq!(
            adapter.save_native_dashboard_sql_add(old),
            Err(Error::Stale)
        );
        let id = adapter
            .save_native_dashboard_sql_add(fresh.clone())
            .unwrap();
        assert_eq!(
            adapter.save_native_dashboard_sql_add(fresh),
            Err(Error::Stale)
        );
        let get =
            || serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap();
        let first = get()["widgets"][0].clone();
        let next = req(adapter.prepare_native_dashboard_sql_add(&board.id).unwrap());
        assert_ne!(adapter.save_native_dashboard_sql_add(next).unwrap(), id);
        assert_eq!(get()["widgets"][0], first);
        let stored = dashboard_rules::get_dashboard(
            &crate::dashboards::host_scope(),
            adapter.dashboard_store.as_ref(),
            &board.id,
        )
        .unwrap();
        let first = &stored.widgets[0];
        assert_eq!(first.id, id);
        assert_eq!(first.title, "Saved report");
        assert_eq!(first.view_mode, ViewMode::Table);
        assert!(!first.chart_config.as_ref().unwrap().show_grid);
        let workflow = futures_executor::block_on(
            adapter
                .workflows
                .get(&crate::dashboards::host_scope(), &first.workflow_id),
        )
        .unwrap();
        assert_eq!(workflow.database.as_deref(), Some("main"));
        let encoded = serde_json::to_string(&workflow).unwrap();
        assert!(encoded.contains("deliberately not executable!"));
        let reopened = LiveAdapter::with_data_dir(
            Arc::new(FileConnectionRepository::open(&settings).unwrap()),
            dir.path(),
        );
        let readback = reopened
            .dashboard_store
            .read_native_dashboard(reopened.workflows.store(), &board.id)
            .unwrap()
            .unwrap();
        use datazen_ui_api::NativeDashboardWidgetSource;
        assert_eq!(
            readback.widgets[0].source,
            NativeDashboardWidgetSource::IdleSqlTable
        );
        assert_eq!(readback.widgets[0].captured_run_id, None);
        assert!(!dir.path().join("workflow-run-history.json").exists());
    }

    #[test]
    fn stock_sql_add_requires_a_catalog_choice_without_a_verified_default() {
        use datazen_ui_api::native_dashboard_sql_add::{Error, Request};
        let dir = tempfile::tempdir().unwrap();
        let mut adapter = opened_adapter(dir.path());
        let board = adapter
            .create_first_native_dashboard("Synthetic board")
            .unwrap();
        {
            let mut session = adapter.session.lock().unwrap();
            session.dashboard_save_database_verified = false;
            session.dashboard_databases.push("reporting".into());
        }
        let draft = adapter.prepare_native_dashboard_sql_add(&board.id).unwrap();
        assert_eq!(draft.database_options.names, ["main", "reporting"]);
        assert!(draft.database_options.default.is_none());
        let mut request = Request {
            lease: draft.lease,
            board_id: draft.board_id,
            connection_id: draft.connection_id,
            database: "not-in-catalog".into(),
            sql: "SELECT 'report', 7".into(),
            title: Some("Report".into()),
            view_mode: datazen_ui_api::dashboard_types::ViewMode::Chart,
            chart_config: None,
        };
        assert_eq!(
            adapter.save_native_dashboard_sql_add(request.clone()),
            Err(Error::InvalidInput)
        );
        request.database = "reporting".into();
        let id = adapter.save_native_dashboard_sql_add(request).unwrap();
        let readback = adapter.read_native_dashboard(&board.id).unwrap().unwrap();
        let widget = readback
            .widgets
            .iter()
            .find(|widget| widget.id == id)
            .unwrap();
        let definition = futures_executor::block_on(
            adapter
                .workflows
                .get(&crate::dashboards::host_scope(), &widget.workflow_id),
        )
        .unwrap();
        assert_eq!(definition.database.as_deref(), Some("reporting"));
        let session = adapter.session.lock().unwrap();
        assert_eq!(
            session.database.as_deref(),
            Some("main"),
            "saving leaves the active database alone"
        );
        let queued = QueuedSqlAdmission::ExactSql(QueuedSqlAdmission::snapshot(&session));
        let source = LegacyWidgetSource {
            queued: &queued,
            connection: definition.connection.as_deref(),
            database: definition.database.as_deref(),
            query_connection: None,
            query_database: None,
        };
        assert_eq!(
            source.target_database(&session).unwrap().as_deref(),
            Some("reporting")
        );
    }

    #[test]
    fn stock_sql_add_saves_and_refreshes_on_the_selected_board() {
        use datazen_ui_api::native_dashboard_sql_add::Request;
        let dir = tempfile::tempdir().unwrap();
        let mut adapter = opened_adapter(dir.path());
        let first = adapter
            .create_first_native_dashboard("First board")
            .unwrap();
        let scope = crate::dashboards::host_scope();
        let mut selected =
            dashboard_rules::get_dashboard(&scope, adapter.dashboard_store.as_ref(), &first.id)
                .unwrap();
        selected.id = uuid::Uuid::new_v4().to_string();
        selected.name = "Selected board".into();
        let selected_id = selected.id.clone();
        dashboard_rules::save_dashboard(&scope, adapter.dashboard_store.as_ref(), selected)
            .unwrap();

        let draft = adapter
            .prepare_native_dashboard_sql_add(&selected_id)
            .unwrap();
        let id = adapter
            .save_native_dashboard_sql_add(Request {
                lease: draft.lease,
                board_id: draft.board_id,
                connection_id: draft.connection_id,
                database: draft.database_options.default.unwrap(),
                sql: "SELECT 'selected', 19".into(),
                title: Some("Selected report".into()),
                view_mode: datazen_ui_api::dashboard_types::ViewMode::Chart,
                chart_config: None,
            })
            .unwrap();
        assert!(adapter
            .read_native_dashboard(&first.id)
            .unwrap()
            .unwrap()
            .widgets
            .is_empty());
        let board = adapter
            .read_native_dashboard(&selected_id)
            .unwrap()
            .unwrap();
        let [widget] = board.widgets.as_slice() else {
            panic!("expected the one saved report");
        };
        let native_id = crate::dashboards::widget_ui_id(&id);
        assert_eq!(
            widget.source,
            datazen_ui_api::NativeDashboardWidgetSource::LegacyDefaultChart { native_id }
        );
        assert!(adapter.begin_job(AdapterJob::WidgetBars {
            generation: 2,
            id: native_id
        }));
        assert_eq!(
            poll_bars(&mut adapter, native_id).unwrap(),
            [("selected".into(), 19)]
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn stock_sql_add_final_publish_failure_keeps_old_board_and_does_not_retry_hidden_recipe() {
        use datazen_ui_api::native_dashboard_sql_add::{Error, Request};
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("synthetic.db");
        create_sqlite_file(&database);
        let settings = dir.path().join("connections.json");
        save_connection(
            &settings,
            sqlite_config("synthetic", Some(database.to_string_lossy().into_owned())),
        );
        let mut adapter = LiveAdapter::with_data_dir(
            Arc::new(FileConnectionRepository::open(&settings).unwrap()),
            dir.path(),
        );
        let board = adapter.create_first_native_dashboard("Synthetic").unwrap();
        adapter.begin_job(AdapterJob::OpenConnection {
            generation: 1,
            id: "synthetic".into(),
        });
        poll_open(&mut adapter).unwrap();
        let p = adapter.prepare_native_dashboard_sql_add(&board.id).unwrap();
        let req = Request {
            lease: p.lease,
            board_id: p.board_id,
            connection_id: p.connection_id,
            database: p.database_options.default.unwrap(),
            sql: "not executed".into(),
            title: None,
            view_mode: datazen_ui_api::dashboard_types::ViewMode::Table,
            chart_config: None,
        };
        let dashboard = dir.path().join("dashboards.json");
        let before = std::fs::read(&dashboard).unwrap();
        let workflow = dir.path().join("workflows.json");
        let records_before = std::fs::read(&workflow)
            .map(|b| serde_json::from_slice::<Vec<serde_json::Value>>(&b).unwrap())
            .unwrap_or_default();
        // The board writer is busy after the domain has written the hidden recipe.
        // Only the synthetic test takes the same local lock as the real board writer.
        let gate = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(dir.path().join(".datazen-dashboard-writer-v1.lock"))
            .unwrap();
        gate.try_lock().unwrap();
        assert_eq!(
            adapter.save_native_dashboard_sql_add(req.clone()),
            Err(Error::PersistFailed)
        );
        assert_eq!(std::fs::read(&dashboard).unwrap(), before);
        let recipes = std::fs::read(&workflow).unwrap();
        let records: Vec<serde_json::Value> = serde_json::from_slice(&recipes).unwrap();
        assert_eq!(records.len(), records_before.len() + 1);
        assert!(records.last().unwrap()["id"]
            .as_str()
            .unwrap()
            .starts_with("dash-wf-"));
        drop(gate);
        assert_eq!(
            adapter.save_native_dashboard_sql_add(req),
            Err(Error::Stale)
        );
        assert_eq!(std::fs::read(&workflow).unwrap(), recipes);
        assert_eq!(std::fs::read(&dashboard).unwrap(), before);
    }

    #[test]
    fn a_widget_survives_a_restart_and_its_bars_read_the_live_database() {
        let dir = temp_dir("widget-persist");
        let database = dir.join("live.db");
        create_sqlite_file(&database);
        let store_path = dir.join("connections.json");
        save_connection(
            &store_path,
            sqlite_config("live", Some(database.to_string_lossy().into_owned())),
        );

        let mut adapter = LiveAdapter::with_data_dir(
            Arc::new(FileConnectionRepository::open(&store_path).unwrap()),
            &dir,
        );
        adapter.begin_job(AdapterJob::OpenConnection {
            generation: 1,
            id: "live".into(),
        });
        poll_open(&mut adapter).expect("the session opens");

        // A fresh install answers no widgets; the port's title contract
        // holds on the host path too.
        assert!(adapter.dashboard_widgets().unwrap().is_empty());
        assert!(adapter.save_dashboard_widget("  ", "SELECT 1").is_err());

        let id = adapter
            .save_dashboard_widget(
                "First four",
                "SELECT name, id FROM users ORDER BY id LIMIT 4",
            )
            .unwrap();
        let widgets = adapter.dashboard_widgets().unwrap();
        assert_eq!(widgets.len(), 1);
        assert_eq!(
            widgets[0].id, id,
            "the saved widget lists under the returned id"
        );
        assert_eq!(widgets[0].title, "First four");
        assert_eq!(widgets[0].kind, "bar");

        // The bars are the live query's rows: the first column is the
        // label, the second the value — through the bars job (E2); the
        // synchronous path stays closed for good.
        assert!(
            adapter.widget_bars(id).is_err(),
            "the sync bars path refuses (E2)"
        );
        assert!(adapter.begin_job(AdapterJob::WidgetBars { generation: 2, id }));
        let bars = poll_bars(&mut adapter, id).unwrap();
        assert_eq!(
            bars,
            vec![
                ("user-00".to_owned(), 0),
                ("user-01".to_owned(), 1),
                ("user-02".to_owned(), 2),
                ("user-03".to_owned(), 3),
            ],
            "the chart reads the live database"
        );

        // A restart keeps the widget and its chart answers again.
        let mut adapter = LiveAdapter::with_data_dir(
            Arc::new(FileConnectionRepository::open(&store_path).unwrap()),
            &dir,
        );
        adapter.begin_job(AdapterJob::OpenConnection {
            generation: 1,
            id: "live".into(),
        });
        poll_open(&mut adapter).expect("the session opens again");
        let widgets = adapter.dashboard_widgets().unwrap();
        assert_eq!(widgets.len(), 1, "the widget survived the restart");
        let scope = crate::dashboards::host_scope();
        let board = dashboard_rules::get_dashboard(
            &scope,
            adapter.dashboard_store.as_ref(),
            crate::dashboards::DEFAULT_DASHBOARD_ID,
        )
        .unwrap();
        let saved = futures_executor::block_on(
            adapter.workflows.get(&scope, &board.widgets[0].workflow_id),
        )
        .unwrap();
        assert_eq!(saved.connection.as_deref(), Some("live"));
        assert_eq!(
            saved.database.as_deref(),
            Some("main"),
            "the actual singleton SQLite catalog namespace survives restart"
        );
        assert_eq!(widgets[0].title, "First four");
        assert!(adapter.begin_job(AdapterJob::WidgetBars {
            generation: 2,
            id: widgets[0].id
        }));
        let bars = poll_bars(&mut adapter, widgets[0].id).unwrap();
        assert_eq!(bars.len(), 4, "the chart answers after the restart");
        assert_eq!(
            bars.first().map(|(label, _)| label.clone()),
            Some("user-00".into())
        );
    }

    #[test]
    fn a_workflow_runs_its_steps_through_the_live_session() {
        let dir = temp_dir("workflow-run");
        let database = dir.join("live.db");
        create_sqlite_file(&database);
        let store_path = dir.join("connections.json");
        save_connection(
            &store_path,
            sqlite_config("live", Some(database.to_string_lossy().into_owned())),
        );
        let mut adapter = LiveAdapter::with_data_dir(
            Arc::new(FileConnectionRepository::open(&store_path).unwrap()),
            &dir,
        );
        adapter.begin_job(AdapterJob::OpenConnection {
            generation: 1,
            id: "live".into(),
        });
        poll_open(&mut adapter).expect("the session opens");

        adapter
            .save_workflow(
                "counts",
                &[
                    "SELECT count(*) FROM users".into(),
                    "SELECT no_such_column FROM users".into(),
                ],
            )
            .unwrap();
        let results = adapter.run_workflow("counts").unwrap();
        assert_eq!(results.len(), 2, "every step reports");
        assert!(results[0].ok, "the count ran: {}", results[0].summary);
        assert!(
            results[0].summary.contains("1 rows"),
            "count answers one row: {}",
            results[0].summary
        );
        assert!(!results[1].ok, "the broken statement failed");
        assert!(
            !results[1].summary.is_empty(),
            "the failure carries a sentence"
        );

        // The port's contract: an unknown workflow is an error.
        assert!(adapter.run_workflow("no-such").is_err());
    }
}

/// Test-only helpers shared with the backend module's tests.
#[cfg(test)]
pub(crate) mod test_support {
    /// The sqlite driver, resolved through the host's static registry.
    pub(crate) fn sqlite_driver() -> std::sync::Arc<dyn datazen_driver_api::DatabaseDriver> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("the helper runtime starts");
        runtime.block_on(async {
            super::host_registry()
                .get(&"sqlite".into())
                .await
                .expect("the sqlite driver is linked into the host")
        })
    }
}

#[path = "live/bound_structure.rs"]
mod bound_structure;
mod column_change;
mod column_stats;
mod create_table;
#[path = "live/index_change.rs"]
mod index_change;

#[path = "live/shortcut_reset.rs"]
mod shortcut_reset;
