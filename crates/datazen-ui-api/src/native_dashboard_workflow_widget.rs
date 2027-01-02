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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectionTable {
    pub column: String,
    pub rows: Vec<i64>,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectionPresentationSnapshot {
    pub revision: ProjectionPresentationRevision,
    pub choices: Option<ProjectionPresentation>,
}
