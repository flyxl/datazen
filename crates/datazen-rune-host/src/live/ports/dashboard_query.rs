use super::*;
use datazen_ui_api::ports::DashboardPort;

impl datazen_ui_api::ports::DashboardQueryPort for LiveAdapter {
    fn can_attach_native_query_dashboard(&self, source: &NativeQueryArtifact) -> bool {
        self.query_dashboard.sql(source).is_some()
    }

    fn bind_native_query_dashboard(
        &mut self,
        target: datazen_ui_api::NativeWorkflowDashboardTarget,
        source: &NativeQueryArtifact,
        title: &str,
        config: datazen_ui_api::ChartConfig,
    ) -> Result<
        datazen_ui_api::NativeWorkflowDashboardBinding,
        datazen_ui_api::NativeWorkflowDashboardBindError,
    > {
        self.attach_query_dashboard(target, source, title, config)
    }

    fn update_native_dashboard_query_view(
        &mut self,
        request: datazen_ui_api::NativeDashboardQueryViewUpdate,
    ) -> Result<
        datazen_ui_api::NativeDashboardQueryChartConfigOutcome,
        datazen_ui_api::NativeDashboardQueryChartConfigUpdateError,
    > {
        use datazen_ui_api::{
            NativeDashboardQueryChartConfigOutcome as Outcome,
            NativeDashboardQueryChartConfigUpdateError as Error, NativeDashboardWidgetSource,
        };
        let board = self
            .read_native_dashboard(&request.board_id)
            .map_err(|_| Error::Unavailable)?
            .ok_or(Error::Stale)?;
        if !board.widgets.iter().any(|w| {
            w.id == request.widget_id
                && w.workflow_id == request.workflow_id
                && w.source == NativeDashboardWidgetSource::RetainedQueryChart
        }) {
            return Err(Error::Stale);
        }
        let (source, _, revision, _) = self
            .dashboard_store
            .query_chart(&request.board_id, &request.widget_id, &request.workflow_id)
            .map_err(|_| Error::Stale)?;
        if revision.as_ref() != Some(&request.expected)
            || !self.dashboard_store.query_view_is_current(
                &request.board_id,
                &request.widget_id,
                &request.workflow_id,
                &request.scope,
                &request.expected,
            )
        {
            return Err(Error::Stale);
        }
        // A display mutation is admitted from a genuine currently readable
        // artifact, never from the short-lived paint cache or a query/session.
        self.verify_retained_dashboard_view_artifact(&source)
            .ok_or(Error::Unavailable)?;
        let result = self
            .dashboard_store
            .update_retained_query_view(&request, &source)?;
        if matches!(result, Outcome::Updated { .. }) {
            self.query_dashboard.forget_chart(&request.widget_id);
        }
        Ok(result)
    }

    fn update_native_dashboard_query_chart_config(
        &mut self,
        request: datazen_ui_api::NativeDashboardQueryChartConfigUpdate,
    ) -> Result<
        datazen_ui_api::NativeDashboardQueryChartConfigOutcome,
        datazen_ui_api::NativeDashboardQueryChartConfigUpdateError,
    > {
        let outcome = self.dashboard_store.update_query_chart_config(&request)?;
        if matches!(
            outcome,
            datazen_ui_api::NativeDashboardQueryChartConfigOutcome::Updated { .. }
        ) {
            self.query_dashboard.forget_chart(&request.widget_id);
        }
        Ok(outcome)
    }

    fn native_dashboard_query_view_is_current(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
        scope: &datazen_ui_api::NativeDashboardQueryRunScope,
        revision: &datazen_ui_api::NativeDashboardQueryChartConfigRevision,
    ) -> bool {
        self.dashboard_store
            .query_view_is_current(board, widget, workflow, scope, revision)
    }

    fn native_dashboard_query_view_state(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
        scope: &datazen_ui_api::NativeDashboardQueryRunScope,
        revision: &datazen_ui_api::NativeDashboardQueryChartConfigRevision,
    ) -> datazen_ui_api::NativeDashboardQueryViewState {
        use datazen_ui_api::{
            NativeDashboardQueryRunStatus as Status, NativeDashboardQueryViewState as View,
        };
        let state = self
            .dashboard_store
            .query_view_state(board, widget, workflow, scope, revision);
        if state == View::Unknown {
            return state;
        }
        self.newer_scheduled_chart_run(board, widget, workflow, scope)
            .map_or(state, |run| match run.summary.status {
                Status::SqlError => View::SqlError,
                Status::Timeout => View::Timeout,
                Status::Succeeded if run.alert_fired => View::Alert,
                Status::Succeeded => View::Ready,
            })
    }

    fn native_dashboard_bar_alert_fired(&self, id: u64, generation: u32) -> bool {
        self.query_dashboard.bar_alert(id, generation)
    }

    fn native_dashboard_query_run_scope(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
    ) -> Option<datazen_ui_api::NativeDashboardQueryRunScope> {
        self.dashboard_store
            .query_run_scope(board, widget, workflow)
            .or_else(|| {
                let monitor = self.report_monitor.as_ref()?;
                if monitor.runs(board, widget, workflow, 1).is_empty() {
                    return None;
                }
                self.dashboard_store
                    .scheduled_stock_scope(board, widget, workflow)
            })
    }

