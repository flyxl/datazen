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
use datazen::shared::context::RequestContext;
use datazen::shared::error::ApiError;
use datazen::shared::id::{ConnectionId, Counter};
use datazen::table_browsing::api::NativeTableDefaultOrder;
use datazen::table_editing::change_set::RowChangeTableContext;
use datazen::table_editing::ports::ArtifactChunkReader;
use datazen::workflow::application::registry::WorkflowRegistry;
use datazen::workflow::domain::model::WorkflowStep;
use datazen_driver_api::filters::FilterCondition;
use datazen_driver_api::{ConnectionHandle, DatabaseDriver, Value as Cell};
use datazen_driver_bundle::file as local_db;
use datazen_ui_api::native_kv::{KvProbeError, KvRead, KvReply};
use datazen_ui_api::ports::{ConnectionPort, PreferencesPort, TunnelPort};
#[cfg(test)]
use datazen_ui_api::NativeTablePage;
use datazen_ui_api::{
    AdapterDelivery, AdapterJob, Catalog, ColumnFilter, ColumnSort, ConnectionDraft,
    ConnectionProbeError, ConnectionProfile, DashboardWidget, DesktopAdapter, KeymapAction,
    KeymapPreset, NativeKeymapSettings, NativeQueryArtifact, NativeQueryPage,
    NativeQueryScriptPage, ProgressSnapshot, QueryExecutionStats, Snippet, TablePage,
    TableStructure, ValueSearchHit, DESKTOP_NOT_IMPLEMENTED,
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
mod workflow_run;
pub(crate) use workflow_run::share_native_workflow_report;
use workflow_run::{run_workflow_engine, WorkflowRunTarget};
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
#[path = "live/settings_export.rs"]
mod settings_export;
#[path = "live/table_export.rs"]
mod table_export;
mod table_page_receipt;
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
mod session_open;
use session_open::{open_connection, open_connection_config};
mod sql_admission;
mod sql_catalog;
mod sql_jobs;
mod structure_view;
mod table_command_runner;
mod table_edit_batch;
mod table_edit_projection;
mod table_filters;
mod table_read;
mod table_read_worker;
mod table_schema_receipt;
#[cfg(target_os = "linux")]
mod toolbar_archive;
mod toolbar_clear;
mod worker_startup;
use live_table_targets::LiveTableTargets;
use sql_admission::{QueuedSqlAdmission, QueuedSqlOwner};
use table_read::{preview_live_table, read_table};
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

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
use datazen_ui_api::native_dashboard_workflow_widget as workflow_widget_ui;

mod assembly;
mod worker;
mod worker_protocol;
mod worker_resources;
use self::HostAnswer::Deliver;
#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
use worker_protocol::NativeWorkflowWidgetJob;
use worker_protocol::{HostAnswer, HostJob, StructureFkSidecar};

mod session_state;
use session_state::{query_block_owner_matches, LiveSession, ScopedQuery};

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
mod startup_diagnostics_port;
#[cfg(target_os = "linux")]
use startup_diagnostics_port::StartupDiagnosticsPort;

#[cfg(all(test, target_os = "linux"))]
#[path = "live/startup_diagnostics_port_tests.rs"]
mod startup_diagnostics_port_tests;

// Private read-only slice, not connected to stock startup or rendering.
#[cfg(target_os = "linux")]
#[allow(dead_code)]
mod native_locale_refresh;

mod kv_worker;
mod profile_mutation_worker;
mod session_lifecycle;
#[cfg(unix)]
use session_lifecycle::object_filter_session;
use session_lifecycle::{
    close_owned_sql, csv_opened_identity, file_close_owner, retire_edited_connection,
    saved_sql_close_owner,
};

mod structure_read;
use structure_read::{inbound_references, read_structure};

mod legacy_widget_query;
use legacy_widget_query::{widget_bars, LegacyWidgetSource};

mod cell_projection;
use cell_projection::{cell_text, cell_to_text, native_cell_presentation, table_cell_text};

mod query_execution;
use query_execution::{first_query_page, run_query, run_query_observed, RuntimeChunks};

mod value_search;
use value_search::value_search_scan;

mod settings_values;
use settings_values::*;

mod dashboard_drafts;
mod dashboard_refresh_worker;
use dashboard_drafts::{
    same_basic_dashboard_sql_source, BasicDashboardSqlPreflight, DashboardTitleLease,
};
#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
use dashboard_drafts::{
    NativeCapturedReportDraft, NativeManualReportDraft, NativePendingQueryDraft,
};

mod workflow_widget_port;

mod shortcut_preferences;

mod connection_form_port;

mod migration_window_port;

mod archive_transport;
#[cfg(target_os = "linux")]
use archive_transport::enqueue_combined_retention;
#[cfg(unix)]
use archive_transport::enqueue_query_retention;

mod delivery;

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
    /// Inspect the worker's schema cache from native tests only.
    #[cfg(test)]
    schemas: Arc<Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>>,
    /// Runtime for synchronous port calls such as command discovery and
    /// connection admission. Saved workflow execution uses the worker.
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

    /// The live session, for the hosts that follow (N4 reads, N5 commits).
    pub(crate) fn session(&self) -> &Arc<Mutex<LiveSession>> {
        &self.session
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
}

#[cfg(test)]
mod native_binary_preview_tests;

#[cfg(test)]
mod new_profile_pool_default_tests;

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

mod ports;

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
