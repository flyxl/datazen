//! Shared types for database drivers.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Database type identifier — a plain string (e.g. "postgresql", "mysql", "superset").
/// Plugins define their own identifiers without modifying this crate.
pub type DatabaseType = String;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DriverCategory {
    Sql,
    KeyValue,
    Document,
}

/// DDL atomicity semantics reported by a driver.
///
/// Host code uses this to decide whether schema-diff deploy and similar
/// multi-statement DDL paths should wrap operations in a real transaction.
/// Drivers that do not override [`crate::DatabaseDriver::ddl_atomicity`]
/// return [`Self::Unknown`], which disables transactional wrapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DdlAtomicity {
    /// DDL participates in the surrounding transaction (e.g. PostgreSQL, SQLite).
    Transactional,
    /// Each DDL statement auto-commits (e.g. MySQL / MariaDB).
    AutoCommitPerStatement,
    /// Semantics are unknown; the host executes statements without wrapping.
    Unknown,
}

/// High-level sync/transfer pairing category (broader than wire protocol).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncCategory {
    Sql,
    Document,
    Kv,
    Other,
}

impl std::fmt::Display for SyncCategory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Sql => write!(f, "Sql"),
            Self::Document => write!(f, "Document"),
            Self::Kv => write!(f, "Kv"),
            Self::Other => write!(f, "Other"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum SslMode {
    #[default]
    Disable,
    Prefer,
    Require,
    VerifyCa,
    VerifyFull,
}

/// Dialect-specific pagination syntax for a `SELECT`.
///
/// The host must never hardcode `LIMIT`: dialects disagree on both the clause
/// and its preconditions. SQL Server, for instance, has no `LIMIT` at all and
/// needs `OFFSET n ROWS FETCH NEXT m ROWS ONLY`, which is only legal on a
/// statement that already carries `ORDER BY`.
///
/// Produced by [`DatabaseDriver::pagination_syntax`](crate::DatabaseDriver::pagination_syntax);
/// callers append [`Self::clause`] after the ordering clause and, when the
/// statement has no natural order columns, emit [`Self::order_by_fallback`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaginationSyntax {
    /// Clause to append after the ordering clause, without a leading space —
    /// `LIMIT 25 OFFSET 50` or `OFFSET 50 ROWS FETCH NEXT 25 ROWS ONLY`.
    /// Empty when the dialect cannot paginate the statement at all.
    pub clause: String,
    /// `true` when [`Self::clause`] is only valid on a statement that has an
    /// `ORDER BY`.
    pub requires_order_by: bool,
    /// Ordering expression the dialect accepts when the caller has no natural
    /// order columns (T-SQL: `(SELECT NULL)`). `None` when the dialect needs
    /// none — callers must not invent one then, because an invented `ORDER BY`
    /// changes the rows a page returns.
    pub order_by_fallback: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshTunnelConfig {
    #[serde(default = "default_ssh_enabled")]
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub username: String,
    #[serde(default = "default_auth_method")]
    pub auth_method: String,
    pub password: Option<String>,
    pub private_key_path: Option<String>,
    pub passphrase: Option<String>,
    /// Optional first hop (ProxyJump). Nested `jump` is allowed.
    #[serde(default)]
    pub jump: Option<Box<SshTunnelConfig>>,
}

fn default_ssh_enabled() -> bool {
    true
}
fn default_auth_method() -> String {
    "password".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionConfig {
    pub id: String,
    pub name: String,
    pub database_type: DatabaseType,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub database: Option<String>,
    pub schema: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    #[serde(default)]
    pub ssl_mode: SslMode,
    #[serde(default = "default_connection_timeout")]
    pub connection_timeout: u32,
    /// Max connections in the driver's sqlx pool (host injects from AppSettings on connect).
    #[serde(default = "default_max_pool_size")]
    pub max_pool_size: u32,
    pub ssh_tunnel: Option<SshTunnelConfig>,
    /// Preferred tunnel strategy. Legacy tunnel fields remain supported when absent.
    #[serde(default)]
    pub tunnel_kind: Option<crate::TunnelKind>,
    /// Reference to an independently stored tunnel definition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tunnel_id: Option<String>,
    pub http_proxy_tunnel: Option<crate::HttpProxyTunnelConfig>,
    pub websocket_tunnel: Option<crate::WebSocketTunnelConfig>,
    pub color_tag: Option<String>,
    pub group: Option<String>,
    pub last_connected_at: Option<String>,
    pub server_version: Option<String>,
    /// Opaque per-driver connection options (e.g. Redis topology/TLS).
    #[serde(default)]
    pub options: Option<serde_json::Map<String, serde_json::Value>>,
    /// When true, mutating SQL and row edits are rejected by the host.
    #[serde(default)]
    pub read_only: bool,
    /// When true, the connection is sorted first within its group in the navigator.
    #[serde(default)]
    pub pinned: bool,
}

fn default_connection_timeout() -> u32 {
    30
}

fn default_max_pool_size() -> u32 {
    10
}

/// How saving a fully resolved edit to an existing connection affects its consumers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionEditImpact {
    /// Only presentation metadata changed (or nothing changed).
    PresentationOnly,
    /// The common connection target is unchanged, but live handles should be renewed.
    ReconnectRequired,
    /// The target, principal, access scope or opaque routing may change.
    ConfirmationRequired,
}

// Compare borrowed fields once by name. Exhaustive destructuring makes an
// added field a compile error until its authority/impact has been reviewed.
macro_rules! same_fields {
    ($old:expr, $new:ident, $ty:path; $($field:ident),+; $($ignored:ident),+) => {{
        let $ty { $($field,)+ $($ignored: _,)+ } = $old;
        true $(&& $field == &$new.$field)+
    }};
}

impl ConnectionConfig {
    /// Classify only after the host merges unchanged redacted credentials.
    ///
    /// Anything this API cannot prove to be presentation-only or unambiguously
    /// reconnect-only stays in the confirmation class. In particular, opaque
    /// options and proxy/tunnel changes might change the effective target even
    /// if the displayed host/database are identical. This is not a proof of
    /// physical server or file identity.
    pub fn classify_edit(&self, proposed: &Self) -> ConnectionEditImpact {
        use ConnectionEditImpact::*;
        if !same_fields!(self, proposed, Self;
            id, database_type, host, port, database, schema, username, ssl_mode,
            tunnel_kind, tunnel_id, websocket_tunnel, read_only;
            name, password, connection_timeout, max_pool_size, ssh_tunnel, http_proxy_tunnel,
            color_tag, group, last_connected_at, server_version, options, pinned
        ) || !opaque_options_eq(self.options.as_ref(), proposed.options.as_ref())
            || !ssh_authority_eq(self.ssh_tunnel.as_ref(), proposed.ssh_tunnel.as_ref())
            || !proxy_authority_eq(
                self.http_proxy_tunnel.as_ref(),
                proposed.http_proxy_tunnel.as_ref(),
            )
        {
            ConfirmationRequired
        } else if self.password != proposed.password
            || self.connection_timeout != proposed.connection_timeout
            || self.max_pool_size != proposed.max_pool_size
            || self.ssh_tunnel != proposed.ssh_tunnel
            || self.http_proxy_tunnel != proposed.http_proxy_tunnel
        {
            ReconnectRequired
        } else {
            PresentationOnly
        }
    }

    /// Pool size for sqlx drivers: at least 1, capped at 100.
    pub fn effective_max_pool_size(&self) -> u32 {
        self.max_pool_size.clamp(1, 100)
    }
}

// Absent/empty/objectFilter-only options are equivalent. All other driver
// options are compared without copying their potentially large value trees.
fn opaque_options_eq(
    old: Option<&serde_json::Map<String, serde_json::Value>>,
    new: Option<&serde_json::Map<String, serde_json::Value>>,
) -> bool {
    fn subset(
        a: Option<&serde_json::Map<String, serde_json::Value>>,
        b: Option<&serde_json::Map<String, serde_json::Value>>,
    ) -> bool {
        a.into_iter()
            .flatten()
            .filter(|(key, _)| *key != "objectFilter")
            .all(|(key, value)| b.and_then(|other| other.get(key)) == Some(value))
    }
    subset(old, new) && subset(new, old)
}

fn ssh_authority_eq(old: Option<&SshTunnelConfig>, new: Option<&SshTunnelConfig>) -> bool {
    match (old, new) {
        (None, None) => true,
        (Some(old), Some(new)) => {
            same_fields!(old, new, SshTunnelConfig;
                enabled, host, port, username, auth_method, private_key_path;
                password, passphrase, jump
            ) && ssh_authority_eq(old.jump.as_deref(), new.jump.as_deref())
        }
        _ => false,
    }
}

fn proxy_authority_eq(
    old: Option<&crate::HttpProxyTunnelConfig>,
    new: Option<&crate::HttpProxyTunnelConfig>,
) -> bool {
    match (old, new) {
        (None, None) => true,
        (Some(old), Some(new)) => same_fields!(old, new, crate::HttpProxyTunnelConfig;
            enabled, host, port, scheme, username, headers, connect_timeout_secs;
            password
        ),
        _ => false,
    }
}

#[cfg(test)]
mod impact_tests;

#[cfg(test)]
mod connection_config_tests {
    use super::*;
    use serde_json::json;

    fn dummy_connection_config() -> ConnectionConfig {
        ConnectionConfig {
            id: "test-id".into(),
            name: "Test".into(),
            database_type: "redis".into(),
            host: Some("127.0.0.1".into()),
            port: Some(6379),
            database: Some("0".into()),
            schema: None,
            username: None,
            password: None,
            ssl_mode: SslMode::Disable,
            connection_timeout: 30,
            max_pool_size: 10,
            ssh_tunnel: None,
            tunnel_kind: None,
            tunnel_id: None,
            http_proxy_tunnel: None,
            websocket_tunnel: None,
            color_tag: None,
            group: None,
            last_connected_at: None,
            server_version: None,
            options: None,
            read_only: false,
            pinned: false,
        }
    }

    #[test]
    fn connection_edit_impact_distinguishes_rename_reconnect_and_target_change() {
        use ConnectionEditImpact::*;
        let original = dummy_connection_config();
        let mut proposed = original.clone();
        proposed.name = "renamed".into();
        proposed.pinned = true;
        assert_eq!(original.classify_edit(&proposed), PresentationOnly);
        proposed.password = Some("synthetic-new-password".into());
        assert_eq!(original.classify_edit(&proposed), ReconnectRequired);
        proposed.database = Some("1".into());
        assert_eq!(original.classify_edit(&proposed), ConfirmationRequired);
    }

    #[test]
    fn connection_edit_impact_does_not_guess_about_principals_and_opaque_routing() {
        use ConnectionEditImpact::*;
        let original = dummy_connection_config();
        for proposed in [
            ConnectionConfig {
                username: Some("another-principal".into()),
                ..original.clone()
            },
            ConnectionConfig {
                tunnel_id: Some("another-route".into()),
                ..original.clone()
            },
            ConnectionConfig {
                options: Some(serde_json::Map::from_iter([(
                    "routing".into(),
                    json!("other"),
                )])),
                ..original.clone()
            },
            ConnectionConfig {
                read_only: true,
                ..original.clone()
            },
        ] {
            assert_eq!(original.classify_edit(&proposed), ConfirmationRequired);
        }
    }

    #[test]
    fn object_filter_preferences_do_not_change_connection_authority() {
        use ConnectionEditImpact::*;

        let mut options = serde_json::Map::new();
        options.insert("driverRoute".into(), json!({"region": "same"}));
        options.insert("objectFilter".into(), json!({"tableNameInclude": "app_*"}));
        let original = ConnectionConfig {
            options: Some(options),
            ..dummy_connection_config()
        };

        let mut changed_filter = original.clone();
        changed_filter
            .options
            .as_mut()
            .expect("fixture options")
            .insert("objectFilter".into(), json!({"tableNameInclude": "users"}));
        assert_eq!(original.classify_edit(&changed_filter), PresentationOnly);

        let mut changed_route = changed_filter;
        changed_route
            .options
            .as_mut()
            .expect("fixture options")
            .insert("driverRoute".into(), json!({"region": "other"}));
        assert_eq!(original.classify_edit(&changed_route), ConfirmationRequired);
    }

    #[test]
    fn max_pool_size_defaults_when_missing() {
        let json = json!({
            "id": "x",
            "name": "n",
            "databaseType": "postgresql",
        });
        let c: ConnectionConfig = serde_json::from_value(json).unwrap();
        assert_eq!(c.max_pool_size, 10);
        assert_eq!(c.effective_max_pool_size(), 10);
        assert!(!c.read_only);
        assert!(!c.pinned);
    }

    #[test]
    fn connection_options_roundtrip() {
        let mut opts = serde_json::Map::new();
        opts.insert("topology".into(), json!("cluster"));
        let c = ConnectionConfig {
            options: Some(opts),
            ..dummy_connection_config()
        };
        let v = serde_json::to_value(&c).unwrap();
        assert_eq!(v["options"]["topology"], "cluster");

        let restored: ConnectionConfig = serde_json::from_value(v).unwrap();
        assert_eq!(
            restored.options.as_ref().unwrap()["topology"],
            json!("cluster")
        );
    }

    #[test]
    fn connection_options_default_missing() {
        let json = json!({
            "id": "x",
            "name": "n",
            "databaseType": "redis",
        });
        let c: ConnectionConfig = serde_json::from_value(json).unwrap();
        assert!(c.options.is_none());
    }
}

// `PartialEq` 是 W8-b 事件桥的加法派生（`QueryStreamEvent` 随 `ConnectionEvent`
// 需要 PartialEq；`Float`/`Json` 排除 `Eq`）。wire 形态不变。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    #[default]
    Null,
    Bool(bool),
    Integer(i64),
    Float(f64),
    String(String),
    Bytes(Vec<u8>),
    Timestamp(String),
    Json(serde_json::Value),
}

