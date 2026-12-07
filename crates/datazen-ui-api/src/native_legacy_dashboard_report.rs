//! Explicit selected-card report requests. UI data cannot assert execution authority.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunRequest {
    pub board_id: String,
    pub widget_id: String,
    pub workflow_id: String,
    pub generation: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ReportNumber {
    Integer(i64),
    Real(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReportRow {
    pub label: String,
    pub value: ReportNumber,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunError {
    Unavailable,
    Busy,
    SourceNeedsInitialization,
    IdentityChanged,
    ReadFailed,
}