    fn read_native_dashboard_query_run_index(
        &self,
        scope: &datazen_ui_api::NativeDashboardQueryRunScope,
    ) -> Result<
        Vec<datazen_ui_api::NativeDashboardQueryRunSummary>,
        datazen_ui_api::NativeDashboardCaptureError,
    > {
        let scheduled = self.scheduled_runs_for_scope(scope);
        let mut index = match self.dashboard_store.query_run_index(scope) {
            Ok(index) => index,
            Err(_) if scheduled.as_ref().is_some_and(|runs| !runs.is_empty()) => vec![],
            Err(error) => return Err(error),
        };
        if let Some(run_list) = scheduled {
            index.extend(run_list.into_iter().map(|run| run.summary));
            index.sort_by(|a, b| b.observed_at_ms.cmp(&a.observed_at_ms));
        }
        Ok(index)
    }

    fn read_native_dashboard_query_run_detail(
        &self,
        scope: &datazen_ui_api::NativeDashboardQueryRunScope,
        run: &str,
    ) -> Result<
        datazen_ui_api::NativeDashboardQueryRunDetail,
        datazen_ui_api::NativeDashboardCaptureError,
    > {
        use crate::dashboards::DashboardQueryRunResult as Source;
        use datazen_ui_api::NativeDashboardQueryRunDetail as Detail;
        if let Some(scheduled) = self.scheduled_runs_for_scope(scope).and_then(|runs| {
            runs.into_iter()
                .find(|scheduled| scheduled.summary.run_id == run)
        }) {
            use datazen_ui_api::NativeDashboardQueryRunStatus as Status;
            return Ok(match scheduled.summary.status {
                Status::SqlError => Detail::SqlError,
                Status::Timeout => Detail::Timeout,
                Status::Succeeded => {
                    let (board, widget, workflow) = self
                        .dashboard_store
                        .monitored_scope_target(scope)
                        .ok_or(datazen_ui_api::NativeDashboardCaptureError::IdentityMismatch)?;
                    match self.dashboard_store.query_chart(&board, &widget, &workflow) {
                        Ok((_, current_config, _, preferred_display)) => Detail::Chartable {
                            table: scheduled.table,
                            current_config,
                            preferred_display,
                        },
                        Err(_) => Detail::Table(scheduled.table),
                    }
                }
            });
        }
        match self.dashboard_store.query_run_result(scope, run)? {
            Source::SqlError => Ok(Detail::SqlError),
            Source::Timeout => Ok(Detail::Timeout),
            Source::Succeeded(source) => {
                let table = self
                    .sync_runtime
                    .block_on(live_query_export::retained_table(
                        &self.runtime,
                        &source,
                        1000,
                    ))
                    .map_err(query_dashboard::capture_error)?;
                Ok(
                    match self
                        .dashboard_store
                        .query_run_current_chart_config(scope, run, &source)?
                    {
                        Some((current_config, preferred_display)) => Detail::Chartable {
                            table,
                            current_config,
                            preferred_display,
                        },
                        None => Detail::Table(table),
                    },
                )
            }
        }
    }

    fn read_native_dashboard_query_chart(
        &self,
        board_id: &str,
        widget_id: &str,
        workflow_id: &str,
    ) -> Result<
        Arc<datazen_ui_api::NativeDashboardQueryChart>,
        datazen_ui_api::NativeDashboardCaptureError,
    > {
        if let Some(scope) = self
            .dashboard_store
            .query_run_scope(board_id, widget_id, workflow_id)
        {
            if let Some(run) = self
                .newer_scheduled_chart_run(board_id, widget_id, workflow_id, &scope)
                .filter(|run| {
                    run.summary.status == datazen_ui_api::NativeDashboardQueryRunStatus::Succeeded
                })
            {
                let (_, config, config_revision, preferred_display) = self
                    .dashboard_store
                    .query_chart(board_id, widget_id, workflow_id)?;
                return Ok(Arc::new(datazen_ui_api::NativeDashboardQueryChart {
                    preferred_display,
                    config,
                    table: run.table,
                    config_revision,
                }));
            }
        }
        self.dashboard_query_chart(board_id, widget_id, workflow_id)
    }

    fn read_native_dashboard_capture(
        &self,
        board_id: &str,
        widget_id: &str,
        workflow_id: &str,
        run_id: &str,
    ) -> Result<
        datazen_ui_api::dashboard_types::NativeWorkflowDashboardTable,
        datazen_ui_api::NativeDashboardCaptureError,
    > {
        use datazen_ui_api::dashboard_types::NativeWorkflowDashboardTable;
        use datazen_ui_api::NativeDashboardCaptureError as Error;
        if !self
            .dashboard_store
            .has_exact_capture(board_id, widget_id, workflow_id, run_id)
            .map_err(|_| Error::Unavailable)?
        {
            return Err(Error::IdentityMismatch);
        }
        self.workflow_history
            .inspect_dashboard_capture(run_id, |capture| {
                if capture.workflow_id != workflow_id || !capture.result.success {
                    return Err(Error::IdentityMismatch);
                }
                NativeWorkflowDashboardTable::from_completed_output(
                    true,
                    &capture.result.final_output,
                )
                .map_err(|_| Error::NotTabular)
            })
            .map_err(|_| Error::Unavailable)?
            .ok_or(Error::NoLongerRetained)?
    }

