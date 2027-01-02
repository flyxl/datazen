//! Construct the real live adapter and hand off its one FIFO worker.
use super::worker_resources::WorkerResources;
use super::*;

impl LiveAdapter {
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
        let (job_tx, job_rx) = tokio::sync::mpsc::unbounded_channel::<HostJob>();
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
        let service = Arc::new(ConnectionService::new(Arc::clone(&repository)));
        // N8: the settings use case over the settings file, with the
        // document cached for memory-speed reads.
        let loaded_settings = crate::settings::FileSettingsRepository::open(
            &crate::settings::settings_path(data_dir),
        )
        .startup_document();
        let fk_prediction = loaded_settings
            .as_ref()
            .ok()
            .filter(|(_, accepted_strictly)| *accepted_strictly)
            .and_then(|(document, _)| fk_prediction::snapshot(document));
        let loaded_settings = loaded_settings.map(|(document, _)| document);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let active_custom_language = loaded_settings
            .as_ref()
            .ok()
            .and_then(|settings| settings.get("ui")?.get("nativeCustomLanguage")?.as_str())
            .and_then(|code| crate::installed_language_packs::read_messages(data_dir, code).ok())
            .map(Arc::new);
        #[cfg(feature = "native-sql-formatter")]
        let format_settings_valid = loaded_settings
            .as_ref()
            .is_ok_and(serde_json::Value::is_object);
        #[cfg(feature = "native-sql-formatter")]
        // Don't start a formatter from the fallback for unreadable settings.
        let native_sql_formatter = format_settings_valid
            .then(live_sql_format::LiveSqlFormatter::launch)
            .flatten();
        let settings_document = Arc::new(Mutex::new(
            loaded_settings.unwrap_or_else(|_| serde_json::json!({})),
        ));
        native_driver_settings::initialize(&settings_document);
        #[cfg(feature = "native-sql-formatter")]
        let workflow_format = file_repository
            .clone()
            .filter(|_| format_settings_valid)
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
        let worker_schemas = Arc::new(Mutex::new(std::collections::HashMap::new()));
        #[cfg(test)]
        let schemas = Arc::clone(&worker_schemas);
        let worker_repository = repository;
        let worker_service = Arc::clone(&service);
        let session = Arc::new(Mutex::new(LiveSession::default()));
        let worker_session = Arc::clone(&session);
        let editor_transactions = Arc::new(editor_transactions::Transactions::default());
        let worker_transactions = Arc::clone(&editor_transactions);
        let worker_runtime = Arc::clone(&runtime);
        let worker_backend = Arc::clone(&backend);
        let worker_profiles = Arc::clone(&profiles);
        let worker_settings = Arc::clone(&settings_document);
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
        let saved_delete = file_repository
            .clone()
            .map(crate::saved_delete_controller::SavedDeleteController::new);
        let _worker = worker::spawn(WorkerResources {
            job_rx,
            answer_tx,
            registry,
            worker_drivers,
            worker_data_dir,
            worker_native_mcp_clients,
            #[cfg(unix)]
            worker_query_history,
            worker_history,
            worker_workflow_history,
            worker_dashboard_store,
            monitor_host,
            #[cfg(unix)]
            worker_snippets,
            #[cfg(target_os = "linux")]
            worker_favorites,
            worker_schemas,
            worker_repository,
            worker_service,
            worker_session,
            worker_transactions,
            worker_runtime,
            worker_backend,
            worker_profiles,
            worker_settings,
            worker_workflows,
            #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
            worker_workflow_store,
            #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
            worker_workflow_widget_physical,
            worker_query_dashboard,
            #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
            worker_time_display,
            #[cfg(unix)]
            worker_delete_owner,
            #[cfg(unix)]
            worker_delete_repository,
            #[cfg(unix)]
            saved_delete,
        });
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
            #[cfg(test)]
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
}
