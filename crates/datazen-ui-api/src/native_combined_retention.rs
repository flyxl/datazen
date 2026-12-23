//! A separate reviewed cleanup of Query and Workflow histories only.
pub use crate::native_query_retention::{Choice, Error, Nonce, Owner, Request};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeResult {
    Committed(u64),
    Failed(Error),
    NotAttempted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Reviewed {
        nonce: Option<Nonce>,
        cutoff_utc: Option<String>,
        query_count: u64,
        workflow_count: u64,
    },
    Completed {
        query: ScopeResult,
        workflow: ScopeResult,
    },
    Canceled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    pub owner: Owner,
    pub result: Result<Outcome, Error>,
}
