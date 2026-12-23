use datazen::dashboard::application::create::create_widget_from_sql;
use datazen::dashboard::domain::types::{ChartConfig, DashboardWidget};
use datazen_ui_api::{
    NativeDashboardCaptureError, NativeDashboardQueryRefresh, NativeQueryArtifact,
};

use super::*;
use datazen_ui_api::{
    NativeDashboardQueryRunScope as Scope, NativeDashboardQueryRunStatus as Status,
    NativeDashboardQueryRunSummary as Summary,
};
use sha2::{Digest, Sha256};

const MAX_RUNS: usize = 50;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RetainedRun {
    execution: String,
    observed_at_ms: i64,
    result: RunResult,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    alert: Option<(bool, f64)>,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum RunResult {
    Succeeded(NativeQueryArtifact),
    SqlError,
    Timeout,
}

fn stock_scope(doc: &DashboardDocument, row: &WidgetRecord) -> Option<Scope> {
    if row.view_mode != "chart"
        || doc.query_captures.iter().any(|cap| cap.widget_id == row.id)
        || doc
            .pending_query_reports
            .iter()
            .any(|pending| pending.widget_id == row.id)
        || doc
            .workflow_captures
            .iter()
            .any(|cap| cap.widget_id == row.id)
    {
        return None;
    }
    let board = doc
        .dashboards
        .iter()
        .find(|board| board.id == row.dashboard_id)?;
    let seal = serde_json::to_vec(&(
        "rune-monitor-run-scope-v1",
        &board.id,
        &board.created_at,
        &row.id,
        &row.workflow_id,
        &row.created_at,
    ))
    .ok()?;
    Some(Scope::from_host_revision(format!(
        "{:x}",
        Sha256::digest(seal)
    )))
}

fn projection_error(
    error: datazen_ui_api::NativeDashboardQueryChartConfigUpdateError,
) -> NativeDashboardCaptureError {
    if matches!(
        error,
        datazen_ui_api::NativeDashboardQueryChartConfigUpdateError::Stale
    ) {
        NativeDashboardCaptureError::IdentityMismatch
    } else {
        NativeDashboardCaptureError::Unavailable
    }
}
fn disk_error(
    error: datazen_ui_api::native_dashboard_board_rename::Error,
) -> NativeDashboardCaptureError {
    if matches!(
        error,
        datazen_ui_api::native_dashboard_board_rename::Error::CatalogChanged
    ) {
        NativeDashboardCaptureError::IdentityMismatch
    } else {
        NativeDashboardCaptureError::Unavailable
    }
}
impl DashboardQueryCapture {
    fn valid_runs(&self) -> bool {
        let mut seen = std::collections::HashSet::new();
        self.runs.len() <= MAX_RUNS
            && self.runs.iter().all(|r| {
                !r.execution.is_empty()
                    && r.execution.len() <= 256
                    && seen.insert(&r.execution)
                    && r.execution != self.source.execution_id
                    && r.observed_at_ms > 0
                    && match &r.result {
                        RunResult::Succeeded(s) => {
                            valid_query_source(s)
                                && s.execution_id == r.execution
                                && s.statement_index == 0
                        }
                        _ => true,
                    }
            })
    }
    pub(super) fn config_projection(&self) -> Self {
        Self {
            incarnation: None,
            runs: Vec::new(),
            board_id: self.board_id.clone(),
            widget_id: self.widget_id.clone(),
            workflow_id: self.workflow_id.clone(),
            source: self.source.clone(),
            refreshed_source: self.refreshed_source.clone(),
            refresh_binding: self.refresh_binding.clone(),
        }
    }
    pub(super) fn scope(&self, doc: &DashboardDocument) -> Option<Scope> {
        self.lifetime_binding(doc).map(Scope::from_host_revision)
    }
    pub(super) fn lifetime_binding(&self, doc: &DashboardDocument) -> Option<String> {
        let board = doc
            .dashboards
            .iter()
            .find(|b| b.id == self.board_id && b.enabled)?;
        let widget = doc.widgets.iter().find(|w| {
            w.id == self.widget_id
                && w.dashboard_id == board.id
                && w.workflow_id == self.workflow_id
                && w.view_mode == "chart"
        })?;
        let bytes = serde_json::to_vec(&(
            "datazen-query-widget-lifetime-v1",
            &board.id,
            &board.created_at,
            &widget.id,
            &widget.created_at,
            &self.workflow_id,
            &self.source.execution_id,
            &self.source.artifact_id,
            &self.incarnation,
        ))
        .ok()?;
        Some(format!("{:x}", Sha256::digest(bytes)))
    }
}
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
        super::native_chart_config::verified_document(&raw, &guard).map_err(projection_error)?;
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
                && super::native_chart_config::revision(row, capture).as_ref() == Some(revision))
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
            let display = super::native_chart_config::retained_display(row, capture, d);
            Some(
                row.chart_config_json
                    .as_deref()
                    .and_then(|config| serde_json::from_str(config).ok())
                    .map(|config| (config, display)),
            )
        })
    }
}