/// SQL literal syntax supported by a driver for generated SQL artifacts and
/// read-only filter statements. Runtime writes must use bound parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SqlLiteralDialect {
    ClickHouse,
    DuckDb,
    MySql,
    Postgres,
    SqlServer,
    Sqlite,
}

/// A SQL statement whose values remain separate from its SQL text.
#[derive(Debug, Clone)]
pub struct BoundSqlStatement {
    pub sql: String,
    pub parameters: Vec<Value>,
}

/// The typed write expressions a grid may stage (DBR-05).
///
/// The set is closed on purpose. `NOW()` and `CURRENT_TIMESTAMP` are
/// *expressions*, not values: binding the string `'CURRENT_TIMESTAMP'` as a
/// parameter writes its **text** into the column. A driver declares which of
/// these it can render natively ([`crate::DatabaseDriver::native_write_expression_sql`]);
/// the plan builder refuses the rest with a readable error instead of silently
/// flattening the expression into a literal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WriteExpression {
    /// The dialect's own current-datetime expression — whatever it spells:
    /// `CURRENT_TIMESTAMP`, `NOW()`, `SYSDATETIME()`.
    CurrentTimestamp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnInfo {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryResult {
    pub columns: Vec<ColumnInfo>,
    pub rows: Vec<Vec<Option<Value>>>,
    pub rows_affected: Option<u64>,
    pub execution_time_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiQueryResult {
    pub results: Vec<StatementResult>,
    pub total_time_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatementResult {
    pub sql: String,
    pub columns: Vec<ColumnInfo>,
    pub rows: Vec<Vec<Option<Value>>>,
    pub rows_affected: Option<u64>,
    pub execution_time_ms: u64,
    #[serde(default)]
    pub truncated: bool,
}

impl MultiQueryResult {
    /// Wrap one query result in the response shape used for multi-statement queries.
    ///
    /// Drivers that support only a single query per call can use this to avoid
    /// duplicating the field mapping while keeping their `query_multi` behavior explicit.
    pub fn single_statement(sql: impl Into<String>, result: QueryResult) -> Self {
        Self::single_statement_with_truncation(sql, result, false)
    }

    /// Wrap one query result while preserving whether the row cap truncated it.
    pub fn single_statement_with_truncation(
        sql: impl Into<String>,
        result: QueryResult,
        truncated: bool,
    ) -> Self {
        let total_time_ms = result.execution_time_ms;
        Self {
            results: vec![StatementResult {
                sql: sql.into(),
                columns: result.columns,
                rows: result.rows,
                rows_affected: result.rows_affected,
                execution_time_ms: total_time_ms,
                truncated,
            }],
            total_time_ms,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConnectionHandle {
    pub id: String,
    pub pool_id: String,
}

/// Opaque identity for one query execution.
///
/// Drivers may associate this token with private backend state (for example a
/// PostgreSQL backend PID or a MySQL thread id), but that state must never be
/// put in the token or exposed to the host/UI. The host creates one fresh id
/// for every streamed execution.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct QueryExecutionId(String);

impl QueryExecutionId {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug)]
pub struct TransactionHandle {
    pub id: String,
    pub connection_id: String,
}

/// A durable server observation. Missing or stale evidence is unavailable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransactionReceiptStatus {
    InProgress,
    Committed,
    Aborted,
    Unavailable,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub server_version: String,
    pub server_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TableType {
    Table,
    View,
    MaterializedView,
    SystemTable,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableInfo {
    pub name: String,
    pub schema: Option<String>,
    pub table_type: TableType,
    pub row_count: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableOptions {
    /// Table comment when the driver can read and render it without guessing.
    #[serde(default)]
    pub comment: Option<String>,
    /// Storage engine (currently populated by the MySQL-family driver only).
    #[serde(default)]
    pub engine: Option<String>,
    /// Default character set (currently populated by the MySQL-family driver only).
    #[serde(default)]
    pub charset: Option<String>,
    /// Default table collation (currently populated by the MySQL-family driver only).
    /// A target must preserve or explicitly reject this because matching
    /// character encodings do not prove equivalent comparison semantics.
    #[serde(default)]
    pub collation: Option<String>,
    /// Whether repeated reads of this relation are covered by the driver's
    /// stable read-snapshot transaction contract. `None` means unknown and
    /// must not be treated as resumable. Drivers should set this only when
    /// the individual relation's storage/metadata proves snapshot behavior.
    #[serde(default)]
    pub supports_consistent_snapshot: Option<bool>,
    /// Catalog facts that prevent a driver from safely rebuilding a table
    /// from the public schema snapshot. This is reviewed metadata, not a
    /// user-editable table option.
    #[serde(default)]
    pub migration_blockers: Vec<String>,
}

/// An exact physical catalog identifier, never a dotted display path.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ErRelationIdentity {
    pub database: String,
    pub schema: Option<String>,
    pub table: String,
}

/// Only unconditional, simple-column indexes can establish table-wide identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErPredictionIndex {
    pub name: String,
    pub unique: bool,
    pub columns: Vec<String>,
}

/// Incomplete/unsupported must never be interpreted as known-empty facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErPredictionMetadata {
    Unsupported,
    Incomplete,
    Complete { indexes: Vec<ErPredictionIndex> },
}

/// A diagram-only catalog projection, never a migration/Structure snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErTableMetadata {
    pub prediction: ErPredictionMetadata,
    pub relation: ErRelationIdentity,
    pub columns: Vec<ErColumnMetadata>,
    pub primary_keys: Vec<String>,
    pub foreign_keys: Vec<ErForeignKeyMetadata>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErColumnMetadata {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub is_primary_key: bool,
}

/// A declared outgoing constraint with source/target columns in pairing order.
/// A database that doesn't name a target column supplies None; never infer one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErForeignKeyMetadata {
    pub target: ErRelationIdentity,
    pub columns: Vec<String>,
    pub target_columns: Vec<Option<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TableSchema {
    pub table_name: String,
    pub columns: Vec<ColumnSchema>,
    pub primary_keys: Vec<String>,
    pub indexes: Vec<IndexInfo>,
    pub foreign_keys: Vec<ForeignKeyInfo>,
    #[serde(default)]
    pub check_constraints: Vec<CheckConstraint>,
    #[serde(default)]
    pub table_options: TableOptions,
}

impl TableSchema {
    /// Effective primary key columns. Prefers `primary_keys` field;
    /// falls back to columns marked `is_primary_key`.
    pub fn effective_primary_keys(&self) -> Vec<String> {
        if !self.primary_keys.is_empty() {
            return self.primary_keys.clone();
        }
        self.columns
            .iter()
            .filter(|c| c.is_primary_key)
            .map(|c| c.name.clone())
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ColumnSchema {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub default_value: Option<String>,
    pub comment: Option<String>,
    pub is_primary_key: bool,
    pub is_auto_increment: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexInfo {
    pub name: String,
    pub columns: Vec<String>,
    pub is_unique: bool,
    pub is_primary: bool,
    pub index_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ForeignKeyInfo {
    pub name: String,
    pub columns: Vec<String>,
    pub referenced_table: String,
    pub referenced_columns: Vec<String>,
    pub on_update: String,
    pub on_delete: String,
    /// Deferral behavior when the driver can determine it. Older drivers and
    /// catalogs that do not expose this metadata deserialize as `Unknown`.
    #[serde(default)]
    pub deferrability: ForeignKeyDeferrability,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ForeignKeyDeferrability {
    /// The source catalog did not report this property.
    #[default]
    Unknown,
    NotDeferrable,
    DeferrableInitiallyImmediate,
    DeferrableInitiallyDeferred,
}

/// A table-level CHECK constraint captured from a database catalog.
///
/// The expression is the database's SQL predicate without the surrounding
/// `CHECK (...)` wrapper.  Names are required in the migration IR so unnamed
/// constraints must be given a deterministic driver-generated name before
/// they enter schema diff planning.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CheckConstraint {
    pub name: String,
    pub expression: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExplainPlanDetail {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExplainPlanNode {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<i64>,
    #[serde(default)]
    pub details: Vec<ExplainPlanDetail>,
    #[serde(default)]
    pub children: Vec<ExplainPlanNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplainResult {
    pub plan_text: String,
    pub plan_json: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_tree: Option<ExplainPlanNode>,
    pub total_cost: Option<f64>,
    pub estimated_rows: Option<i64>,
}

/// How trustworthy the row count of a table read is.
///
/// The count used to be a boolean ("the host asked for it" / "the host did
/// not"), which cannot say *how* the number was obtained. A driver that can
/// only offer a catalog estimate and a driver that cannot count at all are
/// both "no exact count", and the UI has to render them differently: one
/// shows "≈ 1.2M rows", the other shows "row count unavailable".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CountStrategy {
    /// `SELECT COUNT(*)` is trustworthy and cheap enough.
    Exact,
    /// Only an estimate is available (a catalog statistic, say); the UI has
    /// to present it as "about N rows".
    Estimated,
    /// No row count at all.
    Unsupported,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableDataResult {
    pub columns: Vec<ColumnSchema>,
    pub rows: Vec<Vec<Option<Value>>>,
    pub total_rows: Option<i64>,
    /// How much the `total_rows` of this response may be trusted.
    ///
    /// `None` means "this response carries no fresh row count" — the caller
    /// asked to reuse the cached one, or the backend is older than this
    /// field — and the caller keeps the value it already had. It is not the
    /// same as `Some(Unsupported)`, which says "the count was attempted and
    /// this database cannot provide one".
    #[serde(default)]
    pub total_rows_kind: Option<CountStrategy>,
    pub page: u32,
    pub page_size: u32,
    /// How this page was paged.
    ///
    /// `None` means "the caller was not told" — an older back end, or a
    /// construction site that has nothing to say — and reads as `OFFSET`
    /// paging, which is what every read did before this field existed. The
    /// field is optional so that a caller that does not know about it is not
    /// broken by it; the *decision* it carries is not optional for the host:
    /// the host fills it in on every read it performs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paging: Option<crate::keyset::PagePagingInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyEntry {
    pub key: String,
    pub key_type: String,
    pub ttl: i64,
    pub size: u64,
    pub preview: String,
}

/// Identifies an AI prompt scenario.
///
/// Each scenario has a default system prompt template built into the main app.
/// Drivers can override per-scenario prompts via [`DatabaseDriver::prompt_overrides`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptScenario {
    #[serde(rename = "nl2sql")]
    Nl2Sql,
    Diagnose,
    #[serde(rename = "nl_filter")]
    NlFilter,
    #[serde(rename = "schema_doc_select_tables")]
    SchemaDocSelectTables,
    #[serde(rename = "schema_doc")]
    SchemaDoc,
    #[serde(rename = "connection_diagnose")]
    ConnectionDiagnose,
    #[serde(rename = "query_summary")]
    QuerySummary,
    #[serde(rename = "explain_analysis")]
    ExplainAnalysis,
    Chat,
    #[serde(rename = "workflow_generate")]
    WorkflowGenerate,
}

impl PromptScenario {
    pub fn all() -> &'static [PromptScenario] {
        &[
            Self::Nl2Sql,
            Self::Diagnose,
            Self::NlFilter,
            Self::SchemaDocSelectTables,
            Self::SchemaDoc,
            Self::ConnectionDiagnose,
            Self::QuerySummary,
            Self::ExplainAnalysis,
            Self::Chat,
            Self::WorkflowGenerate,
        ]
    }

    /// Stable wire and template-file key for this scenario.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Nl2Sql => "nl2sql",
            Self::Diagnose => "diagnose",
            Self::NlFilter => "nl_filter",
            Self::SchemaDocSelectTables => "schema_doc_select_tables",
            Self::SchemaDoc => "schema_doc",
            Self::ConnectionDiagnose => "connection_diagnose",
            Self::QuerySummary => "query_summary",
            Self::ExplainAnalysis => "explain_analysis",
            Self::Chat => "chat",
            Self::WorkflowGenerate => "workflow_generate",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Nl2Sql => "NL → SQL",
            Self::Diagnose => "SQL Error Diagnosis",
            Self::NlFilter => "NL Filter",
            Self::SchemaDocSelectTables => "Schema Doc (Table Selection)",
            Self::SchemaDoc => "Schema Documentation",
            Self::ConnectionDiagnose => "Connection Diagnosis",
            Self::QuerySummary => "Query Summary",
            Self::ExplainAnalysis => "EXPLAIN Analysis",
            Self::Chat => "AI Chat",
            Self::WorkflowGenerate => "Workflow Generate",
        }
    }
}

impl std::fmt::Display for PromptScenario {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A prompt template for a specific scenario (written in English).
///
/// Templates can contain `{{variable}}` placeholders that get substituted at
/// runtime. Available variables depend on the scenario.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptTemplate {
    #[serde(alias = "systemEn", alias = "system_en")]
    pub system: String,

    /// Optional dialect-specific notes injected as `{{dialect_notes}}` in the
    /// prompt. When present, the prompt resolver appends these notes to the
    /// system prompt so the LLM is aware of the target SQL dialect quirks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialect_notes: Option<String>,
}

/// Options for driver-native SQL database dumps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupDumpOptions {
    pub schema_only: bool,
    pub data_only: bool,
    /// Emit `DROP TABLE IF EXISTS` before each table.
    pub clean: bool,
    /// Emit a driver-specific `CREATE DATABASE` preamble.
    pub create_database: bool,
    /// Omit `OWNER` clauses (PostgreSQL); documented no-op when not emitted.
    pub no_owner: bool,
    /// Consistent dump snapshot (mysqldump `--single-transaction`).
    /// This is a **dump-time** isolation hint, not a restore transaction flag.
    pub single_transaction: bool,
    /// Include stored procedures and functions.
    pub routines: bool,
    /// Include triggers.
    pub triggers: bool,
}

/// Progress event while dumping a database (one object at a time).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DumpProgress {
    pub current: u32,
    pub total: u32,
    pub object_name: String,
    pub phase: DumpPhase,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DumpPhase {
    Object,
    Writing,
    Done,
}

/// Options for SQL restore operations.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackupRestoreOptions {
    /// Execute the restore inside `BEGIN`/`COMMIT` (rolls back on failure).
    pub single_transaction: bool,
    /// Drop existing tables/views in the target database before applying the dump.
    pub overwrite: bool,
}

#[derive(Debug, Error)]
pub enum DriverError {
    /// A retained physical session disappeared; never silently reconnect it.
    #[error("Database session lost")]
    SessionLost,

    #[error("Connection failed: {0}")]
    ConnectionFailed(String),

    #[error("Query failed: {0}")]
    QueryFailed(String),

    #[error("Connection timeout")]
    ConnectionTimeout,

    #[error("Authentication failed: {0}")]
    AuthenticationFailed(String),

    #[error("SSL error: {0}")]
    SslError(String),

    #[error("SSH tunnel error: {0}")]
    SshTunnelError(String),

    #[error("HTTP proxy tunnel error: {0}")]
    HttpProxyTunnelError(String),

    #[error("WebSocket tunnel error: {0}")]
    WebSocketTunnelError(String),

    #[error("Invalid configuration: {0}")]
    InvalidConfig(String),

    #[error("Driver not found for type: {0}")]
    DriverNotFound(DatabaseType),

    #[error("Connection pool exhausted")]
    PoolExhausted,

    #[error("Transaction error: {0}")]
    TransactionError(String),

    #[error("Not supported: {0}")]
    NotSupported(String),

    #[error("Unsupported: {0}")]
    Unsupported(String),

    #[error("Query execution not found: {0}")]
    QueryExecutionNotFound(String),

    #[error("Query execution belongs to a different session")]
    QueryExecutionSessionMismatch,

    #[error("Query cancelled")]
    QueryCancelled,
}

/// Table structure editor capability flags returned by drivers.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StructureCapabilities {
    pub create_table: bool,
    pub add_column: bool,
    pub drop_column: bool,
    pub rename_column: bool,
    pub alter_type: bool,
    pub alter_nullability: bool,
    pub alter_default: bool,
    pub alter_primary_key: bool,
    pub reorder_column: bool,
    pub comment: bool,
    pub create_index: bool,
    pub drop_index: bool,
    pub rebuild_index: bool,
    pub index_type: bool,
    pub index_include: bool,
    pub index_filter: bool,
    pub index_comment: bool,
    pub alter_strategy: AlterStrategy,
    pub dialect_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub index_methods: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum AlterStrategy {
    #[default]
    None,
    Direct,
    SqliteRebuild,
}

pub use datazen_sql::schema::{
    PlanStatement, StatementRisk, StructureChangeMode, StructureChangePlan, StructureChangeRequest,
    StructureColumnDraft, StructureIndexDraft,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn col(name: &str, pk: bool) -> ColumnSchema {
        ColumnSchema {
            name: name.into(),
            data_type: "INT".into(),
            nullable: false,
            default_value: None,
            comment: None,
            is_primary_key: pk,
            is_auto_increment: false,
        }
    }

    fn table_schema(columns: Vec<ColumnSchema>, primary_keys: Vec<&str>) -> TableSchema {
        TableSchema {
            table_name: "t".into(),
            columns,
            primary_keys: primary_keys.into_iter().map(str::to_string).collect(),
            indexes: vec![],
            foreign_keys: vec![],
            check_constraints: vec![],
            table_options: TableOptions::default(),
        }
    }

    #[test]
    fn effective_primary_keys_prefers_primary_keys_field() {
        let schema = table_schema(vec![col("id", false), col("other", false)], vec!["id"]);
        assert_eq!(schema.effective_primary_keys(), vec!["id"]);
    }

    #[test]
    fn effective_primary_keys_falls_back_to_column_flags() {
        let schema = table_schema(vec![col("id", true), col("other", false)], vec![]);
        assert_eq!(schema.effective_primary_keys(), vec!["id"]);
    }

    #[test]
    fn effective_primary_keys_composite_from_field() {
        let schema = table_schema(vec![col("a", false), col("b", false)], vec!["a", "b"]);
        assert_eq!(schema.effective_primary_keys(), vec!["a", "b"]);
    }

    #[test]
    fn effective_primary_keys_empty_when_none_marked() {
        let schema = table_schema(vec![col("id", false)], vec![]);
        assert!(schema.effective_primary_keys().is_empty());
    }

    #[test]
    fn backup_dump_options_default_is_all_false() {
        let opts = BackupDumpOptions::default();
        assert!(!opts.schema_only);
        assert!(!opts.data_only);
        assert!(!opts.clean);
        assert!(!opts.create_database);
        assert!(!opts.no_owner);
        assert!(!opts.single_transaction);
        assert!(!opts.routines);
        assert!(!opts.triggers);
    }

    #[test]
    fn backup_restore_options_default_is_all_false() {
        let opts = BackupRestoreOptions::default();
        assert!(!opts.single_transaction);
    }

    #[test]
    fn not_supported_display() {
        let err = DriverError::NotSupported("create_database".into());
        assert!(err.to_string().contains("Not supported"));
        assert!(err.to_string().contains("create_database"));
    }

    #[test]
    fn test_tester_ddl_atomicity_serde_roundtrip() {
        for value in [
            DdlAtomicity::Transactional,
            DdlAtomicity::AutoCommitPerStatement,
            DdlAtomicity::Unknown,
        ] {
            let json = serde_json::to_string(&value).unwrap();
            let decoded: DdlAtomicity = serde_json::from_str(&json).unwrap();
            assert_eq!(decoded, value);
        }
        assert_eq!(
            serde_json::to_string(&DdlAtomicity::Transactional).unwrap(),
            "\"transactional\""
        );
        assert_eq!(
            serde_json::to_string(&DdlAtomicity::AutoCommitPerStatement).unwrap(),
            "\"autoCommitPerStatement\""
        );
    }
}

#[cfg(test)]
mod multi_query_result_tests {
    use super::*;

    #[test]
    fn single_statement_with_truncation_preserves_truncation_flag() {
        let query = QueryResult {
            columns: Vec::new(),
            rows: Vec::new(),
            rows_affected: None,
            execution_time_ms: 0,
        };

        let multi = MultiQueryResult::single_statement_with_truncation("SELECT 1", query, true);

        assert!(multi.results[0].truncated);
    }

    #[test]
    fn single_statement_preserves_query_result_and_timing() {
        let query = QueryResult {
            columns: vec![ColumnInfo {
                name: "id".into(),
                data_type: "INTEGER".into(),
                nullable: false,
            }],
            rows: vec![vec![Some(Value::Integer(42))]],
            rows_affected: Some(1),
            execution_time_ms: 7,
        };

        let multi = MultiQueryResult::single_statement("SELECT 42", query);

        assert_eq!(multi.total_time_ms, 7);
        assert_eq!(multi.results.len(), 1);
        let statement = &multi.results[0];
        assert_eq!(statement.sql, "SELECT 42");
        assert_eq!(statement.columns.len(), 1);
        assert_eq!(statement.columns[0].name, "id");
        assert_eq!(statement.rows.len(), 1);
        assert!(matches!(
            statement.rows[0][0].as_ref(),
            Some(Value::Integer(42))
        ));
        assert_eq!(statement.rows_affected, Some(1));
        assert_eq!(statement.execution_time_ms, 7);
        assert!(!statement.truncated);
    }
}
