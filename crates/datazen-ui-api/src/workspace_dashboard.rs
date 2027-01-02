//! Dashboard board, widget, and retained query chart contracts.

use crate::{
    dashboard_types, native_dashboard_layout, native_dashboard_workflow_widget, ChartConfig,
};

/// The facade's display `DashboardWidget` (chart config, layout,
/// refresh, alert) lives at [`crate::dashboard_types::DashboardWidget`]:
/// this root name stays with the stub because `datazen-ui` consumes it
/// from the root in 16 files, and that crate is outside the T159 port's
/// reach — see the `dashboard_types` module docs for the ruling.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DashboardWidget {
    pub id: u64,
    pub title: String,
    pub kind: String,
}

/// Identity of a persisted native dashboard, independent of whether it
/// already contains reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeDashboardBoard {
    pub id: String,
    pub name: String,
}

/// A read-only catalog failure is not an empty catalog or an unknown board.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeDashboardCatalogError {
    Unsupported,
    Unavailable,
    InvalidCatalog,
}

/// Explicit destination for binding an already saved visible workflow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeWorkflowDashboardTarget {
    Existing { id: String },
    New { name: String },
}

/// Stable identities of one persisted workflow reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeWorkflowDashboardBinding {
    pub board: NativeDashboardBoard,
    pub widget_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeWorkflowDashboardBindError {
    Unsupported,
    InvalidCatalog,
    BoardNotFound,
    InvalidBoardName,
    WorkflowNotFound,
    WorkflowNotVisible,
    WorkflowStoreUnavailable,
    CaptureUnavailable,
    CatalogChanged,
    PersistFailed,
}

/// Why an exact saved dashboard widget can or cannot render in Native.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeDashboardWidgetSource {
    SavedWorkflowTable,
    RetainedQueryChart,
    PendingQueryReport,
    /// A saved SQL recipe in Table mode with no attached or executed result.
    IdleSqlTable,
    /// Saved manual SQL Chart with an explicit configuration and an admitted scalar recipe.
    IdleSqlChart,
    LegacyDefaultChart {
        native_id: u64,
    },
    MissingWorkflow,
    UnsupportedWidget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeDashboardWidgetIdentity {
    pub id: String,
    pub title: String,
    pub workflow_id: String,
    pub source: NativeDashboardWidgetSource,
    pub captured_run_id: Option<String>,
    pub layout: native_dashboard_layout::WidgetLayout,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeDashboardCaptureError {
    Unavailable,
    PermissionDenied,
    NoLongerRetained,
    IdentityMismatch,
    NotTabular,
}

/// Widget lifetime lease, independent of the current artifact's retention.
#[derive(Clone, PartialEq, Eq)]
pub struct NativeDashboardQueryRunScope(String);
impl NativeDashboardQueryRunScope {
    #[doc(hidden)]
    pub fn from_host_revision(value: String) -> Self {
        Self(value)
    }
}
impl std::fmt::Debug for NativeDashboardQueryRunScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NativeDashboardQueryRunScope(..)")
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeDashboardQueryRunStatus {
    Succeeded,
    SqlError,
    Timeout,
}
/// Read-only state for the live retained card. Never grants write authority.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeDashboardQueryViewState {
    Unknown,
    Ready,
    Alert,
    SqlError,
    Timeout,
}

#[derive(Clone, PartialEq, Eq)]
pub struct NativeDashboardQueryRunSummary {
    pub run_id: String,
    pub observed_at_ms: i64,
    pub status: NativeDashboardQueryRunStatus,
}
pub enum NativeDashboardQueryRunDetail {
    Table(dashboard_types::NativeWorkflowDashboardTable),
    /// Current settings for this exact card, not an immutable run snapshot.
    Chartable {
        table: dashboard_types::NativeWorkflowDashboardTable,
        current_config: ChartConfig,
        preferred_display: native_dashboard_workflow_widget::ProjectionDisplay,
    },
    SqlError,
    Timeout,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeDashboardQueryRefresh {
    pub epoch: u64,
    pub board_id: String,
    pub widget_id: String,
    pub workflow_id: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeDashboardQueryChart {
    pub preferred_display: native_dashboard_workflow_widget::ProjectionDisplay,
    pub config: ChartConfig,
    pub table: dashboard_types::NativeWorkflowDashboardTable,
    /// Exact config and artifact lease for explicit edits; absence never
    /// prevents rendering the captured chart.
    pub config_revision: Option<NativeDashboardQueryChartConfigRevision>,
}

/// Opaque host observation of one existing retained Query chart. It is not
/// proof of a new query, a refresh, or the right to mutate another widget.
#[derive(Clone, PartialEq, Eq)]
pub struct NativeDashboardQueryChartConfigRevision(String);

impl NativeDashboardQueryChartConfigRevision {
    #[doc(hidden)]
    pub fn from_host_revision(value: String) -> Self {
        Self(value)
    }
}

impl std::fmt::Debug for NativeDashboardQueryChartConfigRevision {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NativeDashboardQueryChartConfigRevision(..)")
    }
}

pub struct NativeDashboardQueryViewUpdate {
    pub board_id: String,
    pub widget_id: String,
    pub workflow_id: String,
    pub scope: NativeDashboardQueryRunScope,
    pub expected: NativeDashboardQueryChartConfigRevision,
    pub display: native_dashboard_workflow_widget::ProjectionDisplay,
}

pub struct NativeDashboardQueryChartConfigUpdate {
    pub board_id: String,
    pub widget_id: String,
    pub workflow_id: String,
    pub expected: NativeDashboardQueryChartConfigRevision,
    pub config: ChartConfig,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeDashboardQueryChartConfigOutcome {
    Updated {
        revision: NativeDashboardQueryChartConfigRevision,
    },
    Unchanged {
        revision: NativeDashboardQueryChartConfigRevision,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeDashboardQueryChartConfigUpdateError {
    Unavailable,
    Stale,
    InvalidConfig,
    PersistFailed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeDashboardReadback {
    pub board: NativeDashboardBoard,
    pub widgets: Vec<NativeDashboardWidgetIdentity>,
}
