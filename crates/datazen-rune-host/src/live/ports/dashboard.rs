use super::*;

impl datazen_ui_api::ports::DashboardPort for LiveAdapter {
    #[cfg(all(
        target_os = "linux",
        feature = "native-legacy-dashboard-report",
        feature = "native-workflow-widget-run"
    ))]
    fn supports_native_dashboard_integer_table(&self, target: &workflow_widget_ui::Target) -> bool {
        self.startup_diagnostics.is_some()
            && target.board == crate::dashboards::DEFAULT_DASHBOARD_ID
            && self.session.lock().is_ok_and(|s| {
                s.read_only
                    && s.dashboard_save_database_verified
                    && s.opened_report_profile.is_some()
                    && s.retained_report_source.is_some()
            })
    }

    #[cfg(all(
        target_os = "linux",
        feature = "native-legacy-dashboard-report",
        feature = "native-workflow-widget-run"
    ))]
    fn begin_native_dashboard_integer_table(
        &mut self,
        target: &workflow_widget_ui::Target,
        action: datazen_ui_api::native_dashboard_integer_table::Action,
    ) -> bool {
        let previous = self.integer_table_reply.2.take();
        if self.integer_table_reply.0 || !self.supports_native_dashboard_integer_table(target) {
            return false;
        }
        let request = datazen_ui_api::native_legacy_dashboard_report::RunRequest {
            board_id: target.board.clone(),
            widget_id: target.widget.clone(),
            workflow_id: target.workflow.clone(),
            generation: 1, // one non-cloneable job per explicit action; never reused
        };
        let Ok(job) = legacy_dashboard_report::prepare_integer_table(self, request) else {
            return false;
        };
        if let datazen_ui_api::native_dashboard_integer_table::Action::Detail(id) = &action {
            if !previous
                .as_ref()
                .is_some_and(|g| g.admits_detail(target, id, &job, self))
            {
                return false;
            }
        }
        let predecessor = if matches!(
            action,
            datazen_ui_api::native_dashboard_integer_table::Action::Detail(_)
        ) {
            previous
        } else {
            None
        };
        let packet = legacy_dashboard_report::stock::Packet {
            target: target.clone(),
            action,
            job,
            predecessor,
        };
        if !self
            .jobs
            .lock()
            .is_ok_and(|queue| queue.send(HostJob::RunNativeIntegerTable(packet)).is_ok())
        {
            return false;
        }
        self.integer_table_reply.0 = true;
        true
    }

    #[cfg(all(
        target_os = "linux",
        feature = "native-legacy-dashboard-report",
        feature = "native-workflow-widget-run"
    ))]
    fn poll_native_dashboard_integer_table(
        &mut self,
    ) -> Option<(
        workflow_widget_ui::Target,
        datazen_ui_api::native_dashboard_integer_table::Action,
        datazen_ui_api::native_dashboard_integer_table::Outcome,
    )> {
        let answer = self.integer_table_reply.1.take()?;
        self.integer_table_reply.0 = false;
        let (target, action, outcome, guard) = answer.finish(self);
        self.integer_table_reply.2 = guard;
        Some((target, action, outcome))
    }

    #[cfg(all(
        target_os = "linux",
        feature = "native-legacy-dashboard-report",
        feature = "native-workflow-widget-run"
    ))]
    fn native_dashboard_integer_chart_config(
        &self,
        target: &workflow_widget_ui::Target,
        lease: &datazen_ui_api::native_dashboard_integer_table::DisplayLease,
    ) -> Option<datazen_ui_api::ChartConfig> {
        self.integer_table_reply
            .2
            .as_ref()
            .filter(|g| &g.target == target && &g.lease == lease && g.current(self))?
            .saved_chart()
    }

    #[cfg(all(
        target_os = "linux",
        feature = "native-legacy-dashboard-report",
        feature = "native-workflow-widget-run"
    ))]
    fn native_dashboard_integer_table_display_lease(
        &mut self,
        target: &workflow_widget_ui::Target,
    ) -> Option<datazen_ui_api::native_dashboard_integer_table::DisplayLease> {
        let guard = self
            .integer_table_reply
            .2
            .as_ref()
            .filter(|g| &g.target == target)?;
        if guard.current(self) {
            return Some(guard.lease.clone());
        }
        self.integer_table_reply.2.take();
        None
    }

    #[cfg(all(
        target_os = "linux",
        feature = "native-legacy-dashboard-report",
        feature = "native-workflow-widget-run"
    ))]
    fn native_dashboard_integer_table_display_current(
        &self,
        target: &workflow_widget_ui::Target,
        lease: &datazen_ui_api::native_dashboard_integer_table::DisplayLease,
    ) -> bool {
        self.integer_table_reply
            .2
            .as_ref()
            .is_some_and(|g| &g.target == target && &g.lease == lease && g.current(self))
    }

    #[cfg(all(
        target_os = "linux",
        feature = "native-legacy-dashboard-report",
        feature = "native-workflow-widget-run"
    ))]
    fn release_native_dashboard_integer_display(
        &mut self,
        target: &workflow_widget_ui::Target,
        lease: &datazen_ui_api::native_dashboard_integer_table::DisplayLease,
    ) {
        if self
            .integer_table_reply
            .2
            .as_ref()
            .is_some_and(|g| &g.target == target && &g.lease == lease)
        {
            self.integer_table_reply.2.take();
        }
    }

    fn supports_native_legacy_dashboard_report(&self) -> bool {
        #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
        {
            return legacy_dashboard_report::supported(self);
        }
        #[allow(unreachable_code)]
        false
    }

    fn native_legacy_dashboard_report_available(
        &self,
        request: &datazen_ui_api::native_legacy_dashboard_report::RunRequest,
    ) -> bool {
        #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
        {
            return legacy_dashboard_report::offer(self, request);
        }
        #[allow(unreachable_code)]
        {
            let _ = request;
            false
        }
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn native_dashboard_workflow_widget_scope(
        &self,
        target: &workflow_widget_ui::Target,
    ) -> Option<workflow_widget_ui::Ticket> {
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
            &target.board,
            &target.widget,
            &target.workflow,
            &main_id,
        )?;
        intent.admits_recipe(
            &self.data_dir,
            &self.dashboard_store,
            &self.workflow_edit_store,
            &owner.connection,
        )?;
        Some(intent.ticket(owner.generation, &owner.handle_id, &owner.pool_id))
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn native_dashboard_workflow_widget_qualified(
        &self,
        ticket: workflow_widget_ui::Ticket,
    ) -> bool {
        self.workflow_widget_physical
            .lock()
            .ok()
            .and_then(|physical| {
                physical
                    .as_ref()
                    .filter(|(bound, _)| *bound == ticket)
                    .map(|(_, proof)| Arc::clone(proof))
            })
            .is_some_and(|proof| proof.still_current())
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn begin_native_dashboard_workflow_widget(
        &mut self,
        target: &workflow_widget_ui::Target,
        operation: workflow_widget_ui::Operation,
    ) -> bool {
        use workflow_widget_ui::Operation;
        if self.workflow_widget_ui_pending.is_some() {
            return false;
        }
        let Some(ticket) = self.native_dashboard_workflow_widget_scope(target) else {
            return false;
        };
        match &operation {
            Operation::Check => {
                self.workflow_widget_ui_qualified = None;
            }
            Operation::Run(proof) | Operation::History(proof) | Operation::Detail(proof, _)
                if *proof == ticket
                    && self.workflow_widget_ui_qualified == Some(ticket)
                    && self.native_dashboard_workflow_widget_qualified(ticket) => {}
            _ => return false,
        }
        let (reply, receive) = tokio::sync::oneshot::channel();
        if self
            .queue_native_workflow_widget(
                &target.board,
                &target.widget,
                &target.workflow,
                NativeWorkflowWidgetJob::Interactive {
                    operation: operation.clone(),
                    ticket,
                    reply,
                },
            )
            .is_none()
        {
            return false;
        }
        self.workflow_widget_ui_pending = Some((target.clone(), operation, ticket, receive));
        true
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn poll_native_dashboard_workflow_widget(
        &mut self,
    ) -> Option<(
        workflow_widget_ui::Target,
        workflow_widget_ui::Operation,
        workflow_widget_ui::Outcome,
    )> {
        use workflow_widget_ui::Outcome;
        let (target, operation, ticket, mut receive) = self.workflow_widget_ui_pending.take()?;
        let mut result = match receive.try_recv() {
            Ok(value) => value,
            Err(tokio::sync::oneshot::error::TryRecvError::Empty) => {
                self.workflow_widget_ui_pending = Some((target, operation, ticket, receive));
                return None;
            }
            Err(tokio::sync::oneshot::error::TryRecvError::Closed) => Outcome::Unavailable,
        };
        let scoped = self.native_dashboard_workflow_widget_scope(&target) == Some(ticket)
            && self.native_dashboard_workflow_widget_qualified(ticket);
        if !scoped {
            result = Outcome::Unavailable;
        }
        if matches!(&result, Outcome::Qualified(proof) | Outcome::QualifiedPending {ticket:proof,..} if *proof == ticket)
        {
            self.workflow_widget_ui_qualified = Some(ticket);
        } else if !scoped {
            self.workflow_widget_ui_qualified = None;
        }
        Some((target, operation, result))
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn read_native_dashboard_projection_presentation(
        &self,
        target: &workflow_widget_ui::Target,
        ticket: workflow_widget_ui::Ticket,
    ) -> Option<workflow_widget_ui::ProjectionPresentationSnapshot> {
        use workflow_widget_ui::{ProjectionPresentationRevision, ProjectionPresentationSnapshot};
        let current = || {
            self.workflow_widget_ui_qualified == Some(ticket)
                && self.native_dashboard_workflow_widget_qualified(ticket)
                && self.native_dashboard_workflow_widget_scope(target) == Some(ticket)
        };
        if !current() {
            return None;
        }
        let (lease, choices) = self
            .dashboard_store
            .prepare_pending_presentation(&target.board, &target.widget, &target.workflow)
            .ok()?;
        current().then(|| ProjectionPresentationSnapshot {
            revision: ProjectionPresentationRevision::from_host_id(lease.presentation_revision),
            choices,
        })
    }

    #[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
    fn save_native_dashboard_projection_presentation(
        &mut self,
        target: &workflow_widget_ui::Target,
        ticket: workflow_widget_ui::Ticket,
        expected: workflow_widget_ui::ProjectionPresentationRevision,
        choices: workflow_widget_ui::ProjectionPresentation,
    ) -> Result<
        workflow_widget_ui::ProjectionPresentationSnapshot,
        datazen_ui_api::native_dashboard_widget_edit::Error,
    > {
        use datazen_ui_api::native_dashboard_widget_edit::Error;
        use workflow_widget_ui::ProjectionPresentationRevision;
        if self.workflow_widget_ui_qualified != Some(ticket)
            || self.workflow_widget_ui_pending.is_some()
            || !self.native_dashboard_workflow_widget_qualified(ticket)
            || self.native_dashboard_workflow_widget_scope(target) != Some(ticket)
        {
            return Err(Error::Stale);
        }
        let owner = self.native_workflow_widget_owner().ok_or(Error::Stale)?;
        let anchor = &self
            .startup_diagnostics
            .as_ref()
            .ok_or(Error::Stale)?
            .profile;
        let profile = anchor
            .workflow_projection_store_revision()
            .ok_or(Error::Stale)?;
        let (lease, _) = self.dashboard_store.prepare_pending_presentation(
            &target.board,
            &target.widget,
            &target.workflow,
        )?;
        if ProjectionPresentationRevision::from_host_id(lease.presentation_revision.clone())
            != expected
            || self.native_dashboard_workflow_widget_scope(target) != Some(ticket)
        {
            return Err(Error::Stale);
        }
        self.dashboard_store
            .commit_pending_presentation(lease, choices, || {
                self.native_workflow_widget_owner().as_ref() == Some(&owner)
                    && anchor.workflow_projection_store_revision() == Some(profile)
                    && self.native_dashboard_workflow_widget_qualified(ticket)
            })?;
        self.read_native_dashboard_projection_presentation(target, ticket)
            .ok_or(Error::Stale)
    }

    fn native_dashboard_board(
        &self,
    ) -> Result<Option<datazen_ui_api::NativeDashboardBoard>, String> {
        self.dashboard_store.native_board()
    }

    fn create_first_native_dashboard(
        &mut self,
        name: &str,
    ) -> Result<datazen_ui_api::NativeDashboardBoard, String> {
        self.dashboard_store.create_first_board(name)
    }

    fn supports_native_dashboard_board_create(&self) -> bool {
        self.dashboard_store.supports_native_board_creation()
    }

    fn create_native_dashboard_board(
        &mut self,
        request: datazen_ui_api::native_dashboard_board_create::Request,
    ) -> Result<
        datazen_ui_api::NativeDashboardBoard,
        datazen_ui_api::native_dashboard_board_create::Error,
    > {
        self.dashboard_store.create_native_board(request)
    }

    fn legacy_native_dashboard_report_board(
        &self,
    ) -> Result<
        Option<datazen_ui_api::NativeDashboardBoard>,
        datazen_ui_api::native_dashboard_board_create::Error,
    > {
        self.dashboard_store
            .legacy_native_report_board(self.workflows.store())
    }

    fn list_native_dashboard_boards(
        &self,
    ) -> Result<
        Vec<datazen_ui_api::NativeDashboardBoard>,
        datazen_ui_api::NativeDashboardCatalogError,
    > {
        self.dashboard_store.list_native_dashboard_boards()
    }

    fn supports_native_dashboard_board_rename(&self) -> bool {
        self.dashboard_store.supports_native_board_rename()
    }

    fn rename_native_dashboard_board(
        &mut self,
        request: datazen_ui_api::native_dashboard_board_rename::Request,
    ) -> Result<
        datazen_ui_api::native_dashboard_board_rename::Outcome,
        datazen_ui_api::native_dashboard_board_rename::Error,
    > {
        self.dashboard_store.rename_native_board(request)
    }

    fn resolve_native_dashboard_board(
        &self,
        id: &str,
    ) -> Result<
        Option<datazen_ui_api::NativeDashboardBoard>,
        datazen_ui_api::NativeDashboardCatalogError,
    > {
        self.dashboard_store.resolve_native_dashboard_board(id)
    }

    fn bind_native_workflow_dashboard(
        &mut self,
        target: datazen_ui_api::NativeWorkflowDashboardTarget,
        workflow_id: &str,
        run_id: &str,
    ) -> Result<
        datazen_ui_api::NativeWorkflowDashboardBinding,
        datazen_ui_api::NativeWorkflowDashboardBindError,
    > {
        use datazen_ui_api::NativeWorkflowDashboardBindError as Error;
        let retained = self
            .workflow_history
            .inspect_dashboard_capture(run_id, |record| {
                record.workflow_id == workflow_id && record.result.success
            })
            .map_err(|_| Error::CaptureUnavailable)?;
        if retained != Some(true) {
            return Err(Error::CaptureUnavailable);
        }
        self.dashboard_store.bind_visible_workflow(
            self.workflows.store(),
            target,
            workflow_id,
            Some(run_id),
        )
    }

    fn read_native_dashboard(
        &self,
        id: &str,
    ) -> Result<
        Option<datazen_ui_api::NativeDashboardReadback>,
        datazen_ui_api::NativeDashboardCatalogError,
    > {
        self.dashboard_store
            .read_native_dashboard(self.workflows.store(), id)
    }

    fn set_native_dashboard_layout(
        &mut self,
        request: datazen_ui_api::native_dashboard_layout::Request,
    ) -> Result<(), datazen_ui_api::native_dashboard_layout::Error> {
        self.dashboard_store.set_native_dashboard_layout(request)
    }

    fn supports_native_dashboard_delete(&self) -> bool {
        true
    }

    fn prepare_native_dashboard_delete(
        &self,
        target: &datazen_ui_api::native_dashboard_delete::Target,
    ) -> Result<
        datazen_ui_api::native_dashboard_delete::Review,
        datazen_ui_api::native_dashboard_delete::Error,
    > {
        self.dashboard_store
            .prepare_delete(&crate::dashboards::host_scope(), target)
    }

    fn confirm_native_dashboard_delete(
        &mut self,
        review: &datazen_ui_api::native_dashboard_delete::Review,
    ) -> Result<(), datazen_ui_api::native_dashboard_delete::Error> {
        self.dashboard_store
            .confirm_delete(&crate::dashboards::host_scope(), review)
    }

    fn read_native_dashboard_editor_details(
        &self,
        target: &datazen_ui_api::native_dashboard_widget_edit::Target,
    ) -> Option<datazen_ui_api::native_dashboard_widget_edit::EditorDetails> {
        use datazen_ui_api::native_dashboard_widget_edit::{EditorDetails, EditorSource};
        let scope = crate::dashboards::host_scope();
        let row = dashboard_rules::DashboardRepository::widget_row(
            self.dashboard_store.as_ref(),
            &scope,
            &target.widget_id,
        )
        .ok()?;
        if row.dashboard_id != target.board_id || row.workflow_id != target.workflow_id {
            return None;
        }
        let revision = crate::dashboards::report_edit::editor_revision(&row)?;
        let widget = dashboard_rules::widget_from_record(&row).ok()?;
        let recipe = futures_executor::block_on(self.workflows.get(&scope, &widget.workflow_id))?;
        let source = if recipe.visibility
            == datazen::workflow::domain::model::WorkflowVisibility::DashboardHidden
        {
            EditorSource::Sql(crate::dashboards::report_edit::source(&recipe)?)
        } else {
            EditorSource::Workflow { name: recipe.name }
        };
        let refresh_mode = match widget.refresh.mode {
            datazen::dashboard::domain::types::RefreshMode::Manual => {
                datazen_ui_api::dashboard_types::RefreshMode::Manual
            }
            datazen::dashboard::domain::types::RefreshMode::OnOpen => {
                datazen_ui_api::dashboard_types::RefreshMode::OnOpen
            }
            datazen::dashboard::domain::types::RefreshMode::Interval => {
                datazen_ui_api::dashboard_types::RefreshMode::Interval
            }
        };
        let view_mode = match widget.view_mode {
            ViewMode::Chart => datazen_ui_api::dashboard_types::ViewMode::Chart,
            ViewMode::Table => datazen_ui_api::dashboard_types::ViewMode::Table,
        };
        let chart_config = widget.chart_config.as_ref().and_then(|config| {
            serde_json::to_value(config)
                .ok()
                .and_then(|value| serde_json::from_value(value).ok())
        });
        Some(EditorDetails {
            revision,
            source,
            view_mode,
            chart_config,
            enabled: widget.enabled,
            refresh: datazen_ui_api::dashboard_types::RefreshPolicy {
                mode: refresh_mode,
                refresh_sec: widget.refresh.refresh_sec,
            },
            alert: widget.alert.as_ref().and_then(|rule| {
                serde_json::to_value(rule)
                    .ok()
                    .and_then(|value| serde_json::from_value(value).ok())
            }),
        })
    }

    fn native_dashboard_schedule_grant(
        &self,
        target: &datazen_ui_api::native_dashboard_widget_edit::Target,
    ) -> Result<
        Option<datazen_ui_api::native_dashboard_widget_edit::ScheduleGrant>,
        datazen_ui_api::native_dashboard_widget_edit::ScheduleError,
    > {
        self.report_schedule_grant(target)
    }

    fn authorize_native_dashboard_schedule(
        &mut self,
        target: &datazen_ui_api::native_dashboard_widget_edit::Target,
        revision: &str,
    ) -> Result<
        datazen_ui_api::native_dashboard_widget_edit::ScheduleGrant,
        datazen_ui_api::native_dashboard_widget_edit::ScheduleError,
    > {
        self.authorize_report_schedule(target, revision)
    }

    fn revoke_native_dashboard_schedule(
        &mut self,
        target: &datazen_ui_api::native_dashboard_widget_edit::Target,
    ) -> Result<(), datazen_ui_api::native_dashboard_widget_edit::ScheduleError> {
        self.revoke_report_schedule(target)
    }

    fn latest_native_dashboard_scheduled_run(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
    ) -> Option<datazen_ui_api::native_dashboard_widget_edit::ScheduledRun> {
        let run = self
            .report_monitor
            .as_ref()?
            .runs(board, widget, workflow, 1)
            .into_iter()
            .next()?;
        let latest = report_monitor::execution::project(run)?;
        if self
            .query_dashboard
            .bar_observed_at(crate::dashboards::widget_ui_id(widget))
            .is_some_and(|time| time > latest.summary.observed_at_ms)
        {
            return None;
        }
        Some(latest)
    }

    fn native_dashboard_on_open_reports(&self, board: &str) -> Vec<String> {
        self.dashboard_store.reports_to_refresh_on_open(board)
    }

    fn native_dashboard_editor_databases(
        &self,
        connection: &str,
    ) -> Option<datazen_ui_api::native_dashboard_sql_add::DatabaseOptions> {
        use datazen_ui_api::native_dashboard_sql_add::DatabaseOptions;
        let profile = self.plain_config(connection).ok()?;
        self.drivers.editor(&profile.database_type)?;
        if let Ok(live) = self.session.lock() {
            if live.connection.as_deref() == Some(connection)
                && !live.dashboard_databases.is_empty()
            {
                return Some(live.report_database_options());
            }
        }
        let default = if self.drivers.file(&profile.database_type) {
            // The SQL file driver exposes its selected file as the main database.
            Some(local_db::CATALOG.to_owned())
        } else {
            profile.database.filter(|name| !name.trim().is_empty())
        };
        Some(DatabaseOptions {
            names: default.iter().cloned().collect(),
            default,
        })
    }

    fn native_dashboard_report_session_open(&self) -> bool {
        self.session
            .lock()
            .expect("the live session lock")
            .is_open()
    }

    fn dashboard_widgets(&self) -> Result<Vec<DashboardWidget>, String> {
        // N13: the dashboard rows through the domain rules; a fresh install
        // has no dashboard row yet and answers no widgets.
        let scope = crate::dashboards::host_scope();
        match dashboard_rules::get_dashboard(
            &scope,
            self.dashboard_store.as_ref(),
            crate::dashboards::DEFAULT_DASHBOARD_ID,
        ) {
            Ok(dashboard) => Ok(dashboard
                .widgets
                .iter()
                .map(|widget| DashboardWidget {
                    id: crate::dashboards::widget_ui_id(&widget.id),
                    title: widget.title.clone(),
                    // The UI's kind names the chart the widget renders.
                    kind: match widget.view_mode {
                        ViewMode::Chart => "bar",
                        ViewMode::Table => "table",
                    }
                    .into(),
                })
                .collect()),
            Err(DashboardRepositoryError::NotFound(_)) => Ok(Vec::new()),
            Err(error) => Err(error.to_string()),
        }
    }

    fn widget_bars(&self, _id: u64) -> Result<Vec<(String, u32)>, String> {
        // E2: the widget's query runs as a job over the live session — a
        // query is unbounded IO and never the frame loop's to wait for.
        // The chart renders the cached answer the delivery fills; this
        // synchronous path stays closed so no caller can block the loop
        // by accident.
        Err(
            "the widget's data goes through the bars job — the chart renders its cached answer"
                .into(),
        )
    }
}
