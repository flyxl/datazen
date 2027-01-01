//! The MCP client/approval/audit shapes the aggregate declares — ported
//! from React `packages/frontend/src/types/index.ts` (tasklist T211).
//!
//! React's `types/index.ts` carries two MCP blocks of its own:
//!
//! * the **client block**: `McpServerConfig` (with `isValidMcpServerId`),
//!   `McpClientStatus`, `McpToolInfo` — all three already owned by
//!   `ai_store_types` (T126's field-complete mirrors, whose docs name this
//!   port as their owner) and `platform_shared`'s `WebMcp*` vocabulary is a
//!   **different** family (the web MCP host's shapes, not these), so the
//!   aggregate re-exports the three from `ai_store_types` and this module
//!   ports only the function;
//! * the **approval + audit block (T19)** and the HTTP listener status:
//!   [`McpApprovalRequest`], [`McpApprovalDecision`], [`McpAuditRecord`],
//!   [`McpHttpStatus`] — no Rust home existed anywhere (the kernel's
//!   approval/audit domain is the backend's own layer), so this module is
//!   their mirror.
//!
//! Pure contracts — they cross the IPC boundary (approval prompts, audit
//! listings, the settings/status panel) — so the wire family's camelCase
//! serde law applies, and the module compiles for wasm32 exactly like its
//! `chart_types` sibling.

use serde::{Deserialize, Serialize};

use crate::connection_types::Value;

wire_enum! {
    /// React `McpHttpStatus.transport`'s inline union `'http' | 'none'` — the
    /// listener's live transport. React declares it inline with no exported
    /// name; the mirror gives it one.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum McpHttpTransport {
        Http => "http",
        None => "none",
    }
}

/// React `McpHttpStatus` — the Desktop opt-in MCP Streamable HTTP
/// listener's status. `token` is present only in the enable/regenerate
/// response that generated it.
///
/// `url`, `port` and `tokenLast4` are `?: string | null` / `?: number |
/// null` — null on the wire when set to `None`, absent also accepted —
/// while `token` is plain `?:` (absent stays absent: the token never rides
/// a status poll, only the response that minted it).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpHttpStatus {
    pub running: bool,
    pub enabled: bool,
    pub transport: McpHttpTransport,
    /// Null on the wire when set to `None`; absent also accepted.
    pub url: Option<String>,
    /// Actual bound port (random when configuredPort is 0). Null on the
    /// wire when set to `None`; absent also accepted.
    pub port: Option<u16>,
    /// The port the settings asked for (0 = ask the OS for a random one).
    pub configured_port: u16,
    /// Null on the wire when set to `None`; absent also accepted.
    pub token_last4: Option<String>,
    pub token_configured: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

/// React `McpApprovalRequest` — what the approval prompt shows: the tool
/// call awaiting a decision, with its scope legs and expiry.
///
/// The scope legs (`connectionId`, `database`, `namespace`, `sql`) are
/// `?: string | null` — null on the wire when set to `None`, absent also
/// accepted — and `arguments` is `Record<string, unknown>` → opaque
/// [`Value`] map (the crate's `unknown` rule).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpApprovalRequest {
    pub request_id: String,
    pub tool: String,
    /// Null on the wire when set to `None`; absent also accepted.
    pub connection_id: Option<String>,
    /// Null on the wire when set to `None`; absent also accepted.
    pub database: Option<String>,
    /// Null on the wire when set to `None`; absent also accepted.
    pub namespace: Option<String>,
    /// Null on the wire when set to `None`; absent also accepted.
    pub sql: Option<String>,
    /// The tool's arguments — opaque JSON.
    pub arguments: serde_json::Map<String, Value>,
    pub created_at: String,
    pub expires_at: String,
    /// How long the prompt stays up.
    pub timeout_ms: u64,
}

wire_enum! {
    /// React `McpApprovalDecision = 'allow_once' | 'deny' | 'cancel' |
    /// 'timeout'` — the four ways an approval request ends (the timeout arm is
    /// what the host itself reports when nobody answered in time).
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
    /// React `McpAuditRecord.decision`'s inline union `'allow' | 'deny' |
    /// 'timeout' | 'cancel' | 'read'` — the audit log's outcome vocabulary
    /// (note the extra `'read'` arm the approval decision does not have: a
    /// read needs no approval but is still audited). React declares it inline
    /// with no exported name; the mirror gives it one.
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

/// React `McpAuditRecord` — one row of the MCP tool-call audit trail.
///
/// The scope legs (`connectionId`, `databaseName`, `namespace`,
/// `requestId`) and the outcome legs (`rowCount`, `reason`, `index`) are
/// `?: <T> | null` — null on the wire when set to `None`, absent also
/// accepted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpAuditRecord {
    pub id: String,
    pub organization_id: String,
    pub principal_id: String,
    /// Null on the wire when set to `None`; absent also accepted.
    pub connection_id: Option<String>,
    /// Null on the wire when set to `None`; absent also accepted.
    pub database_name: Option<String>,
    /// Null on the wire when set to `None`; absent also accepted.
    pub namespace: Option<String>,
    pub tool: String,
    pub decision: McpAuditDecision,
    /// Rows a read returned, when the decision produced rows. Null on the
    /// wire when set to `None`; absent also accepted.
    pub row_count: Option<u64>,
    /// Why a deny happened, when recorded. Null on the wire when set to
    /// `None`; absent also accepted.
    pub reason: Option<String>,
    /// The listing's row index, when the host paged the trail. Null on
    /// the wire when set to `None`; absent also accepted.
    pub index: Option<u64>,
    /// Null on the wire when set to `None`; absent also accepted.
    pub request_id: Option<String>,
    pub created_at: String,
}

/// React `isValidMcpServerId` — the aggregate's one **value** export.
///
/// Mirrors Rust `validate_mcp_server_id`: `^[a-zA-Z0-9_-]+$` — at least
/// one character, every character alphanumeric, `-` or `_`. Hand-rolled
/// (`is_ascii_alphanumeric`) so the wasm path needs no regex dependency,
/// the same trade `platform_shared::mcp_client`'s twin validator records
/// (that one guards the **web** server ids; this one the stored
/// `McpServerConfig` ids).
pub fn is_valid_mcp_server_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests;
