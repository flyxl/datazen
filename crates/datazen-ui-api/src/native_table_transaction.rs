//! Runtime jobs and snapshots for the Native table transaction toolbar.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Refresh,
    Begin,
    Commit,
    Rollback,
    OpenNewSession,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    None,
    Active,
    Aborted,
    #[default]
    Unknown,
    Unsupported,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub state: State,
    pub lost: bool,
    pub error: Option<String>,
}
