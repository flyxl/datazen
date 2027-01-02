#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedMcpClientSummary {
    pub id: String,
    pub display_name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeMcpRuntimeSupport {
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeMcpClientInventory {
    pub saved: Vec<SavedMcpClientSummary>,
    pub runtime: NativeMcpRuntimeSupport,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NativeMcpClientSnapshot {
    pub servers: Vec<crate::McpClientStatus>,
    pub tools: Vec<crate::McpToolInfo>,
}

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
