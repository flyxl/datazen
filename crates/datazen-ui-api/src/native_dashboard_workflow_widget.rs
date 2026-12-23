//! Opt-in Dashboard Workflow table controls. A check is metadata-only, never a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub board: String,
    pub widget: String,
    pub workflow: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket(pub [u8; 32]);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operation {
    Check,
    Run(Ticket),
    History(Ticket),
    Detail(Ticket, String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunSummary {
    pub execution: String,
    pub completed_at_ms: u64,
    pub row_count: usize,
}

/// Exact selected column name from the authoritative qualified recipe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectionTable {
    pub column: String,
    pub rows: Vec<i64>,
    /// Exact ordinary INTEGER columns, in SQL projection order. Each value
    /// vector is aligned with the primary-key rows, including genuine NULLs.
    pub series: Vec<ProjectionNumericSeries>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectionNumericSeries {
    pub column: String,
    pub values: Vec<Option<i64>>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Unavailable,
    Qualified(Ticket),
    /// Restores a previously stored result without submitting anything.
    QualifiedPending {
        ticket: Ticket,
        latest: Option<(String, ProjectionTable)>,
    },
    Completed {
        execution: String,
        table: ProjectionTable,
    },
    History(Vec<RunSummary>),
    Detail {
        execution: String,
        table: ProjectionTable,
    },
}

/// A view choice changes no recipe, execution authority, or stored result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProjectionDisplay {
    Table,
    Chart,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectionPresentation {
    pub display: ProjectionDisplay,
    /// None is the zero-based row index, not a fabricated database field.
    pub x_axis: Option<String>,
    pub y_axes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectionPresentationRevision(Option<String>);
impl ProjectionPresentationRevision {
    #[doc(hidden)]
    pub fn from_host_id(value: Option<String>) -> Self {
        Self(value)
    }
}

/// Qualified readback. No preferences yet means use the typed projection
/// defaults. None at the API entry means unavailable, not defaults.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectionPresentationSnapshot {
    pub revision: ProjectionPresentationRevision,
    pub choices: Option<ProjectionPresentation>,
}