/// Retain exact artifact identities. The existing artifact repository owns
/// the result payload, ACL and retention, including across process restarts.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DashboardQueryCapture {
    pub(super) board_id: String,
    pub(super) widget_id: String,
    pub(super) workflow_id: String,
    source: NativeQueryArtifact,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refreshed_source: Option<NativeQueryArtifact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) refresh_binding: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    runs: Vec<RetainedRun>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    incarnation: Option<String>,
}

pub(crate) struct QueryRefreshRecord {
    pub attachment: NativeQueryArtifact,
    pub displayed_source: NativeQueryArtifact,
    pub binding: Option<String>,
    last_run: Option<String>,
    pub(crate) alert: Option<datazen::dashboard::domain::types::AlertRule>,
    lifetime: Scope,
}

impl DashboardQueryCapture {
    pub(super) fn is_valid(&self) -> bool {
        self.incarnation
            .as_ref()
            .is_none_or(|id| uuid::Uuid::parse_str(id).is_ok())
            && self.valid_runs()
            && valid_query_source(&self.source)
            && self.source.row_count > 0
            && self
                .refreshed_source
                .as_ref()
                .is_none_or(|source| valid_query_source(source) && source.statement_index == 0)
            && self.refresh_binding.as_ref().is_none_or(|binding| {
                binding.len() == 64 && binding.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
    }

    pub(super) fn displayed_source(&self) -> &NativeQueryArtifact {
        self.refreshed_source.as_ref().unwrap_or(&self.source)
    }

    fn matches(&self, request: &NativeDashboardQueryRefresh) -> bool {
        self.board_id == request.board_id
            && self.widget_id == request.widget_id
            && self.workflow_id == request.workflow_id
    }
}

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
#[derive(Clone)]
pub(crate) struct CapturedAddSource {
    pub(crate) board: String,
    pub(crate) board_name: String,
    pub(crate) widget: String,
    pub(crate) title: String,
    pub(crate) workflow: String,
    pub(crate) artifact: NativeQueryArtifact,
    pub(crate) refresh_binding: String,
    pub(crate) scope: Scope,
    pub(crate) revision: datazen_ui_api::NativeDashboardQueryChartConfigRevision,
}

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
impl FileDashboardStore {
    pub(crate) fn captured_add_sources(
        &self,
        lease: &super::native_widget_edit::ReportLease,
    ) -> Result<Vec<CapturedAddSource>, datazen_ui_api::native_dashboard_widget_edit::Error> {
        use datazen_ui_api::native_dashboard_widget_edit::Error;
        let doc = self.state.lock().map_err(|_| Error::Unavailable)?;
        super::native_widget_edit::verified(&lease.raw, &doc)?;
        if !Self::catalog_is_valid(&doc) || doc.query_captures.len() > 128 {
            return Err(Error::Refused);
        }
        Ok(doc
            .query_captures
            .iter()
            .filter_map(|c| {
                let board = doc
                    .dashboards
                    .iter()
                    .find(|b| b.id == c.board_id && b.enabled)?;
                let row = doc.widgets.iter().find(|w| {
                    w.id == c.widget_id
                        && w.dashboard_id == board.id
                        && w.workflow_id == c.workflow_id
                        && w.enabled
                        && w.view_mode == "chart"
                        && w.refresh_mode == "manual"
                        && w.refresh_sec.is_none()
                })?;
                let source = c.displayed_source();
                if source.row_count == 0 || source.row_count > 1000 || source.statement_index != 0 {
                    return None;
                }
                Some(CapturedAddSource {
                    board: board.id.clone(),
                    board_name: board.name.clone(),
                    widget: row.id.clone(),
                    title: row.title.clone(),
                    workflow: c.workflow_id.clone(),
                    artifact: source.clone(),
                    refresh_binding: c.refresh_binding.clone()?,
                    scope: c.scope(&doc)?,
                    revision: super::native_chart_config::revision(row, c)?,
                })
            })
            .collect())
    }

    pub(crate) fn commit_captured_query_add(
        &self,
        lease: super::native_widget_edit::ReportLease,
        source: &CapturedAddSource,
        title: &str,
        eligible: impl FnOnce() -> bool,
    ) -> Result<String, datazen_ui_api::native_dashboard_widget_edit::Error> {
        use super::native_widget_edit::{append_report_row, error, verified};
        use datazen_ui_api::native_dashboard_widget_edit::{validate_title, Error};
        validate_title(title)?;
        let mut doc = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !self.known_board_shape || !Self::catalog_is_valid(&doc) {
            return Err(Error::Refused);
        }
        verified(&lease.raw, &doc)?;
        let old = doc
            .query_captures
            .iter()
            .find(|c| {
                c.board_id == source.board
                    && c.widget_id == source.widget
                    && c.workflow_id == source.workflow
                    && c.displayed_source() == &source.artifact
                    && c.refresh_binding.as_deref() == Some(source.refresh_binding.as_str())
                    && c.scope(&doc).as_ref() == Some(&source.scope)
            })
            .ok_or(Error::Stale)?;
        let old_row = doc
            .widgets
            .iter()
            .find(|w| {
                w.dashboard_id == old.board_id
                    && w.id == old.widget_id
                    && w.workflow_id == old.workflow_id
            })
            .ok_or(Error::Stale)?;
        if super::native_chart_config::revision(old_row, old).as_ref() != Some(&source.revision) {
            return Err(Error::Stale);
        }
        let record = doc
            .dashboards
            .iter()
            .find(|b| b.id == lease.board && b.enabled)
            .ok_or(Error::Stale)?;
        let mut rows: Vec<_> = doc
            .widgets
            .iter()
            .filter(|w| w.dashboard_id == record.id)
            .collect();
        rows.sort_by_key(|w| w.sort_order);
        let order = rows
            .last()
            .map_or(Some(0), |w| w.sort_order.checked_add(1))
            .ok_or(Error::Refused)?;
        let siblings = rows
            .into_iter()
            .map(dashboard_rules::widget_from_record)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| Error::Refused)?;
        if siblings.iter().any(|w| {
            w.layout
                .y
                .checked_add(w.layout.h)
                .and_then(|y| y.checked_add(4))
                .is_none()
        }) {
            return Err(Error::Refused);
        }
        let board = dashboard_rules::dashboard_from_record(record, siblings);
        // An actual new report with its own scope. Do not inherit any run records,
        // run IDs, editable mappings, alert/refresh settings or arbitrary chart SQL.
        let widget = visible_workflow_widget(
            &board,
            &source.workflow,
            title.trim().into(),
            ViewMode::Chart,
            None,
        );
        let mut row = dashboard_rules::widget_to_record(&widget, &board.id, order);
        row.chart_config_json = old_row.chart_config_json.clone();
        let capture = DashboardQueryCapture {
            board_id: board.id.clone(),
            widget_id: widget.id.clone(),
            workflow_id: source.workflow.clone(),
            source: source.artifact.clone(),
            refreshed_source: None,
            refresh_binding: Some(source.refresh_binding.clone()),
            runs: vec![],
            incarnation: Some(uuid::Uuid::new_v4().to_string()),
        };
        let disk = append_report_row(&lease.raw, "widgets", &row)?;
        let disk = append_report_row(disk.get().as_bytes(), "query_captures", &capture)?;
        let mut candidate = doc.clone();
        candidate.widgets.push(row);
        candidate.query_captures.push(capture);
        if !Self::catalog_is_valid(&candidate) {
            return Err(Error::Refused);
        }
        verified(disk.get().as_bytes(), &candidate)?;
        self.publish_checked_document(
            &lease.original,
            &lease.raw,
            &lease.metadata,
            &disk,
            eligible,
        )
        .map_err(error)?;
        *doc = candidate;
        Ok(widget.id)
    }
}

fn valid_query_source(source: &NativeQueryArtifact) -> bool {
    !source.execution_id.is_empty()
        && !source.artifact_id.is_empty()
        && (source.row_count == 0 || !source.columns.is_empty())
        && source.writable_keys.is_empty()
}

impl FileDashboardStore {
    #[allow(clippy::too_many_arguments)] // Exact source, display and execution recipe cross this boundary.
    pub(crate) fn bind_query_chart(
        &self,
        registry: &WorkflowRegistry,
        target: NativeWorkflowDashboardTarget,
        mut source: NativeQueryArtifact,
        connection: &str,
        sql: &str,
        title: &str,
        config: ChartConfig,
        database: Option<String>,
        refresh_binding: String,
    ) -> Result<NativeWorkflowDashboardBinding, NativeWorkflowDashboardBindError> {
        use NativeWorkflowDashboardBindError as Error;

        if !self.known_board_shape {
            return Err(Error::InvalidCatalog);
        }
        let mut current = self.state.lock().map_err(|_| Error::PersistFailed)?;
        if !Self::catalog_is_valid(&current) {
            return Err(Error::InvalidCatalog);
        }
        let board = match target {
            NativeWorkflowDashboardTarget::Existing { id } => {
                let row = current
                    .dashboards
                    .iter()
                    .find(|board| board.id == id)
                    .ok_or(Error::BoardNotFound)?;
                let mut widgets = current
                    .widgets
                    .iter()
                    .filter(|widget| widget.dashboard_id == id)
                    .collect::<Vec<_>>();
                widgets.sort_by_key(|widget| widget.sort_order);
                let widgets = widgets
                    .into_iter()
                    .map(dashboard_rules::widget_from_record)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| Error::InvalidCatalog)?;
                dashboard_rules::dashboard_from_record(row, widgets)
            }
            NativeWorkflowDashboardTarget::New { name } => {
                let name = name.trim();
                if name.is_empty() {
                    return Err(Error::InvalidBoardName);
                }
                empty_dashboard(&uuid::Uuid::new_v4().to_string(), name)
            }
        };
        if board
            .widgets
            .iter()
            .any(|widget| widget.layout.y.checked_add(widget.layout.h).is_none())
        {
            return Err(Error::InvalidCatalog);
        }
        let board_id = board.id.clone();
        let scope = host_scope();
        let stage = StagedQueryWidget {
            board,
            workflow: Mutex::new(None),
            dashboard: Mutex::new(None),
            registry,
            database,
        };
        let created = futures_executor::block_on(create_widget_from_sql(
            &scope,
            &stage,
            &board_id,
            connection,
            sql,
            Some(title.to_owned()),
            ViewMode::Chart,
            Some(config),
        ))
        .map_err(|_| Error::PersistFailed)?;
        let definition = stage
            .workflow
            .into_inner()
            .ok()
            .flatten()
            .ok_or(Error::PersistFailed)?;
        let board = stage
            .dashboard
            .into_inner()
            .ok()
            .flatten()
            .ok_or(Error::PersistFailed)?;
        let mut candidate = current.clone();
        let widget_id = created.widget.id.clone();
        if candidate.widgets.iter().any(|row| row.id == widget_id) {
            return Err(Error::CatalogChanged);
        }
        let order = candidate
            .widgets
            .iter()
            .filter(|row| row.dashboard_id == board.id)
            .map(|row| row.sort_order)
            .max()
            .map_or(Some(0), |last| last.checked_add(1))
            .ok_or(Error::InvalidCatalog)?;
        let mut row = dashboard_rules::dashboard_to_record(&board);
        row.updated_at = chrono::Utc::now().to_rfc3339();
        if let Some(existing) = candidate
            .dashboards
            .iter_mut()
            .find(|row| row.id == board.id)
        {
            *existing = row;
        } else {
            candidate.dashboards.push(row);
        }
        candidate.widgets.push(dashboard_rules::widget_to_record(
            &created.widget,
            &board.id,
            order,
        ));
        // Writable-mapping data belongs to the original result session.
        source.writable_keys.clear();
        candidate.query_captures.push(DashboardQueryCapture {
            board_id: board.id.clone(),
            widget_id: widget_id.clone(),
            workflow_id: definition.id.clone(),
            source,
            incarnation: Some(uuid::Uuid::new_v4().to_string()),
            runs: Vec::new(),
            refreshed_source: None,
            refresh_binding: Some(refresh_binding),
        });
        if !Self::catalog_is_valid(&candidate) {
            return Err(Error::InvalidCatalog);
        }
        futures_executor::block_on(registry.save(&scope, &definition))
            .map_err(|_| Error::WorkflowStoreUnavailable)?;
        if let Err(error) = self.publish_workflow_binding(&current, &candidate) {
            if futures_executor::block_on(registry.delete(&scope, &definition.id)).is_err() {
                tracing::error!("could not clean up an unpublished dashboard recipe");
            }
            return Err(error);
        }
        *current = candidate;
        Ok(NativeWorkflowDashboardBinding {
            board: NativeDashboardBoard {
                id: board.id,
                name: board.name,
            },
            widget_id,
        })
    }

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
        let revision = super::native_chart_config::revision(row, capture);
        let display = super::native_chart_config::retained_display(row, capture, &current);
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

