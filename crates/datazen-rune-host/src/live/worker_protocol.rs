//! Private FIFO job and response contracts between the live adapter and its worker.
use super::*;

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
pub(super) enum NativeWorkflowWidgetJob {
    Interactive {
        operation: workflow_widget_ui::Operation,
        ticket: workflow_widget_ui::Ticket,
        reply: tokio::sync::oneshot::Sender<workflow_widget_ui::Outcome>,
    },
    Check(tokio::sync::oneshot::Sender<bool>),
    Run(tokio::sync::oneshot::Sender<Option<uuid::Uuid>>),
}

/// A job on the worker's channel, with the generation the UI expects back.
pub(super) enum HostJob {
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
        bound: Option<datazen_ui_api::NativeStructureTarget>,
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
        scope: Option<datazen_ui_api::NativeWorkflowRunScope>,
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
    ReviewIndex {
        session: QueuedSqlAdmission,
        target: datazen_ui_api::NativeStructureTarget,
        revision: u64,
        change: Option<datazen_ui_api::NativeIndexChange>,
        reply: std::sync::mpsc::Sender<Result<datazen_ui_api::NativeIndexReview, String>>,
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
        generation: u32,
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
pub(super) type StructureFkSidecar = (
    datazen_ui_api::NativeForeignKeyActionsRequest,
    Vec<datazen_ui_api::NativeForeignKeyActions>,
);

/// A finished job on the answer channel.
pub(super) enum HostAnswer {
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
