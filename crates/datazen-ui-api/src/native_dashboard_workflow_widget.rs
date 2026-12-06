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

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Unavailable,
    Qualified(Ticket),
    Completed { execution: String, rows: Vec<i64> },
    History(Vec<RunSummary>),
    Detail { execution: String, rows: Vec<i64> },
}
