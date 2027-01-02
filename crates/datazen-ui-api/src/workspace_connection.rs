//! Workspace connection identities, the reported catalog, and scoped value search.

use crate::SslMode;

/// The three name layers the port reports: databases, their schemas, and the
/// tables inside each schema. Orders are the port's and stay stable.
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
    /// Saved hostname or IP, if present. Not a DSN or tunnel address.
    pub host: Option<String>,
}

/// The Navigator's selected database and its live session generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeValueSearchScope {
    pub connection_id: String,
    pub database: String,
    pub session_generation: u32,
}

/// Safe connection test outcomes. Raw driver errors may include credentials
/// or connection strings, so they never travel in a form delivery.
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

/// Non-secret settings returned with a saved connection's edit draft.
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

/// One (table, column) a value search found the value in (T4): how many
/// rows of the column match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValueSearchHit {
    pub table: String,
    pub column: String,
    pub matches: u64,
}
