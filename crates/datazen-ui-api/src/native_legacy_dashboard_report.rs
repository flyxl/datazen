#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunRequest {
    pub board_id: String,
    pub widget_id: String,
    pub workflow_id: String,
    pub generation: u64,
}

pub use datazen_sql::report_rows::{ReportNumber, ReportRow};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunError {
    Unavailable,
    Busy,
    SourceNeedsInitialization,
    IdentityChanged,
    ReadFailed,
}