    pub(crate) fn query_refresh_record(
        &self,
        request: &NativeDashboardQueryRefresh,
    ) -> Result<QueryRefreshRecord, NativeDashboardCaptureError> {
        use NativeDashboardCaptureError as Error;
        let current = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !self.known_board_shape || !Self::catalog_is_valid(&current) {
            return Err(Error::Unavailable);
        }
        let (_, raw, _) = self.rename_disk_snapshot(false).map_err(disk_error)?;
        super::native_chart_config::verified_document(&raw, &current).map_err(projection_error)?;
        let capture = current
            .query_captures
            .iter()
            .find(|capture| capture.matches(request))
            .ok_or(Error::IdentityMismatch)?;
        let widget = current
            .widgets
            .iter()
            .find(|widget| widget.id == request.widget_id && widget.enabled)
            .ok_or(Error::PermissionDenied)?;
        if !current
            .dashboards
            .iter()
            .any(|board| board.id == request.board_id && board.enabled)
        {
            return Err(Error::PermissionDenied);
        }
        Ok(QueryRefreshRecord {
            attachment: capture.source.clone(),
            displayed_source: capture.displayed_source().clone(),
            binding: capture.refresh_binding.clone(),
            last_run: capture.runs.last().map(|run| run.execution.clone()),
            alert: widget
                .alert_json
                .as_ref()
                .and_then(|json| serde_json::from_str(json).ok()),
            lifetime: capture.scope(&current).ok_or(Error::IdentityMismatch)?,
        })
    }

