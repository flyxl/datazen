use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DashboardReadFailure {
    Changed,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeChartExportOwner {
    Query(u32),
    Workflow(u64),
}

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

#[derive(Clone, Debug, PartialEq)]
pub enum AdapterJob {
    NativeMcpClient {
        epoch: u64,
        action: NativeMcpClientAction,
    },
    RunNativeLegacyDashboardReport(native_legacy_dashboard_report::RunRequest),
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
    OpenConnection {
        generation: u32,
        id: String,
    },
    RefreshQueryCompletion {
        serial: u64,
        connection_id: String,
    },
    ValueSearch {
        generation: u32,
        value: String,
        mode: String,
    },
    ReadTable {
        generation: u32,
        table: String,
        page: u32,
        page_size: u32,
        sort: Option<ColumnSort>,
        filter: Option<ColumnFilter>,
        structured: Vec<filter_types::FilterCondition>,
    },
    TableTransaction {
        generation: u32,
        table: String,
        operation: native_table_transaction::Operation,
    },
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
    RefreshNativeDashboardQuery(NativeDashboardQueryRefresh),
    RefreshNativeDashboardSql {
        generation: u32,
        id: u64,
    },
    WidgetBars {
        generation: u32,
        id: u64,
    },
    InboundRefs {
        generation: u32,
        table: String,
    },
    CommitCells {
        generation: u32,
        batch: CellEditBatch,
    },
    PreviewCells {
        nonce: u32,
        generation: u32,
        batch: CellEditBatch,
    },
    CommitReviewedCells {
        generation: u32,
        batch: CellEditBatch,
        review: CellEditReview,
    },
    RunWorkflow {
        generation: u32,
        name: String,
        variables: std::collections::BTreeMap<String, serde_json::Value>,
    },
    RunNativeWorkflowById {
        generation: u32,
        workflow_id: String,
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
    ReadQueryHistory {
        generation: u32,
        connection_id: String,
    },
    SearchToolbarQueryHistory {
        generation: u32,
        request: ToolbarQueryHistorySearchRequest,
    },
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
    ReadGlobalQueryHistory {
        epoch: GlobalQueryHistoryEpoch,
        request: GlobalQueryHistoryRequest,
    },
    RunQuery {
        generation: u32,
        sql: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueryExecutionStats {
    pub affected_rows: Option<u64>,
    pub elapsed_ms: u64,
    pub truncated_to: Option<u32>,
    pub native_chart_ready: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeQueryBlockReason {
    ReadOnly {
        editor_tab: u32,
        target: NativeQueryDatabase,
        attachment: native_navigator_objects::Attachment,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum AdapterDelivery {
    NativeMcpClient {
        epoch: u64,
        action: NativeMcpClientAction,
        result: Result<NativeMcpClientSnapshot, String>,
    },
    NativeDashboardScheduleUpdated,
    LanguagePreferenceUpdated,
    EditorPreferencesUpdated { completion_changed: bool },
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
    ConnectionOpened {
        generation: u32,
        id: String,
        catalog: Result<Catalog, String>,
    },
    ConnectionOpenedDeferred {
        generation: u32,
        id: String,
        catalog: Catalog,
        unloaded_databases: Vec<String>,
    },
    DatabaseCatalogLoaded {
        connection: String,
        generation: u32,
        database: String,
        result: Result<DatabaseNode, String>,
    },
    QueryCompletionRefreshed {
        serial: u64,
        connection_id: String,
        result: Result<Catalog, String>,
    },
    ValueSearched {
        generation: u32,
        hits: Result<Vec<ValueSearchHit>, String>,
    },
    TablePage {
        generation: u32,
        page: Result<TablePage, String>,
    },
    NativeTablePage {
        generation: u32,
        page: Result<NativeTablePage, String>,
    },
    NativeTableTransaction {
        generation: u32,
        snapshot: native_table_transaction::Snapshot,
    },
    NativeTableTimeDisplay {
        generation: u32,
        page: Result<NativeTablePage, String>,
        proof: Option<native_table_time_display::Delivery>,
    },
    NativeTableTimeDisplayCommitted {
        ack: native_table_time_display::Ack,
        committed: bool,
    },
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
    WidgetBarsRead {
        generation: u32,
        id: u64,
        bars: Result<Vec<(String, u32)>, String>,
    },
    InboundRefsRead {
        generation: u32,
        table: String,
        refs: Result<Vec<InboundRef>, String>,
    },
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
    QueryTerminal {
        generation: u32,
    },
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
    QueryScriptPages {
        generation: u32,
        pages: Result<Vec<NativeQueryScriptPage>, String>,
    },
    WorkflowRun {
        generation: u32,
        results: Result<Vec<WorkflowStepResult>, String>,
    },
    NativeWorkflowRun {
        generation: u32,
        results: Result<NativeWorkflowRun, String>,
    },
}
