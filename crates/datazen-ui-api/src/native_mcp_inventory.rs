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

/// The host-owned live runtime snapshot shown beside saved configurations.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NativeMcpClientSnapshot {
    pub servers: Vec<crate::McpClientStatus>,
    pub tools: Vec<crate::McpToolInfo>,
}

/// A user action from the shared MCP Client section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeMcpClientAction {
    Refresh,
    Connect(String),
    Disconnect(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeMcpClientInventoryError {
    UnsupportedHost,
    UnreadableSettings,
    InvalidInventory,
}

/// Reviewed identity. Transport commands, arguments and environment remain on the host.
#[derive(Clone)]
pub struct NativeMcpStdioReview {
    pub id: String,
    pub name: String,
    pub revision: [u8; 32],
}

pub enum NativeMcpStdioEdit {
    Create {
        id: String,
        name: String,
        command: String,
    },
    Rename {
        reviewed: NativeMcpStdioReview,
        name: String,
    },
}
