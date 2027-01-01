//! Native MCP HTTP settings shown by the Rune host.

use crate::{McpHttpStatus, McpPermissionMode};

/// The persisted policy and loopback listener configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NativeMcpServerSettings {
    pub http_enabled: bool,
    pub http_port: u16,
    pub permission_mode: McpPermissionMode,
    pub disabled_tools: Vec<String>,
    pub allowed_connection_ids: Vec<String>,
    pub allowed_databases: Vec<String>,
    pub allowed_namespaces: Vec<String>,
}

/// One consistent read of Native MCP settings and its live listener.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeMcpServerSnapshot {
    pub settings: NativeMcpServerSettings,
    pub status: McpHttpStatus,
}
