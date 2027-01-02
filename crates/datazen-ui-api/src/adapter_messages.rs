//! Jobs and deliveries crossing the asynchronous desktop port.
use super::*;

/// Dashboard read failure actions: a stale current card requires refresh,
/// while any unavailable or unauthorized result cannot be presented.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DashboardReadFailure {
    Changed,
    Unavailable,
}

/// Routes image export completion to its originating surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeChartExportOwner {
    Query(u32),
    Workflow(u64),
}

/// The catalog target and exact SQL attachment observed by a mounted workflow.
#[derive(Clone, PartialEq, Eq)]
pub struct NativeWorkflowRunScope {
    pub target: NativeQueryDatabase,
    pub session_generation: u32,
}

impl std::fmt::Debug for NativeWorkflowRunScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeWorkflowRunScope")
            .field("session_generation", &self.session_generation)
            .finish_non_exhaustive()
    }
}

/// One unit of host work that can take real time — a live driver IO. The job
/// twin of the adapter's synchronous methods, plus query execution: each job
/// carries the generation of the request it answers, and the UI drops
/// deliveries whose generation the state has moved past (plan invariant 3).
#[derive(Clone, Debug, PartialEq)]
pub enum AdapterJob {
    /// Connect/disconnect a saved external MCP server or refresh the live inventory.
    NativeMcpClient {
        epoch: u64,
        action: NativeMcpClientAction,
    },
    RunNativeLegacyDashboardReport(native_legacy_dashboard_report::RunRequest),
    /// Fresh metadata for the accepted table page. No row SQL is executed.
    PreviewTableRead {
        epoch: u64,
        table: String,
        bound: Option<NativeStructureTarget>,
        page: u32,
        page_size: u32,
        sort: Option<ColumnSort>,
        filter: Option<ColumnFilter>,
        structured: Vec<filter_types::FilterCondition>,
        raw_preview: Option<String>,
    },
    NativePrompts {
        epoch: u64,
        request: native_prompts::NativePromptRequest,
    },
    ReadFileSchemaCatalog {
        epoch: u32,
        side: native_transfer::TransferSide,
        choice: native_transfer::TransferChoice,
        expected_file: Option<String>,
    },
    ReadNamedFileTransferTable {
        epoch: u32,
        side: native_transfer::TransferSide,
        choice: native_transfer::TransferChoice,
        expected_identity: String,
    },
    ReadNativeTransfer {
        epoch: u32,
        side: native_transfer::TransferSide,
        choice: native_transfer::TransferChoice,
        allow_sql: bool,
    },
    ReadNativeMigrationHistory {
        epoch: u64,
        operation: native_transfer::MigrationOperation,
    },
    RecoverNativeSyncHistory {
        epoch: u64,
        run: native_transfer::NativeMigrationHistoryRow,
    },
    ReviewNativeTransfer {
        epoch: u32,
        request: native_transfer::NativeTransferRequest,
    },
    ReviewNativeCsv {
        epoch: u32,
        choice: native_csv_import::CsvImportChoice,
    },
    AppendNativeCsv {
        epoch: u32,
        review: native_csv_import::CsvImportReview,
        write: Option<native_csv_import::ImportWrite>,
    },
    NativeDataSync {
        epoch: u64,
        request: native_data_sync::Request,
    },
    ReadNativeDataSyncJobs,
    PreviewNativeSync {
        epoch: u32,
        request: native_transfer::FileReadComparison,
    },
    SaveNativeSchemaConfig {
        epoch: u64,
        endpoints: native_schema_deploy::SchemaEndpoints,
        config: native_schema_config::Config,
        destination: std::path::PathBuf,
    },
    ReadNativeSchemaObjects {
        epoch: u64,
        endpoints: native_schema_deploy::SchemaEndpoints,
    },
    CompareNativeUnifiedSchemaTable {
        epoch: u32,
        endpoints: native_schema_deploy::SchemaEndpoints,
        source_table: String,
        target_table: String,
        target_exists: bool,
    },
    PrepareNativeUnifiedSchemaPlan {
        epoch: u32,
        request: native_schema_deploy::UnifiedPlanRequest,
    },
    DeployNativeUnifiedSchemaPlan {
        epoch: u32,
        request: native_schema_deploy::UnifiedDeployRequest,
    },
    PrepareNativeSchemaPlan {
        epoch: u32,
        request: native_schema_deploy::PlanRequest,
    },
    DeployNativeSchemaPlan {
        epoch: u32,
        request: native_schema_deploy::DeployRequest,
    },
    CompareNativeSchema {
        epoch: u32,
        request: native_transfer::FileReadComparison,
    },
    RunNativeTransfer {
        epoch: u32,
        request: native_transfer::NativeTransferRequest,
    },
    NativeDatabaseTransfer {
        epoch: u32,
        request: native_database_transfer::Request,
    },
    ReviewNativeTransferSqlFile {
        epoch: u32,
        request: native_transfer::NativeSqlFileTransferRequest,
    },
    RunNativeTransferSqlFile {
        epoch: u32,
        request: native_transfer::NativeSqlFileTransferRequest,
    },
    NativeMigrationProfiles {
        epoch: u64,
        kind: native_migration_profiles::Kind,
        request: native_migration_profiles::Request,
    },
    ReadKv(native_kv::KvRead),
    CloseKv {
        connection_id: String,
        session_generation: u32,
    },
    /// Open a connection in the host and read its catalog (N3): the live
    /// driver's databases, schemas and tables. The memory port's instant
    /// connect stays the declined path.
    OpenConnection {
        generation: u32,
        id: String,
    },
    /// Re-read the active SQL catalog without replacing its live session.
    /// The request identity scopes the result to the editor that requested it.
    RefreshQueryCompletion {
        serial: u64,
        connection_id: String,
    },
    /// Scan the live session's tables for a value (T4): one job for the
    /// whole scan, one hit per (table, column) with rows matching.
    ValueSearch {
        generation: u32,
        value: String,
        mode: String,
    },
    /// Read one page of a table, the job twin of `read_table_page`.
    ReadTable {
        generation: u32,
        table: String,
        page: u32,
        page_size: u32,
        sort: Option<ColumnSort>,
        filter: Option<ColumnFilter>,
        structured: Vec<filter_types::FilterCondition>,
    },
    /// Observe or control the persistent table-data transaction session.
    TableTransaction {
        generation: u32,
        table: String,
        operation: native_table_transaction::Operation,
    },
    /// Read one table's structure, four reads in one job (E1): the DDL,
    /// the columns, the indexes and the foreign keys, over the live
    /// session — the structure views render the cached answer only.
    ReadBoundTable {
        generation: u32,
        target: NativeStructureTarget,
        page: u32,
        page_size: u32,
        sort: Option<ColumnSort>,
        filter: Option<ColumnFilter>,
        structured: Vec<FilterCondition>,
        value_search: Option<native_navigator_objects::ValuePredicate>,
    },
    ReadBoundStructure {
        generation: u32,
        target: NativeStructureTarget,
    },
    ReadQueryCompletionColumns {
        serial: u64,
        target: NativeStructureTarget,
    },
    ReadColumnStats {
        revision: u64,
        target: NativeStructureTarget,
        column: String,
    },
    ReadStructure {
        generation: u32,
        table: String,
    },
    /// Refresh the exact retained query chart from its saved read recipe.
    RefreshNativeDashboardQuery(NativeDashboardQueryRefresh),
    /// Run a saved SQL report against its persisted database, independently of the navigator.
    RefreshNativeDashboardSql {
        generation: u32,
        id: u64,
    },
    /// Read one widget's chart bars (E2): the widget's query runs as a job
    /// over the live session — the bar chart renders the cached answer
    /// only, never a live query on the frame loop.
    WidgetBars {
        generation: u32,
        id: u64,
    },
    /// Read one table's inbound references (E3): the scan that walks the
    /// catalog for the tables referencing it — the job twin of
    /// `table_inbound_references`.
    InboundRefs {
        generation: u32,
        table: String,
    },
    /// Apply one batch of cell edits, the job twin of `commit_cells`. The
    /// rows are the page's, addressed by the table's primary key.
    CommitCells {
        generation: u32,
        batch: CellEditBatch,
    },
    /// Read-only preview of existing-row edits using live catalog metadata.
    PreviewCells {
        nonce: u32,
        generation: u32,
        batch: CellEditBatch,
    },
    /// Explicit confirmation: the host rebuilds and rechecks the reviewed plan.
    CommitReviewedCells {
        generation: u32,
        batch: CellEditBatch,
        review: CellEditReview,
    },
    /// Run one workflow through the host's engine (T8): the real executor
    /// over the live session, every step kind it supports.
    RunWorkflow {
        generation: u32,
        name: String,
        variables: std::collections::BTreeMap<String, serde_json::Value>,
    },
    /// Real native Workflow run targeting only the authoritative saved ID.
    RunNativeWorkflowById {
        generation: u32,
        workflow_id: String,
        /// Compact runs are bound to the sidebar's current live attachment.
        scope: Option<NativeWorkflowRunScope>,
        variables: std::collections::BTreeMap<String, serde_json::Value>,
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
    /// Save only the already-loaded rows, never rerun the Workflow.
    SaveWorkflowCsv {
        export_id: u64,
        table: WorkflowCsvTable,
        destination: std::path::PathBuf,
    },
    CommitNativeQueryEdits(NativeQueryEdits),
    ReleaseNativeQueryResult {
        execution_id: String,
    },
    ProbeNativeTunnel {
        epoch: u64,
        ticket: String,
        host: String,
        port: u16,
    },
    SaveNativeChart {
        owner: NativeChartExportOwner,
        png: bool,
        svg: String,
        destination: std::path::PathBuf,
    },
    SavePublishedQueryArtifact {
        partial_confirmed: bool,
        result_id: u32,
        artifact_id: String,
        destination: std::path::PathBuf,
    },
    SaveNativeQueryExport {
        result_id: u32,
        request: NativeQueryExportRequest,
        destination: std::path::PathBuf,
    },
    /// Load the newest persisted query history for one open connection.
    ReadQueryHistory {
        generation: u32,
        connection_id: String,
    },
    /// Search retained history for the exact active SQL connection's toolbar.
    SearchToolbarQueryHistory {
        generation: u32,
        request: ToolbarQueryHistorySearchRequest,
    },
    /// Read Favorites for one exact connected SQL toolbar owner.
    ReadToolbarFavorites {
        generation: u64,
        owner: ToolbarFavoritesOwner,
    },
    ReviewToolbarHistoryClear {
        owner: toolbar_query_history_clear::ToolbarHistoryClearOwner,
        scope: toolbar_query_history_clear::ToolbarHistoryClearRequestedScope,
    },
    ConfirmToolbarHistoryClear {
        owner: toolbar_query_history_clear::ToolbarHistoryClearOwner,
        ticket: toolbar_query_history_clear::ToolbarHistoryClearTicket,
    },
    CancelToolbarHistoryClear {
        owner: toolbar_query_history_clear::ToolbarHistoryClearOwner,
        ticket: Option<toolbar_query_history_clear::ToolbarHistoryClearTicket>,
    },
    /// Read saved history without opening/using a database session.
    ReadGlobalQueryHistory {
        epoch: GlobalQueryHistoryEpoch,
        request: GlobalQueryHistoryRequest,
    },
    /// Run one SQL statement, the job twin of the workspace's `execute`.
    RunQuery {
        generation: u32,
        sql: String,
    },
}

/// End-to-end execution time and, for a non-tabular DML command, the server's
/// authoritative affected-row total. A missing total is not zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueryExecutionStats {
    pub affected_rows: Option<u64>,
    pub elapsed_ms: u64,
    /// Configured display cap, only when a real extra row proved truncation.
    pub truncated_to: Option<u32>,
    /// True only when the complete native result can be charted without
    /// coercing nonnumeric data or changing its magnitudes.
    pub native_chart_ready: bool,
}