    fn supports_native_basic_dashboard_sql_draft(&self, board: &str) -> bool {
        cfg!(all(
            target_os = "linux",
            feature = "native-basic-dashboard-drawer"
        )) && board == crate::dashboards::DEFAULT_DASHBOARD_ID
    }

    fn supports_selected_native_basic_dashboard_sql_draft(&self, board: &str) -> bool {
        cfg!(all(
            target_os = "linux",
            feature = "native-basic-dashboard-drawer"
        )) && board != crate::dashboards::DEFAULT_DASHBOARD_ID
            && self
                .dashboard_store
                .resolve_native_dashboard_board(board)
                .is_ok_and(|found| found.is_some_and(|found| found.id == board))
    }

    fn save_native_basic_dashboard_sql_draft(
        &mut self,
        lease: &datazen_ui_api::native_dashboard_widget_edit::LeaseId,
        title: &str,
        query: &str,
    ) -> Result<u64, String> {
        #[cfg(all(target_os = "linux", feature = "native-basic-dashboard-drawer"))]
        {
            return self.commit_basic_dashboard_sql_draft(lease, title, query);
        }
        #[cfg(not(all(target_os = "linux", feature = "native-basic-dashboard-drawer")))]
        {
            let _ = (lease, title, query);
            Err(datazen_ui_api::DESKTOP_NOT_IMPLEMENTED.into())
        }
    }

    fn prepare_native_basic_dashboard_sql_draft(
        &mut self,
        board_id: &str,
    ) -> Result<
        datazen_ui_api::native_dashboard_widget_edit::LeaseId,
        datazen_ui_api::native_dashboard_widget_edit::Error,
    > {
        use datazen_ui_api::native_dashboard_widget_edit::Error;
        if self.basic_dashboard_sql_preflight.is_some() {
            return Err(Error::Refused);
        }
        #[cfg(all(target_os = "linux", feature = "native-basic-dashboard-drawer"))]
        if board_id != crate::dashboards::DEFAULT_DASHBOARD_ID {
            return self.prepare_selected_basic_dashboard_sql_draft(board_id);
        }
        let board = self
            .dashboard_store
            .stock_add_lease(board_id)
            .map_err(|_| Error::Unavailable)?;
        self.prepare_basic_dashboard_sql_draft_for_lease(board)
    }

    fn native_basic_dashboard_sql_databases(
        &self,
        lease: &datazen_ui_api::native_dashboard_widget_edit::LeaseId,
    ) -> Option<datazen_ui_api::native_dashboard_sql_add::DatabaseOptions> {
        self.basic_dashboard_sql_preflight
            .as_ref()
            .filter(|draft| &draft.lease == lease)
            .map(|draft| draft.databases.clone())
    }

    fn select_native_basic_dashboard_sql_database(
        &mut self,
        lease: &datazen_ui_api::native_dashboard_widget_edit::LeaseId,
        database: &str,
    ) -> bool {
        let Some(draft) = self.basic_dashboard_sql_preflight.as_mut().filter(|draft| {
            &draft.lease == lease && draft.databases.names.iter().any(|name| name == database)
        }) else {
            return false;
        };
        draft.databases.default = Some(database.to_owned());
        true
    }

    fn native_basic_dashboard_sql_draft_current(
        &self,
        lease: &datazen_ui_api::native_dashboard_widget_edit::LeaseId,
    ) -> bool {
        let Some(draft) = self
            .basic_dashboard_sql_preflight
            .as_ref()
            .filter(|draft| &draft.lease == lease)
        else {
            return false;
        };
        let Ok(live) = self.session.lock() else {
            return false;
        };
        let owner = QueuedSqlAdmission::snapshot(&live);
        let Some(namespace) = draft.databases.default.as_ref() else {
            return false;
        };
        let current_namespace = live
            .dashboard_databases
            .contains(namespace)
            .then_some(namespace.as_str());
        same_basic_dashboard_sql_source(
            &draft.session,
            namespace,
            draft.profile_revision,
            owner.as_ref(),
            current_namespace,
            self.profiles.revision_of(&draft.session.connection),
        ) && self.dashboard_store.stock_add_board(&draft.board).is_ok()
    }

    fn cancel_native_basic_dashboard_sql_draft(
        &mut self,
        lease: &datazen_ui_api::native_dashboard_widget_edit::LeaseId,
    ) {
        if self
            .basic_dashboard_sql_preflight
            .as_ref()
            .is_some_and(|draft| &draft.lease == lease)
        {
            self.basic_dashboard_sql_preflight = None;
        }
    }
}
