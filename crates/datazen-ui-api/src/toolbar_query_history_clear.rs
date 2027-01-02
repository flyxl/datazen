use std::fmt;

#[derive(Clone, PartialEq, Eq)]
pub struct ToolbarHistoryClearOwner {
    pub epoch: u64,
    pub editor_tab: u32,
    pub connection_id: String,
    pub session_generation: u32,
    pub attachment_token: String,
}

impl fmt::Debug for ToolbarHistoryClearOwner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ToolbarHistoryClearOwner")
            .field("epoch", &self.epoch)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum ToolbarHistoryClearRequestedScope {
    CurrentExactDb { database: String },
    AllForConnection,
}

impl fmt::Debug for ToolbarHistoryClearRequestedScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CurrentExactDb { .. } => f.write_str("CurrentExactDb(..)"),
            Self::AllForConnection => f.write_str("AllForConnection"),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ToolbarHistoryClearTicket([u8; 16]);

impl ToolbarHistoryClearTicket {
    pub fn from_host_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }
}

impl fmt::Debug for ToolbarHistoryClearTicket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ToolbarHistoryClearTicket(..)")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolbarHistoryClearOutcome {
    Reviewed {
        count: u64,
        ticket: Option<ToolbarHistoryClearTicket>,
    },
    Committed {
        count: u64,
    },
    Canceled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolbarHistoryClearError {
    InvalidScope,
    SessionChanged,
    Stale,
    Busy,
    Unavailable,
    NothingToClear,
}