    #[cfg(test)]
    pub(crate) fn update_query_refresh(
        &self,
        request: &NativeDashboardQueryRefresh,
        previous: &QueryRefreshRecord,
        source: NativeQueryArtifact,
        binding: String,
    ) -> Result<(), NativeDashboardCaptureError> {
        self.update_query_refresh_with_alert(request, previous, source, binding, None)
    }

    pub(crate) fn update_query_refresh_with_alert(
        &self,
        request: &NativeDashboardQueryRefresh,
        previous: &QueryRefreshRecord,
        source: NativeQueryArtifact,
        binding: String,
        alert: Option<(bool, f64)>,
    ) -> Result<(), NativeDashboardCaptureError> {
        let execution = source.execution_id.clone();
        self.commit_query_run(
            request,
            previous,
            execution,
            RunResult::Succeeded(source),
            binding,
            alert,
        )
    }

    pub(crate) fn commit_query_failure(
        &self,
        request: &NativeDashboardQueryRefresh,
        previous: &QueryRefreshRecord,
        execution: String,
        timeout: bool,
        binding: String,
    ) -> Result<(), NativeDashboardCaptureError> {
        self.commit_query_run(
            request,
            previous,
            execution,
            if timeout {
                RunResult::Timeout
            } else {
                RunResult::SqlError
            },
            binding,
            None,
        )
    }

