
use serde::{Deserialize, Serialize};

use crate::connection_types::Value;

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum McpHttpTransport {
        Http => "http",
        None => "none",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpHttpStatus {
    pub running: bool,
    pub enabled: bool,
    pub transport: McpHttpTransport,
    pub url: Option<String>,
    pub port: Option<u16>,
    pub configured_port: u16,
    pub token_last4: Option<String>,
    pub token_configured: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpApprovalRequest {
    pub request_id: String,
    pub tool: String,
    pub connection_id: Option<String>,
    pub database: Option<String>,
    pub namespace: Option<String>,
    pub sql: Option<String>,
    pub arguments: serde_json::Map<String, Value>,
    pub created_at: String,
    pub expires_at: String,
    pub timeout_ms: u64,
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum McpApprovalDecision {
        AllowOnce => "allow_once",
        Deny => "deny",
        Cancel => "cancel",
        Timeout => "timeout",
    }
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum McpAuditDecision {
        Allow => "allow",
        Deny => "deny",
        Timeout => "timeout",
        Cancel => "cancel",
        Read => "read",
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpAuditRecord {
    pub id: String,
    pub organization_id: String,
    pub principal_id: String,
    pub connection_id: Option<String>,
    pub database_name: Option<String>,
    pub namespace: Option<String>,
    pub tool: String,
    pub decision: McpAuditDecision,
    pub row_count: Option<u64>,
    pub reason: Option<String>,
    pub index: Option<u64>,
    pub request_id: Option<String>,
    pub created_at: String,
}

pub fn is_valid_mcp_server_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests;
