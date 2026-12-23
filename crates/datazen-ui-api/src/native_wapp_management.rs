//! Native Workspace App lifecycle actions and their asynchronous receipts.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeWappAction {
    Install { pick_token: String },
    SetEnabled { id: String, enabled: bool },
    Remove { id: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeWappActionOutcome {
    Installed,
    Enabled { id: String, enabled: bool },
    Removed { id: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeWappActionError {
    Unavailable,
    Failed,
}

pub struct NativeWappActionDelivery {
    pub generation: u64,
    pub result: Result<NativeWappActionOutcome, NativeWappActionError>,
}
