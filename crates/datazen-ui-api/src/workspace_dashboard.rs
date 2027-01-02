
use crate::{
    dashboard_types, native_dashboard_layout, native_dashboard_workflow_widget, ChartConfig,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DashboardWidget {
    pub id: u64,
    pub title: String,
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeDashboardBoard {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeDashboardCatalogError {
    Unsupported,
    Unavailable,
    InvalidCatalog,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeWorkflowDashboardTarget {
    Existing { id: String },
    New { name: String },
}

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeDashboardWidgetSource {
    SavedWorkflowTable,
    RetainedQueryChart,
    PendingQueryReport,
    IdleSqlTable,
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
    pub config_revision: Option<NativeDashboardQueryChartConfigRevision>,
}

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
