//! Authorized current/captured result, chart and report-monitor reads.

use super::*;
use datazen::dashboard::domain::types::DashboardWidget;

impl FileDashboardStore {
    fn read_run_capture<T>(
        &self,
        f: impl FnOnce(&DashboardDocument) -> Option<T>,
    ) -> Result<T, NativeDashboardCaptureError> {
        use NativeDashboardCaptureError as Error;
        let guard = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !self.known_board_shape || !Self::catalog_is_valid(&guard) {
            return Err(Error::Unavailable);
        }
        let (_, raw, _) = self.rename_disk_snapshot(false).map_err(disk_error)?;
        super::super::native_chart_config::verified_document(&raw, &guard).map_err(projection_error)?;
        f(&guard).ok_or(Error::IdentityMismatch)
    }
    pub(crate) fn query_view_is_current(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
        scope: &Scope,
        revision: &datazen_ui_api::NativeDashboardQueryChartConfigRevision,
    ) -> bool {
        !matches!(
            self.query_view_state(board, widget, workflow, scope, revision),
            datazen_ui_api::NativeDashboardQueryViewState::Unknown
        )
    }

    pub(crate) fn query_view_state(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
        scope: &Scope,
        revision: &datazen_ui_api::NativeDashboardQueryChartConfigRevision,
    ) -> datazen_ui_api::NativeDashboardQueryViewState {
        use datazen_ui_api::NativeDashboardQueryViewState as View;
        self.read_run_capture(|d| {
            let capture = d.query_captures.iter().find(|c| {
                c.board_id == board && c.widget_id == widget && c.workflow_id == workflow
            })?;
            let row = d
                .widgets
                .iter()
                .find(|w| w.dashboard_id == board && w.id == widget && w.workflow_id == workflow)?;
            (capture.scope(d).as_ref() == Some(scope)
                && super::super::native_chart_config::revision(row, capture).as_ref() == Some(revision))
            .then(|| match capture.runs.last().map(|r| &r.result) {
                Some(RunResult::Succeeded(_))
                    if capture
                        .runs
                        .last()
                        .and_then(|run| run.alert)
                        .is_some_and(|(fired, _)| fired) =>
                {
                    View::Alert
                }
                None | Some(RunResult::Succeeded(_)) => View::Ready,
                Some(RunResult::SqlError) => View::SqlError,
                Some(RunResult::Timeout) => View::Timeout,
            })
        })
        .unwrap_or(View::Unknown)
    }

    pub(crate) fn query_run_scope(&self, b: &str, w: &str, wf: &str) -> Option<Scope> {
        let d = self.state.lock().ok()?;
        if !self.known_board_shape {
            return None;
        }
        let mut matching = d
            .query_captures
            .iter()
            .filter(|c| c.board_id == b && c.widget_id == w && c.workflow_id == wf);
        let capture = matching.next()?;
        if matching.next().is_some() {
            return None;
        }
        capture.scope(&d)
    }
    pub(crate) fn query_run_index(
        &self,
        scope: &Scope,
    ) -> Result<Vec<Summary>, NativeDashboardCaptureError> {
        self.read_run_capture(|d| {
            Some(
                d.query_captures
                    .iter()
                    .find(|c| c.scope(d).as_ref() == Some(scope))?
                    .runs
                    .iter()
                    .rev()
                    .map(|r| Summary {
                        run_id: r.execution.clone(),
                        observed_at_ms: r.observed_at_ms,
                        status: match &r.result {
                            RunResult::Succeeded(_) => Status::Succeeded,
                            RunResult::SqlError => Status::SqlError,
                            RunResult::Timeout => Status::Timeout,
                        },
                    })
                    .collect(),
            )
        })
    }
    pub(crate) fn query_run_result(
        &self,
        scope: &Scope,
        id: &str,
    ) -> Result<RunResult, NativeDashboardCaptureError> {
        self.read_run_capture(|d| {
            Some(
                d.query_captures
                    .iter()
                    .find(|c| c.scope(d).as_ref() == Some(scope))?
                    .runs
                    .iter()
                    .find(|r| r.execution == id)?
                    .result
                    .clone(),
            )
        })
    }
    /// Projection only: after reading the captured payload, verify it remains
    /// the exact selected run and sample that card's current display settings.
    pub(crate) fn query_run_current_chart_config(
        &self,
        scope: &Scope,
        id: &str,
        source: &NativeQueryArtifact,
    ) -> Result<
        Option<(
            datazen_ui_api::ChartConfig,
            datazen_ui_api::native_dashboard_workflow_widget::ProjectionDisplay,
        )>,
        NativeDashboardCaptureError,
    > {
        self.read_run_capture(|d| {
            let capture = d
                .query_captures
                .iter()
                .find(|c| c.scope(d).as_ref() == Some(scope))?;
            let run = capture.runs.iter().find(|run| run.execution == id)?;
            if !matches!(&run.result, RunResult::Succeeded(retained) if retained == source) {
                return None;
            }
            let row = d.widgets.iter().find(|row| {
                row.enabled
                    && row.id == capture.widget_id
                    && row.dashboard_id == capture.board_id
                    && row.workflow_id == capture.workflow_id
            })?;
            let display = super::super::native_chart_config::retained_display(row, capture, d);
            Some(
                row.chart_config_json
                    .as_deref()
                    .and_then(|config| serde_json::from_str(config).ok())
                    .map(|config| (config, display)),
            )
        })
    }
}