/// Native host evidence for a specific, owned editor terminal failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeQueryBlockReason {
    ReadOnly {
        editor_tab: u32,
        target: NativeQueryDatabase,
        attachment: native_navigator_objects::Attachment,
    },
}

/// A completed job's answer. The generation is the requesting job's; the UI
/// matches it against the live one before writing any state.
#[derive(Clone, Debug, PartialEq)]
pub enum AdapterDelivery {
    NativeMcpClient {
        epoch: u64,
        action: NativeMcpClientAction,
        result: Result<NativeMcpClientSnapshot, String>,
    },
    NativeDashboardScheduleUpdated,
    /// The asynchronous adapter already applied a current language receipt.
    /// Wake the shell without a second copy of the committed preference.
    LanguagePreferenceUpdated,
    NativeDashboardNotification {
        title: String,
        body: String,
    },

    ConnectionsListed(Result<Vec<ConnectionProfile>, String>),
    DashboardInventory {
        generation: u64,
        result: Result<Vec<dashboard_types::Dashboard>, DashboardReadFailure>,
    },
    DashboardSnapshot {
        generation: u64,
        result: Result<dashboard_types::Dashboard, DashboardReadFailure>,
    },
    DashboardRunIndex {
        generation: u64,
        result: Result<Vec<dashboard_types::RunIndexEntry>, DashboardReadFailure>,
    },
    DashboardRecordedRun {
        generation: u64,
        result: Result<dashboard_types::WidgetRun, DashboardReadFailure>,
    },
    WorkflowInventory {
        generation: u64,
        result: Result<Vec<WorkflowListItem>, String>,
    },
    WorkflowHistory {
        generation: u64,
        result: Result<Vec<WorkflowRunListItem>, String>,
    },
    WorkflowReport {
        generation: u64,
        result: Result<std::sync::Arc<WorkflowExecutionResult>, String>,
    },
    NativeLegacyDashboardReportRan {
        request: native_legacy_dashboard_report::RunRequest,
        result: Result<
            Vec<native_legacy_dashboard_report::ReportRow>,
            native_legacy_dashboard_report::RunError,
        >,
    },
    TableReadPreview {
        epoch: u64,
        result: Result<NativeAppliedTablePlan, String>,
    },
    NativePrompts {
        epoch: u64,
        result: Result<native_prompts::NativePromptView, String>,
    },
    FileSchemaCatalogRead {
        epoch: u32,
        side: native_transfer::TransferSide,
        result: Result<native_transfer::TransferCatalog, native_transfer::FileSchemaCatalogFailure>,
    },
    NativeTransferRead {
        epoch: u32,
        side: native_transfer::TransferSide,
        result: Result<native_transfer::TransferCatalog, String>,
    },
    NativeTransferReviewed {
        epoch: u32,
        result: Result<native_transfer::NativeTransferReview, String>,
    },
    NativeMigrationHistoryRead {
        epoch: u64,
        operation: native_transfer::MigrationOperation,
        result: Result<Vec<native_transfer::NativeMigrationHistoryRow>, String>,
    },
    NativeSyncHistoryRecovered {
        epoch: u64,
        result: Result<
            native_transfer::NativeSyncHistoryRecovery,
            native_transfer::NativeSyncHistoryError,
        >,
    },
    NativeTransferFinished {
        epoch: u32,
        result: Result<u64, String>,
    },
    NativeDatabaseTransfer {
        epoch: u32,
        result: Result<native_database_transfer::Reply, String>,
    },
    NativeTransferSqlFileReviewed {
        epoch: u32,
        result: Result<native_transfer::NativeSqlFileReview, String>,
    },
    NativeTransferSqlFileFinished {
        epoch: u32,
        result: Result<u64, String>,
    },
    NativeMigrationProfiles {
        epoch: u64,
        kind: native_migration_profiles::Kind,
        result: Result<native_migration_profiles::Reply, native_migration_profiles::Error>,
    },
    NativeCsvReviewed {
        epoch: u32,
        result: Result<native_csv_import::CsvImportReview, String>,
    },
    NativeCsvAppended {
        epoch: u32,
        result: Result<ImportRunResult, String>,
    },
    NativeDataSync {
        epoch: u64,
        result: Result<native_data_sync::Response, String>,
    },
    NativeDataSyncJobsRead(Result<Vec<native_data_sync::ApplyJobReceipt>, String>),
    NativeDataSyncJobProgress {
        epoch: u64,
        job: native_data_sync::ApplyJobReceipt,
    },
    NativeDataSyncExplained {
        epoch: u64,
        result: Result<String, native_data_sync_explain::Error>,
    },
    NativeSyncPreviewed {
        epoch: u32,
        result: Result<native_transfer::NativeSyncPreview, String>,
    },
    NativeSchemaConfigSaved {
        epoch: u64,
        result: Result<(), String>,
    },
    NativeSchemaObjectsRead {
        epoch: u64,
        result: Result<
            (
                native_schema_deploy::ObjectCatalog,
                native_schema_deploy::ObjectCatalog,
            ),
            String,
        >,
    },
    NativeSchemaPlanPrepared {
        epoch: u32,
        result: Result<native_schema_deploy::ReviewedPlan, String>,
    },
    NativeSchemaPlanDeployed {
        epoch: u32,
        result: Result<native_schema_deploy::DeployResult, String>,
    },
    NativeSchemaCompared {
        epoch: u32,
        result: Result<native_transfer::NativeSchemaDiff, String>,
    },
    ConnectionDriverCatalogUpdated {
        epoch: u64,
    },
    ConnectionSaved {
        request_id: u64,
        result: Result<(), String>,
    },
    ConnectionSaveUnconfirmed { request_id: u64 },
    ConnectionRenameLoaded {
        request_id: u64,
        id: String,
        result: Result<(String, String), String>,
    },
    ConnectionRenamed {
        request_id: u64,
        id: String,
        name: String,
        result: Result<(), String>,
    },
    ConnectionProbed {
        request_id: u64,
        result: Result<(), ConnectionProbeError>,
    },
    KvProbed {
        epoch: u64,
        result: Result<(), native_kv::KvProbeError>,
    },
    KvRead {
        request: native_kv::KvRead,
        result: Result<native_kv::KvReply, String>,
    },
    /// An open job's catalog (or its failure sentence). The connection id
    /// rides along so the UI can name the live session — the refresh path
    /// re-opens it.
    ConnectionOpened {
        generation: u32,
        id: String,
        catalog: Result<Catalog, String>,
    },
    /// A catalog whose named deferred databases are not yet known to be empty.
    /// Keep the initial snapshot and its coverage in the same open receipt.
    ConnectionOpenedDeferred {
        generation: u32,
        id: String,
        catalog: Catalog,
        unloaded_databases: Vec<String>,
    },
    /// One deferred database's catalog bound to the open workspace generation.
    DatabaseCatalogLoaded {
        connection: String,
        generation: u32,
        database: String,
        result: Result<DatabaseNode, String>,
    },
    /// Catalog refreshed over the existing SQL handle for the query editor.
    QueryCompletionRefreshed {
        serial: u64,
        connection_id: String,
        result: Result<Catalog, String>,
    },
    /// A value search's hits (or its failure sentence) (T4).
    ValueSearched {
        generation: u32,
        hits: Result<Vec<ValueSearchHit>, String>,
    },
    /// A read job's page (or its failure sentence).
    TablePage {
        generation: u32,
        page: Result<TablePage, String>,
    },
    /// The native desktop read job's page and actual count evidence.
    NativeTablePage {
        generation: u32,
        page: Result<NativeTablePage, String>,
    },
    /// Transaction state or completion for the selected table panel.
    NativeTableTransaction {
        generation: u32,
        snapshot: native_table_transaction::Snapshot,
    },
    NativeTableTimeDisplay {
        generation: u32,
        page: Result<NativeTablePage, String>,
        proof: Option<native_table_time_display::Delivery>,
    },
    /// The owning worker resolved the exact scoped acknowledgment. Success
    /// makes this receipt available to the new owner without clobbering the
    /// preceding raw receipt in case a racing UI route has retired the scope.
    NativeTableTimeDisplayCommitted {
        ack: native_table_time_display::Ack,
        committed: bool,
    },
    /// A structure job's four-part answer (or its failure sentence) (E1).
    /// The table rides along: the cache is per table, and a delivery for a
    /// table whose entry moved to a newer generation is dropped.
    BoundTable {
        generation: u32,
        target: NativeStructureTarget,
        result: Result<NativeTablePage, String>,
    },
    BoundStructure {
        generation: u32,
        target: NativeStructureTarget,
        result: Result<TableStructure, String>,
    },
    QueryCompletionColumns {
        serial: u64,
        target: NativeStructureTarget,
        result: Result<Vec<String>, String>,
    },
    ColumnStats {
        revision: u64,
        result: Result<native_column_stats::NativeColumnStats, String>,
    },
    StructureRead {
        generation: u32,
        table: String,
        structure: Result<TableStructure, String>,
    },
    NativeDashboardQueryRefreshed {
        request: NativeDashboardQueryRefresh,
        result: Result<(), NativeDashboardCaptureError>,
    },
    /// A widget's chart bars (or its failure sentence) (E2). The widget id
    /// rides along: the cache is per widget, and a delivery for an entry
    /// that moved to a newer generation is dropped.
    WidgetBarsRead {
        generation: u32,
        id: u64,
        bars: Result<Vec<(String, u32)>, String>,
    },
    /// An inbound-refs job's list (or its failure sentence) (E3). The table
    /// rides along: the answer describes the loaded table or it drops.
    InboundRefsRead {
        generation: u32,
        table: String,
        refs: Result<Vec<InboundRef>, String>,
    },
    /// A commit job's landed edit count (or its failure sentence).
    CommitCount {
        generation: u32,
        count: Result<u32, String>,
    },
    CellPreviewRead {
        nonce: u32,
        result: Result<CellEditPreview, String>,
    },
    QueryHistoryRead {
        generation: u32,
        result: Result<QueryHistorySnapshot, String>,
    },
    ToolbarQueryHistorySearched {
        generation: u32,
        result: Result<ToolbarQueryHistorySearchPage, ToolbarQueryHistorySearchError>,
    },
    ToolbarFavoritesRead {
        generation: u64,
        result: Result<ToolbarFavoritesSnapshot, ToolbarFavoritesError>,
    },
    ToolbarHistoryClear {
        epoch: u64,
        result: Result<
            toolbar_query_history_clear::ToolbarHistoryClearOutcome,
            toolbar_query_history_clear::ToolbarHistoryClearError,
        >,
    },
    GlobalQueryHistoryRead {
        epoch: GlobalQueryHistoryEpoch,
        result: Result<GlobalQueryHistoryPage, String>,
    },
    /// A query job's result page (or its failure sentence).
    /// The submitted execution was observed in a terminal runtime state.
    QueryTerminal {
        generation: u32,
    },
    /// The runtime did not accept a cancellation for this execution.
    QueryStopRejected {
        generation: u32,
    },
    QueryPage {
        generation: u32,
        page: Result<NativeQueryPage, String>,
        execution_stats: Option<QueryExecutionStats>,
        artifact: Option<NativeQueryArtifact>,
        published: Option<NativePublishedQueryResults>,
        native_block_reason: Option<NativeQueryBlockReason>,
    },
    HistoryRowDeleted {
        request: u64,
        result: Result<u64, String>,
    },
    HistorySqlSaved {
        export_id: u64,
        result: Result<(), String>,
    },
    WorkflowCsvSaved {
        export_id: u64,
        result: Result<(), String>,
    },
    NativeQueryEditsCommitted {
        result_id: u32,
        outcome: NativeQueryEditsOutcome,
    },
    NativeChartSaved {
        owner: NativeChartExportOwner,
        result: Result<(), String>,
    },
    NativeTunnelProbeFinished {
        epoch: u64,
        result: Result<u64, NativeTunnelProbeError>,
    },
    PublishedQueryArtifactSaved {
        result_id: u32,
        result: Result<(String, u64), String>,
    },
    NativeQueryExportSaved {
        result_id: u32,
        result: Result<(), String>,
    },
    QueryExplained {
        generation: u32,
        result: Result<ExplainResult, String>,
    },
    /// Ordered result pages from one explicitly submitted SELECT script.
    QueryScriptPages {
        generation: u32,
        pages: Result<Vec<NativeQueryScriptPage>, String>,
    },
    /// A workflow run's step report (or its failure sentence) (T8).
    WorkflowRun {
        generation: u32,
        results: Result<Vec<WorkflowStepResult>, String>,
    },
    /// Rich report delivered by the real native host, not by the lite fallback.
    NativeWorkflowRun {
        generation: u32,
        results: Result<NativeWorkflowRun, String>,
    },
}
