//! One-use constructor handoff of the existing worker's owned captures.
use super::*;

pub(super) struct WorkerResources {
    pub(super) job_rx: tokio::sync::mpsc::UnboundedReceiver<HostJob>,
    pub(super) answer_tx: std::sync::mpsc::Sender<HostAnswer>,
    pub(super) registry: Arc<DriverRegistry>,
    pub(super) worker_drivers: Arc<driver_catalog::DriverCatalog>,
    pub(super) worker_data_dir: PathBuf,
    pub(super) worker_native_mcp_clients: Arc<crate::native_mcp_client::NativeMcpClientManager>,
    #[cfg(unix)]
    pub(super) worker_query_history: Arc<crate::history::FileQueryHistory>,
    pub(super) worker_history: datazen::history::HistoryService,
    pub(super) worker_workflow_history: Arc<crate::workflow_run_history::FileWorkflowRunHistory>,
    pub(super) worker_dashboard_store: Arc<crate::dashboards::FileDashboardStore>,
    pub(super) monitor_host: Option<Arc<report_monitor::execution::Host>>,
    #[cfg(unix)]
    pub(super) worker_snippets: Arc<crate::snippets::FileSnippets>,
    #[cfg(target_os = "linux")]
    pub(super) worker_favorites: Arc<crate::favorites::FileFavorites>,
    pub(super) worker_schemas:
        Arc<Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>>,
    pub(super) worker_repository: Arc<dyn ConnectionRepository>,
    pub(super) worker_service: Arc<ConnectionService>,
    pub(super) worker_session: Arc<Mutex<LiveSession>>,
    pub(super) worker_transactions: Arc<editor_transactions::Transactions>,
    pub(super) worker_runtime: Arc<RuntimeConnectionUseCases>,
    pub(super) worker_backend: Arc<crate::backend::HostSessionBackend>,
    pub(super) worker_profiles: Arc<crate::backend::HostProfiles>,
    pub(super) worker_settings: Arc<Mutex<serde_json::Value>>,
    pub(super) worker_workflows: Arc<WorkflowRegistry>,
    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    pub(super) worker_workflow_store: Arc<crate::dashboards::FileWorkflowStore>,
    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    pub(super) worker_workflow_widget_physical: Arc<
        Mutex<
            Option<(
                workflow_widget_ui::Ticket,
                Arc<datazen_driver_bundle::file::ProjectionMainProof>,
            )>,
        >,
    >,
    pub(super) worker_query_dashboard: Arc<query_dashboard::QueryDashboard>,
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    pub(super) worker_time_display: Arc<retained_time_display::Port>,
    #[cfg(unix)]
    pub(super) worker_delete_owner: Arc<Mutex<Option<datazen_ui_api::native_sql_close::Owner>>>,
    #[cfg(unix)]
    pub(super) worker_delete_repository: Option<Arc<crate::FileConnectionRepository>>,
    #[cfg(unix)]
    pub(super) saved_delete: Option<crate::saved_delete_controller::SavedDeleteController>,
}