impl FileDashboardStore {
    pub(crate) fn query_chart(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
    ) -> Result<
        (
            NativeQueryArtifact,
            datazen_ui_api::ChartConfig,
            Option<datazen_ui_api::NativeDashboardQueryChartConfigRevision>,
            datazen_ui_api::native_dashboard_workflow_widget::ProjectionDisplay,
        ),
        NativeDashboardCaptureError,
    > {
        use NativeDashboardCaptureError as Error;

        let current = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !self.known_board_shape || !Self::catalog_is_valid(&current) {
            return Err(Error::Unavailable);
        }
        let capture = current
            .query_captures
            .iter()
            .find(|link| {
                link.board_id == board && link.widget_id == widget && link.workflow_id == workflow
            })
            .ok_or(Error::IdentityMismatch)?;
        let row = current
            .widgets
            .iter()
            .find(|row| {
                row.id == widget && row.dashboard_id == board && row.workflow_id == workflow
            })
            .ok_or(Error::Unavailable)?;
        let config = row
            .chart_config_json
            .as_deref()
            .and_then(|config| serde_json::from_str(config).ok())
            .ok_or(Error::Unavailable)?;
        let revision = super::super::native_chart_config::revision(row, capture);
        let display = super::super::native_chart_config::retained_display(row, capture, &current);
        Ok((
            capture.displayed_source().clone(),
            config,
            revision,
            display,
        ))
    }
    pub(crate) fn latest_query_alert(
        &self,
        request: &NativeDashboardQueryRefresh,
    ) -> Option<(
        String,
        datazen::dashboard::domain::types::WidgetRunStatus,
        Option<(bool, f64)>,
    )> {
        use datazen::dashboard::domain::types::WidgetRunStatus as Status;
        self.read_run_capture(|doc| {
            let run = doc
                .query_captures
                .iter()
                .find(|capture| capture.matches(request))?
                .runs
                .last()?;
            let status = match run.result {
                RunResult::Succeeded(_) => Status::Ok,
                RunResult::SqlError => Status::Error,
                RunResult::Timeout => Status::Timeout,
            };
            Some((run.execution.clone(), status, run.alert))
        })
        .ok()
    }

    pub(crate) fn monitored_widget(
        &self,
        board: &str,
        widget: &str,
    ) -> Option<(Dashboard, DashboardWidget, String)> {
        self.read_run_capture(|doc| {
            let board = doc.dashboards.iter().find(|row| row.id == board)?;
            let row = doc
                .widgets
                .iter()
                .find(|row| row.dashboard_id == board.id && row.id == widget)?;
            let widget = dashboard_rules::widget_from_record(row).ok()?;
            Some((
                dashboard_rules::dashboard_from_record(board, vec![]),
                widget,
                row.created_at.clone(),
            ))
        })
        .ok()
    }

    pub(crate) fn scheduled_stock_scope(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
    ) -> Option<Scope> {
        self.read_run_capture(|doc| {
            let row = doc.widgets.iter().find(|row| {
                row.dashboard_id == board && row.id == widget && row.workflow_id == workflow
            })?;
            stock_scope(doc, row)
        })
        .ok()
    }

    pub(crate) fn monitored_scope_target(&self, scope: &Scope) -> Option<(String, String, String)> {
        self.read_run_capture(|doc| {
            if let Some(capture) = doc
                .query_captures
                .iter()
                .find(|capture| capture.scope(doc).as_ref() == Some(scope))
            {
                return Some((
                    capture.board_id.clone(),
                    capture.widget_id.clone(),
                    capture.workflow_id.clone(),
                ));
            }
            let row = doc
                .widgets
                .iter()
                .find(|row| stock_scope(doc, row).as_ref() == Some(scope))?;
            Some((
                row.dashboard_id.clone(),
                row.id.clone(),
                row.workflow_id.clone(),
            ))
        })
        .ok()
    }

    pub(crate) fn reports_to_refresh_on_open(&self, board: &str) -> Vec<String> {
        self.read_run_capture(|doc| {
            doc.dashboards
                .iter()
                .find(|row| row.id == board && row.enabled && !row.refresh_paused)?;
            Some(
                doc.widgets
                    .iter()
                    .filter(|widget| {
                        widget.dashboard_id == board
                            && widget.enabled
                            && widget.refresh_mode == "onOpen"
                            && !doc.query_captures.iter().any(|capture| {
                                capture.widget_id == widget.id && !capture.runs.is_empty()
                            })
                    })
                    .map(|widget| widget.id.clone())
                    .collect(),
            )
        })
        .unwrap_or_default()
    }
}
