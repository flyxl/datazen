//! Native Settings' supported saved-tunnel slice. No connection/probe capability
//! is implied by a persisted definition.
use crate::HttpProxyTunnelConfig;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeTunnelStoreError {
    Unavailable,
    Unreadable,
    Unwritable,
    InvalidDefinition,
    MissingOrUnsupported,
    Credential,
}

/// Only public fields ever reach the editor. A saved password is not returned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeHttpProxyDefinition {
    pub id: String,
    pub name: String,
    pub proxy: HttpProxyTunnelConfig,
    pub password_configured: bool,
}

/// An explicit edit intent. In particular, an empty/redacted field does not
/// erase a saved password. Do not derive Debug or serialize this type.
pub enum NativeTunnelPassword {
    Keep,
    Clear,
    Replace(String),
}

/// Per-list opaque inspection ticket; it grants no delete or write capability.
#[derive(Clone)]
pub struct NativeTunnelInspectionRow {
    pub summary: crate::types::SavedTunnelSummary,
    pub ticket: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NativeTunnelReferenceStatus {
    Referenced,
    NoneFound,
    Unverified,
}

/// Editable fields for single-hop SSH agent authentication. No key or credential
/// crosses the settings boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeSshAgentFields {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
}

#[derive(Clone)]
pub struct NativeSshAgentDefinition {
    pub id: String,
    pub revision: [u8; 32],
    pub fields: NativeSshAgentFields,
}
