//! Native Settings' supported saved-tunnel slice. No connection/probe capability
//! is implied by a persisted definition.
use crate::{HttpProxyTunnelConfig, SshAuthMethod};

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

/// The selected definition and exact profile references reviewed by the user.
#[derive(Clone)]
pub struct NativeTunnelDeleteReview {
    pub tunnel: crate::types::SavedTunnelSummary,
    pub connection_names: Vec<String>,
    pub tunnel_revision: [u8; 32],
    pub references_revision: [u8; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeTunnelDeleteError {
    Unavailable,
    Changed,
    UnbindFailed,
    DeleteFailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeTunnelProbeError {
    Unavailable,
    Changed,
    InvalidTarget,
    Credential,
    TrustStore,
    Timeout,
    Connection,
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

/// The saved SSH editor sees connection metadata and credential presence only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeSshLeg {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub auth: SshAuthMethod,
    pub key_path: Option<String>,
    pub password_configured: bool,
    pub passphrase_configured: bool,
}

#[derive(Clone)]
pub struct NativeSshDefinition {
    pub id: String,
    pub revision: [u8; 32],
    pub name: String,
    pub target: NativeSshLeg,
    pub jump: Option<NativeSshLeg>,
}

pub struct NativeSshLegEdit {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub auth: SshAuthMethod,
    pub key_path: Option<String>,
    pub password: NativeTunnelPassword,
    pub passphrase: NativeTunnelPassword,
}

pub struct NativeSshEdit {
    pub name: String,
    pub target: NativeSshLegEdit,
    pub jump: Option<NativeSshLegEdit>,
}

/// Public edit snapshot of a saved WebSocket relay. The token stays in the host.
#[derive(Clone, Debug)]
pub struct NativeWebSocketDefinition {
    pub id: String,
    pub name: String,
    pub relay: crate::WebSocketTunnelConfig,
    pub token_configured: bool,
    pub revision: [u8; 32],
}

/// Unsaved inline tunnel fields, passed only to the host for testing or saving.
pub enum NativeInlineTunnel {
    Ssh(NativeSshEdit),
    HttpProxy(crate::HttpProxyTunnelConfig),
    WebSocket(crate::WebSocketTunnelConfig),
}
