//! Scoped report creation and editing for the native Dashboard.
use crate::NativeDashboardQueryChartConfigRevision;

pub const MAX_TITLE_BYTES: usize = 256;
#[derive(Clone, PartialEq)]
pub enum Source {
    LegacyReport,
    SavedSqlReport,
    QueryChart {
        expected: NativeDashboardQueryChartConfigRevision,
    },
    WorkflowTable {
        run_id: String,
    },
    Projection {
        ticket: crate::native_dashboard_workflow_widget::Ticket,
    },
}
#[derive(Clone, PartialEq)]
pub struct Target {
    pub board_id: String,
    pub widget_id: String,
    pub workflow_id: String,
    pub source: Source,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unsupported,
    Stale,
    Refused,
    InvalidTitle,
    Unavailable,
    PersistFailed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Updated,
    Unchanged,
}

/// Opaque host ticket. It identifies a single opening, not a widget.
#[derive(Clone, PartialEq, Eq)]
pub struct LeaseId(String);
impl LeaseId {
    #[doc(hidden)]
    pub fn from_host_id(id: String) -> Self {
        Self(id)
    }
}
pub struct Prepared {
    pub lease_id: LeaseId,
    pub title: String,
}
/// Source and policy snapshot shown when editing an existing report.
pub struct EditorDetails {
    pub revision: String,
    pub source: EditorSource,
    pub refresh: crate::dashboard_types::RefreshPolicy,
    pub view_mode: crate::dashboard_types::ViewMode,
    pub chart_config: Option<crate::ChartConfig>,
    pub enabled: bool,
    pub alert: Option<crate::dashboard_types::AlertRule>,
}

pub enum EditorSource {
    Sql(SqlSource),
    Workflow { name: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqlSource {
    pub connection_id: String,
    pub database: Option<String>,
    pub sql: String,
}

pub struct EditReport {
    pub lease: LeaseId,
    pub revision: String,
    pub title: String,
    /// Baseline from the opening, used to reject a concurrently edited recipe.
    pub original_sql: Option<SqlSource>,
    pub sql: Option<SqlSource>,
    pub refresh: crate::dashboard_types::RefreshPolicy,
    pub enabled: bool,
    pub alert: Option<crate::dashboard_types::AlertRule>,
    pub chart_config: Option<crate::ChartConfig>,
    pub display: Option<crate::native_dashboard_workflow_widget::ProjectionDisplay>,
}

pub struct EditedReport {
    pub workflow_id: String,
    pub enabled: bool,
}

pub fn validate_title(text: &str) -> Result<(), Error> {
    if text.len() > MAX_TITLE_BYTES || text.trim().is_empty() || text.chars().any(char::is_control)
    {
        return Err(Error::InvalidTitle);
    }
    Ok(())
}

#[derive(Clone)]
pub struct WorkflowChoice {
    pub id: String,
    pub name: String,
}
pub struct PreparedReport {
    pub lease_id: LeaseId,
    pub choices: Vec<WorkflowChoice>,
}

/// Pending reports have never executed. They do not refer to a retained SQL
/// capture or existing Workflow. Changing SQL advances the recipe revision.
#[derive(Clone)]
pub struct PendingTarget {
    pub board: String,
    pub widget: Option<String>,
}
pub struct PreparedPendingQuery {
    pub lease_id: LeaseId,
    pub title: String,
    pub sql: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduleGrant {
    pub expires_at: String,
    pub revoked: bool,
}

#[derive(Clone, Copy)]
pub enum ScheduleError {
    Unavailable,
    Stale,
    Disabled,
    UnsupportedRecipe,
}

#[derive(Clone)]
pub struct ScheduledRun {
    pub summary: crate::NativeDashboardQueryRunSummary,
    pub table: crate::dashboard_types::NativeWorkflowDashboardTable,
    pub alert_fired: bool,
}
