//! Identity, scope, and persistence vocabulary for retained Query captures.
mod capture_binding;
mod capture_read;
mod refresh_history;

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
pub(crate) use capture_binding::CapturedAddSource;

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

fn valid_query_source(source: &NativeQueryArtifact) -> bool {
    !source.execution_id.is_empty()
        && !source.artifact_id.is_empty()
        && (source.row_count == 0 || !source.columns.is_empty())
        && source.writable_keys.is_empty()
}
