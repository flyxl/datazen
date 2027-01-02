
use crate::SslMode;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    pub databases: Vec<DatabaseNode>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseNode {
    pub name: String,
    pub schemas: Vec<SchemaNode>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaNode {
    pub name: String,
    pub tables: Vec<String>,
    pub views: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionProfile {
    pub id: String,
    pub name: String,
    pub engine: String,
    pub host: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeValueSearchScope {
    pub connection_id: String,
    pub database: String,
    pub session_generation: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionProbeError {
    MissingAddress,
    InvalidAddress,
    Unavailable,
    TunnelUnavailable,
    CredentialsMustBeReentered,
    AuthenticationFailed,
    CannotConnect,
    TimedOut,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedConnectionOptions {
    pub tunnel_preset: Option<String>,
    pub port: String,
    pub clear_saved_password: bool,
    pub ssl_mode: SslMode,
    pub read_only: bool,
    pub color_tag: Option<String>,
    pub group: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub connection_id: String,
    pub tables: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValueSearchHit {
    pub table: String,
    pub column: String,
    pub matches: u64,
}
