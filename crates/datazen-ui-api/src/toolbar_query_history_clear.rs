//! The explicit review/confirm protocol for the connection-scoped Query
//! toolbar. This is independent of the global history and retention APIs.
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
    /// The exact selected DB. The host rejects a DB other than its
    /// authoritative current database; no fallback or substitution.
    CurrentExactDb { database: String },
    /// The user explicitly selected All databases for this connection.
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

/// Opaque process-local confirmation token. The worker alone owns the
/// associated review proof and consumes it before attempting a write.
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
