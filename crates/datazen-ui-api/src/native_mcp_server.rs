
use crate::{McpHttpStatus, McpPermissionMode};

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeMcpServerSnapshot {
    pub settings: NativeMcpServerSettings,
    pub status: McpHttpStatus,
}
