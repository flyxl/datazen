//! Safe, offline projection for a host that can read saved MCP client definitions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedMcpClientSummary {
    pub id: String,
    pub display_name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeMcpRuntimeSupport {
    /// No native manager exists. Do not display disconnected, disabled or zero running.
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeMcpClientInventory {
    pub saved: Vec<SavedMcpClientSummary>,
    pub runtime: NativeMcpRuntimeSupport,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeMcpClientInventoryError {
    UnsupportedHost,
    UnreadableSettings,
    InvalidInventory,
}