    fn commit_query_run(
        &self,
        request: &NativeDashboardQueryRefresh,
        previous: &QueryRefreshRecord,
        execution: String,
        result: RunResult,
        binding: String,
        alert: Option<(bool, f64)>,
    ) -> Result<(), NativeDashboardCaptureError> {
        use serde_json::value::{to_raw_value, RawValue};
        use NativeDashboardCaptureError as Error;
        let mut current = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !self.known_board_shape || !Self::catalog_is_valid(&current) {
            return Err(Error::Unavailable);
        }
        let index = current
            .query_captures
            .iter()
            .position(|c| c.matches(request))
            .ok_or(Error::IdentityMismatch)?;
        let mut capture = current.query_captures[index].clone();
        let row = current
            .widgets
            .iter()
            .find(|row| row.id == request.widget_id && row.enabled)
            .ok_or(Error::PermissionDenied)?;
        let current_rule = row
            .alert_json
            .as_ref()
            .and_then(|json| serde_json::from_str(json).ok());
        if previous.alert != current_rule {
            return Err(Error::IdentityMismatch);
        }
        if capture.scope(&current).as_ref() != Some(&previous.lifetime)
            || capture.source != previous.attachment
            || capture.displayed_source() != &previous.displayed_source
            || capture.refresh_binding != previous.binding
            || capture.runs.last().map(|r| &r.execution) != previous.last_run.as_ref()
            || capture.runs.iter().any(|r| r.execution == execution)
            || execution == capture.source.execution_id
        {
            return Err(Error::IdentityMismatch);
        }
        let (original, raw, permissions) = self.rename_disk_snapshot(true).map_err(disk_error)?;
        let mut disk = super::native_chart_config::verified_document(&raw, &current)
            .map_err(projection_error)?;
        let mut captures: Vec<Box<RawValue>> =
            serde_json::from_str(disk.get("query_captures").ok_or(Error::Unavailable)?.get())
                .map_err(|_| Error::Unavailable)?;
        let entry = captures.get_mut(index).ok_or(Error::IdentityMismatch)?;
        let mut fields =
            super::native_chart_config::raw_fields(entry.get()).map_err(|_| Error::Unavailable)?;
        if let RunResult::Succeeded(source) = &result {
            fields.insert(
                "refreshedSource".into(),
                to_raw_value(source).map_err(|_| Error::Unavailable)?,
            );
            fields.insert(
                "refreshBinding".into(),
                to_raw_value(&binding).map_err(|_| Error::Unavailable)?,
            );
            capture.refreshed_source = Some(source.clone());
            capture.refresh_binding = Some(binding);
        }
        if capture.runs.len() == MAX_RUNS {
            capture.runs.remove(0);
        }
        capture.runs.push(RetainedRun {
            execution,
            observed_at_ms: chrono::Utc::now().timestamp_millis(),
            result,
            alert,
        });
        if !capture.is_valid() {
            return Err(Error::IdentityMismatch);
        }
        let mut raw_runs: Vec<Box<RawValue>> = match fields.get("runs") {
            Some(rows) => serde_json::from_str(rows.get()).map_err(|_| Error::Unavailable)?,
            None => Vec::new(),
        };
        if raw_runs.len() == MAX_RUNS {
            raw_runs.remove(0);
        }
        raw_runs.push(
            to_raw_value(capture.runs.last().ok_or(Error::Unavailable)?)
                .map_err(|_| Error::Unavailable)?,
        );
        fields.insert(
            "runs".into(),
            to_raw_value(&raw_runs).map_err(|_| Error::Unavailable)?,
        );
        *entry = to_raw_value(&fields).map_err(|_| Error::Unavailable)?;
        disk.insert(
            "query_captures".into(),
            to_raw_value(&captures).map_err(|_| Error::Unavailable)?,
        );
        self.publish_renamed_document(&original, &raw, &permissions, &disk)
            .map_err(disk_error)?;
        current.query_captures[index] = capture;
        Ok(())
    }
}

/// Stage the two records generated by the domain before publishing a board.
struct StagedQueryWidget<'a> {
    board: Dashboard,
    workflow: Mutex<Option<WorkflowDefinition>>,
    dashboard: Mutex<Option<Dashboard>>,
    registry: &'a WorkflowRegistry,
    database: Option<String>,
}

#[async_trait]
impl WidgetCreationHost for StagedQueryWidget<'_> {
    fn dashboard(&self, _: &OrganizationScope, id: &str) -> Result<Dashboard, String> {
        if id != self.board.id {
            return Err("The dashboard target changed.".into());
        }
        Ok(self.board.clone())
    }

    fn save_dashboard(&self, _: &OrganizationScope, dashboard: Dashboard) -> Result<(), String> {
        if dashboard.id != self.board.id {
            return Err("The dashboard target changed.".into());
        }
        *self
            .dashboard
            .lock()
            .map_err(|_| "The dashboard is unavailable.")? = Some(dashboard);
        Ok(())
    }

    fn workflow_summary(
        &self,
        scope: &OrganizationScope,
        id: &str,
    ) -> Result<(String, WorkflowVisibility), String> {
        self.registry
            .store()
            .get_workflow(scope, id)?
            .map(|record| (record.name, record.visibility))
            .ok_or_else(|| "The workflow is unavailable.".into())
    }

    async fn workflow(&self, scope: &OrganizationScope, id: &str) -> Option<WorkflowDefinition> {
        self.registry.get(scope, id).await
    }

    async fn save_workflow(
        &self,
        _: &OrganizationScope,
        workflow: &WorkflowDefinition,
    ) -> Result<(), String> {
        let mut workflow = workflow.clone();
        workflow.database.clone_from(&self.database);
        *self
            .workflow
            .lock()
            .map_err(|_| "The workflow is unavailable.")? = Some(workflow);
        Ok(())
    }
}
