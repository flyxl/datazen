//! Connection-facing types — ported from React
//! `packages/frontend/src/types/connection.ts` (tasklist T128, 279 lines).
//!
//! That file is the frontend's connection facade: four groups of re-exports
//! from the driver/backend packages plus its own interface declarations, and
//! the app imports the whole vocabulary through it (and, identically, through
//! `types/index` — the React file's own NOTE records that the two copies must
//! not drift; new fields belong to the `./index` pair of each shape). This
//! module is that facade's Rust home: the connection form's
//! [`ConnectionConfig`] with its tunnel vocabulary, the catalog metadata
//! shapes ([`TableInfo`], [`TableSchema`], …), the DB-07 foreign-key
//! resolution contracts, explain plans, query history and the AI context
//! entry. Pure contracts — no IO, no state — so the module compiles for
//! wasm32 exactly like its `chart_types` sibling.
//!
//! ## Dependency inventory (the four re-export groups)
//!
//! | React re-export | Rust side found | decision here |
//! |---|---|---|
//! | `DatabaseType` ← `extensions/generated` | none: `generated.ts` is a gitignored resolve-drivers artifact (a build's driver set as a literal union — tasklist T095 unlanded); driver-api already settled `pub type DatabaseType = String` (`types.rs`), and `connection_views` kept the string | thin mirror: string alias |
//! | `SslMode`, `DatabaseObjectKind` ← `@datazen/extension-points` | driver-api root exports the same five-literal `SslMode`; `schema_objects::ObjectKind` is the superset (adds `table`/`view`) under connection-view's local name — and this crate's `connection_views::ObjectKind` already mirrors the same five literals | thin mirrors under the facade's names |
//! | `SshAuthMethod`, `TunnelKind`, `HttpProxyTunnelConfig`, `WebSocketTunnelConfig`, `SavedTunnel` ← `@datazen/driver-sdk` | driver-api root exports all of them (`tunnel_types.rs`); `SshAuthMethod` exists nowhere in Rust (driver-api's `SshTunnelConfig.authMethod` is a plain `String`) | thin mirrors |
//! | `Value` ← `@datazen/backend-client` | driver-api's `Value` is the richer untagged enum (`Null/Bool/Integer/Float/String/Bytes/Timestamp/Json`); the TS name is exactly its untagged JSON image (`string | number | boolean | null | object | array`) | thin mirror: alias of `serde_json::Value` |
//! | `ColumnInfo`, `QueryResult`, `MultiQueryResult`, `StatementResult`, `QueryStreamEvent` ← `@datazen/backend-client` | driver-api carries close shapes, but the TS set interlocks around `StatementResult`'s provenance/binding legs (`ResultProvenance`, `SessionContext`, `ExecutionTarget`, …) and `QueryStreamEvent`'s artifact legs | deferred — not referenced by any own interface below; the backend-client query domain ports land as their own module and the facade re-exports them then |
//!
//! The UI's native and wasm builds share these wire shapes. The native host
//! owns the conversion to driver types. Each UI mirror documents its driver
//! counterpart so changes to the wire contract can be checked in both places.
//!
//! `DatabaseType` specifically: React's union is **build-injected** (the
//! resolve-drivers codegen emits `export type DatabaseType = 'postgres' |
//! … | 'never'` per SKU), so no closed Rust enum can be right for every
//! build. The string alias is the honest mirror and the established one
//! (driver-api `types.rs`, `connection_views.rs`); switch to the canonical
//! mirror when T095 lands the generated registry.
//!
//! ## Mirror rules applied
//!
//! - `interface` → struct, camelCase serde (this is a wire-boundary family —
//!   IPC DTOs, like `chart_types`/`ai_sessions`, unlike the `metadata`
//!   family whose identity keys preclude serde).
//! - A string-literal union → Rust enum whose `as_str` pins the exact React
//!   literal and whose serde representation **is** that literal. Inline
//! unions with no exported React name get one: `HttpProxyTunnelConfig.scheme`
//! → [`HttpProxyScheme`], `WebSocketTunnelConfig.mode` →
//! [`WebSocketMode`], `ForeignKeyInfo.deferrability` →
//! [`ForeignKeyDeferrability`], `SavedTunnel.kind`'s
//! `Exclude<TunnelKind, 'none'>` → [`SavedTunnelKind`].
//! - `x?: T` (no `null` in the union) → `Option<T>` +
//!   `skip_serializing_if = "Option::is_none"`: absent stays absent.
//! - `x: T | null` (required) **and** `x?: T | null` (optional *and*
//!   nullable) → `Option<T>` with **no** skip: `None` serializes as an
//!   explicit `null` and the key stays present, and a missing key still
//!   deserializes (serde reads absent `Option` fields as `None`). The
//!   `?:`-plus-`null` fields exist precisely because the backend twin emits
//!   `null` — the React file's own `TableInfo` comment records that `?:`
//!   alone "silently rejects the backend's own payload" — so the null shape
//!   is kept on the wire ([`TableInfo::schema`], [`TableInfo::row_count`],
//!   [`DatabaseObject::schema`], [`PrivilegeGrant::object_schema`],
//!   [`ColumnSchema::default_value`], [`QueryHistoryEntry::schema`], the
//!   request's nullable filters, [`ForeignKeyTargetRef::schema`]).
//! - JS `number`: durations/timeouts/limits/counts/sizes → unsigned widths
//!   (`u16` port, `u32` timeouts and pool sizes, `u64` ms/rows/limits/size);
//!   catalog row counts stay `i64` (the driver-api twin width, and catalog
//!   estimates may be negative); plan `cost` is a double (`f64`).
//! - `unknown` / `Record<string, unknown>` → `serde_json::Value` /
//!   `serde_json::Map` (the crate's `unknown` rule, `chart_types`
//!   `sampleValues` precedent).
//! - No `Default` impls: the React file declares no initial constants — the
//!   form and store ports own the defaults (driver-api's native
//!   `ConnectionConfig` defaults `connectionTimeout`/`maxPoolSize` are its
//!   own layer's truth, not this facade's).
//!
//! ## Dedupe with already-landed ports
//!
//! - `ContextKind`/`ContextItem` are **not redefined here**: the facade
//!   duplicates them from `types/index.ts`, and their Rust home is already
//!   `crate::context_items` (the `lib/contextItems.ts` port documents that
//!   its module is the home for exactly this duplicate). The crate root
//!   exports them from there.
//! - `connection_views::ObjectKind` mirrors the same five literals this
//!   module's [`DatabaseObjectKind`] carries (`connection-view.ts` declared
//!   the union locally under the shorter name). The two stay distinct —
//!   unifying them belongs to the consumer that bridges views to objects,
//!   the move `relation_prediction::from_table_schema` made for its twins.
//! - `SavedTunnelSshConfig` (driver-sdk's `SavedTunnel.ssh` leg) is
//!   field-identical to [`SshTunnelConfig`] — the TS declaration exists for
//!   a package boundary this module does not have — so [`SavedTunnel`]
//!   reuses [`SshTunnelConfig`] directly.
//! - `ColumnSchema`/`IndexInfo`/`ForeignKeyInfo`/`TableSchema` at the crate
//!   root now carry **these** full facade shapes: the previously root-exposed
//!   same-named prediction slices (`relation_prediction`) were narrow
//!   stopgaps with no root-path consumer, and stay reachable inside their
//!   module.
//! - **The index.ts reconciliation (T211)**: `types/index.ts` is the file
//!   the app actually imports, and its own NOTE — mirrored in
//!   `types/connection.ts` — records that the two files' duplicated shapes
//!   "must not drift" and that "new fields belong in `./index` only". Two
//!   pairs had drifted when T211 landed: `DriverCapabilities` (the index
//!   copy carries `supportsOffset`/`hasSchemaLevel`, which the kernel's own
//!   wire struct also serializes) and `DatabaseObject` (the index copy
//!   carries the driver-api twin's `signature`/`targetSchema`/
//!   `targetName`). The single Rust definitions here were **enriched to the
//!   authoritative index.ts shapes** — one definition, re-exported by the
//!   aggregate (`crate::types`), never forked; see each struct's docs.
//!
//! The React file has no test suite of its own (its tests live with the
//! connection commands/stores, other tasks); the pins below are the port's
//! own: every literal table, the null/absent two-state of every optional
//! family, the recursion the tree shapes promise, and the camelCase wire.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Re-export group 1: `DatabaseType` from `extensions/generated`.
// ---------------------------------------------------------------------------

/// Database engine identifier for the current build (React: the
/// build-injected literal union from the gitignored `generated.ts`).
///
/// A closed Rust enum cannot be right for every SKU — the driver set varies
/// per build — so the alias is the mirror, matching driver-api's own
/// `DatabaseType` decision and `connection_views`'. Switch to the canonical
/// mirror when T095 lands the generated registry.
pub type DatabaseType = String;

// ---------------------------------------------------------------------------
// Re-export group 2: `SslMode`, `DatabaseObjectKind`
// from `@datazen/extension-points`.
// ---------------------------------------------------------------------------

wire_enum! {
    /// React `SslMode = 'disable' | 'prefer' | 'require' | 'verifyCa' |
    /// 'verifyFull'` — the TLS posture a connection asks for.
    ///
    /// The shared UI uses the same five camelCase literals as the driver's `SslMode`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum SslMode {
        Disable => "disable",
        Prefer => "prefer",
        Require => "require",
        VerifyCa => "verifyCa",
        VerifyFull => "verifyFull",
    }
}

wire_enum! {
    /// React `DatabaseObjectKind = 'function' | 'procedure' | 'trigger' |
    /// 'sequence' | 'type'` — the non-relation catalog objects a driver can
    /// list/open.
    ///
    /// Thin mirror of extension-points' union. Driver-api's
    /// `schema_objects::ObjectKind` is the superset (it adds `table`/`view` for
    /// relation-scoped work) and this crate's `connection_views::ObjectKind`
    /// carries the same five literals under connection-view's local name; the
    /// facade's own name and closed set are mirrored here.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum DatabaseObjectKind {
        Function => "function",
        Procedure => "procedure",
        Trigger => "trigger",
        Sequence => "sequence",
        Type => "type",
    }
}

// ---------------------------------------------------------------------------
// Re-export group 3 (the connection half): `SshAuthMethod` and `Value`.
// The query-result half of this group (`ColumnInfo`, `QueryResult`,
// `MultiQueryResult`, `StatementResult`, `QueryStreamEvent`) is deferred —
// see the module docs' inventory table.
// ---------------------------------------------------------------------------

wire_enum! {
    /// React `SshAuthMethod = 'password' | 'private_key' | 'agent'` — how an SSH
    /// tunnel leg authenticates.
    ///
    /// Exists nowhere in Rust yet (driver-api's native `SshTunnelConfig` spells
    /// `authMethod` as a plain `String` with a `"password"` serde default), so
    /// this mirror is the canonical closed union until that side narrows.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum SshAuthMethod {
        Password => "password",
        PrivateKey => "private_key",
        Agent => "agent",
    }
}

/// React `Value` (`@datazen/backend-client`): `string | number | boolean |
/// null | Record<string, unknown> | unknown[]` — one cell of a result row.
///
/// That union is the untagged JSON image of driver-api's richer `Value`
/// enum once it crosses the wire, so the alias is the exact mirror (the
/// crate's `unknown` rule). Cells may be `null`: rows are
/// `Vec<Vec<Option<Value>>>` at their consumers.
pub type Value = serde_json::Value;

// ---------------------------------------------------------------------------
// Re-export group 4: `TunnelKind`, `HttpProxyTunnelConfig`,
// `WebSocketTunnelConfig`, `SavedTunnel` from `@datazen/driver-sdk`.
// ---------------------------------------------------------------------------

/// React `TunnelKind = 'none' | 'ssh' | 'httpProxy' | 'websocket'` — the
/// preferred tunnel strategy of a connection.
///
/// Thin mirror of driver-api's root-exported `TunnelKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TunnelKind {
    None,
    Ssh,
    HttpProxy,
    // camelCase would spell this `webSocket`; the React literal is flat.
    #[serde(rename = "websocket")]
    WebSocket,
}

impl TunnelKind {
    /// The wire spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Ssh => "ssh",
            Self::HttpProxy => "httpProxy",
            Self::WebSocket => "websocket",
        }
    }
}

wire_enum! {
    /// React `HttpProxyTunnelConfig.scheme`'s inline union `'http' | 'https'` —
    /// transport to the proxy itself. React declares it inline with no exported
    /// name; the mirror gives it one.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum HttpProxyScheme {
        Http => "http",
        Https => "https",
    }
}

wire_enum! {
    /// React `WebSocketTunnelConfig.mode`'s inline union `'datazen_v1' |
    /// 'raw_binary'` — the relay protocol. React declares it inline with no
    /// exported name; the mirror gives it one.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum WebSocketMode {
        DatazenV1 => "datazen_v1",
        RawBinary => "raw_binary",
    }
}

/// React `HttpProxyTunnelConfig` — an HTTP CONNECT proxy tunnel (local
/// listener → proxy CONNECT → remote DB). Thin mirror of driver-api's
/// root-exported struct.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpProxyTunnelConfig {
    pub enabled: bool,
    pub host: String,
    /// Proxy port (driver-api twin width).
    pub port: u16,
    /// Transport to the proxy itself.
    pub scheme: HttpProxyScheme,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    /// Extra headers for the CONNECT handshake. `BTreeMap` so two equal
    /// configs serialize byte-identically.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect_timeout_secs: Option<u32>,
}

/// React `WebSocketTunnelConfig` — a WebSocket relay tunnel (local listener
/// → WS relay → remote DB). Thin mirror of driver-api's root-exported
/// struct.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebSocketTunnelConfig {
    pub enabled: bool,
    /// Full URL, e.g. `wss://relay.example.com/v1/tunnel`.
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_token: Option<String>,
    /// Extra headers for the upgrade request. `BTreeMap` so two equal
    /// configs serialize byte-identically.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect_timeout_secs: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ping_interval_secs: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<WebSocketMode>,
}

/// React `SavedTunnel.kind`'s `Exclude<TunnelKind, 'none'>` — a stored
/// tunnel is always one of the three real strategies, never `none`.
/// React spells the narrowing inline; the mirror gives it a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SavedTunnelKind {
    Ssh,
    HttpProxy,
    // camelCase would spell this `webSocket`; the React literal is flat.
    #[serde(rename = "websocket")]
    WebSocket,
}

impl SavedTunnelKind {
    /// The wire spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ssh => "ssh",
            Self::HttpProxy => "httpProxy",
            Self::WebSocket => "websocket",
        }
    }
}

/// React `SavedTunnel` — an independently persisted tunnel definition
/// (`tunnels.json`); connections reference it via
/// [`ConnectionConfig::tunnel_id`].
///
/// Thin mirror of driver-api's root-exported struct. The TS `ssh` leg is
/// `SavedTunnelSshConfig`, documented there as field-identical to
/// `SshTunnelConfig` (the split was a package boundary); this module has
/// no boundary, so [`SshTunnelConfig`] is the leg directly.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedTunnel {
    pub id: String,
    pub name: String,
    pub kind: SavedTunnelKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh: Option<SshTunnelConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_proxy: Option<HttpProxyTunnelConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub websocket: Option<WebSocketTunnelConfig>,
}

// ---------------------------------------------------------------------------
// The file's own interfaces, in the React file's declaration order.
// ---------------------------------------------------------------------------

/// React `SshTunnelConfig` — one SSH tunnel leg with its optional
/// ProxyJump hop.
///
/// Frontend shape: `authMethod` is the closed [`SshAuthMethod`] union (the
/// native driver-api twin spells it a defaulted `String`) and the optional
/// credentials are `?:` (absent stays absent). `jump` recurses.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshTunnelConfig {
    pub enabled: bool,
    pub host: String,
    /// SSH port (driver-api twin width).
    pub port: u16,
    pub username: String,
    pub auth_method: SshAuthMethod,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private_key_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passphrase: Option<String>,
    /// Optional first hop (ProxyJump). Nested `jump` is allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jump: Option<Box<SshTunnelConfig>>,
}

/// React `ConnectionConfig` — the connection form's main shape: what a
/// saved connection is.
///
/// Frontend shape: everything the form does not require is `?:`
/// (absent stays absent). The native driver-api twin is the backend's own
/// DTO — it defaults `connectionTimeout`/`maxPoolSize` and requires
/// `readOnly`/`pinned` — while this facade declares the wire the frontend
/// actually speaks; both parse each other's payloads (serde `Option`
/// accepts absent keys).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionConfig {
    pub id: String,
    pub name: String,
    pub database_type: DatabaseType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// Connection port (driver-api twin width).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    /// Presto/Trino schema within catalog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    pub ssl_mode: SslMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_timeout: Option<u32>,
    /// Host-injected pool size; not typically set in the connection form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_pool_size: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh_tunnel: Option<SshTunnelConfig>,
    /// Preferred tunnel strategy. When absent, inferred from legacy
    /// ssh/http/ws fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tunnel_kind: Option<TunnelKind>,
    /// Reference to a [`SavedTunnel`] in `tunnels.json`. When set, the
    /// runtime resolves tunnel fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tunnel_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_proxy_tunnel: Option<HttpProxyTunnelConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub websocket_tunnel: Option<WebSocketTunnelConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_connected_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_version: Option<String>,
    /// Opaque per-driver connection options (e.g. Redis topology/TLS).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<serde_json::Map<String, Value>>,
    /// When true, the host rejects mutating SQL and row edits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    /// When true, sorted first within the connection group in the
    /// navigator.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
}

/// React `ServerInfo` — the server a live session is talking to.
///
/// Thin content twin of driver-api's `ServerInfo`; kept here as the
/// facade's own declaration because the frontend file declares it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub server_version: String,
    pub server_type: String,
}

/// React `DriverCapabilities` — capabilities reported by the concrete
/// driver for a live database session.
///
/// T128 ported the four-boolean copy `types/connection.ts` declares;
/// `types/index.ts` (the file the app actually imports, and whose own NOTE
/// — "keep new fields in `./index` only" — makes it the authoritative
/// pair) carries six: `supportsOffset` and `hasSchemaLevel` were added
/// there first. The single Rust definition is the enriched six-field shape
/// (T211's reconciliation — one definition, no fork): the kernel's own wire
/// struct (`driver_registry::DriverCapabilities`, the thing that actually
/// serializes) carries all six plus `hasMultiDatabase`, which the frontend
/// view leaves out and serde ignores on decode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverCapabilities {
    pub supports_cancel_query: bool,
    /// True only when the driver implements opaque execution-handle cancel.
    pub supports_query_execution_cancel: bool,
    pub supports_explain: bool,
    pub supports_streaming_results: bool,
    /// Whether the dialect accepts `OFFSET` in pagination (`false` for
    /// Presto/Hive-family engines, which paginate with `LIMIT` only).
    pub supports_offset: bool,
    /// Whether the engine has a real second namespace level (`schema`).
    pub has_schema_level: bool,
}

wire_enum! {
    /// React `TableType = 'table' | 'view' | 'materializedView' |
    /// 'systemTable'` — the relation kinds a catalog lists.
    ///
    /// Thin mirror of driver-api's root-exported `TableType` (same four
    /// literals, same camelCase wire).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum TableType {
        Table => "table",
        View => "view",
        MaterializedView => "materializedView",
        SystemTable => "systemTable",
    }
}

/// React `DatabaseObject` — one non-relation catalog object a driver
/// lists/opens.
///
/// Frontend-narrowed twin of driver-api's `DatabaseObject` (which spells
/// `kind` a plain `String`); `schema` is `?: string | null` because the
/// backend twin emits `null` when the engine has no schema level.
///
/// T128 ported the three-field copy `types/connection.ts` declares;
/// `types/index.ts` (the authoritative pair — see [`DriverCapabilities`]'
/// docs) carries the driver-api twin's three extra legs: the PostgreSQL
/// routine `signature` that disambiguates overloads, and a trigger's
/// `targetSchema`/`targetName` relation. The single Rust definition is
/// the enriched shape (T211's reconciliation). The three legs mirror the
/// twin's own `skip_serializing_if` wire — absent stays absent — while
/// `null` payloads decode (serde `Option` accepts both states).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseObject {
    pub kind: DatabaseObjectKind,
    /// Null on the wire (driver-api twin keeps no skip); absent also
    /// accepted.
    pub schema: Option<String>,
    pub name: String,
    /// PostgreSQL routine identity arguments. This disambiguates
    /// overloaded functions/procedures without putting SQL syntax into
    /// `name`. Absent stays absent (the twin's own skip).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    /// Relation attached to a trigger, when exposed by the driver — its
    /// schema leg. Absent stays absent (the twin's own skip).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_schema: Option<String>,
    /// Relation attached to a trigger, when exposed by the driver — its
    /// name leg. Absent stays absent (the twin's own skip).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_name: Option<String>,
}

/// React `PrivilegeGrant` — one row of a privilege listing.
///
/// `objectSchema` is `?: string | null` — null on the wire from the
/// driver-api twin's `Option<_>` without skip.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivilegeGrant {
    pub grantee: String,
    /// Null on the wire (driver-api twin keeps no skip); absent also
    /// accepted.
    pub object_schema: Option<String>,
    pub object_name: String,
    pub privilege: String,
}

/// React `TableInfo` — one relation as the navigator's tree lists it.
///
/// The React comment on `schema`/`rowCount` is the facade's own wire
/// lesson: driver-api declares both as `Option<_>` without
/// `skip_serializing_if`, so serde puts `null` on the wire — `?:` alone
/// would silently reject the backend's own payload. The mirror keeps that
/// truth: both keys stay present, `None` serializes as an explicit `null`,
/// and an absent key still deserializes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableInfo {
    pub name: String,
    /// Null on the wire (see the struct docs); absent also accepted.
    pub schema: Option<String>,
    pub table_type: TableType,
    /// Catalog row count, often an estimate (`i64`: the driver-api twin
    /// width). Null on the wire; absent also accepted.
    pub row_count: Option<i64>,
}

/// React `ColumnSchema` — one column of a table's schema.
///
/// Frontend-narrowed twin of driver-api's `ColumnSchema` (which requires
/// `comment`/`isPrimaryKey`/`isAutoIncrement` and defaults deferrability
/// concerns elsewhere); `defaultValue` is `?: string | null` — the
/// backend twin emits `null` — while the flags and comment are plain `?:`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ColumnSchema {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    /// Null on the wire (driver-api twin keeps no skip); absent also
    /// accepted.
    pub default_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_primary_key: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_auto_increment: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// React `IndexInfo` — one index of a table's schema.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct IndexInfo {
    pub name: String,
    pub columns: Vec<String>,
    pub is_unique: bool,
    pub is_primary: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index_type: Option<String>,
}

wire_enum! {
    /// React `ForeignKeyInfo.deferrability`'s inline union `'unknown' |
    /// 'notDeferrable' | 'deferrableInitiallyImmediate' |
    /// 'deferrableInitiallyDeferred'` — the constraint's deferral behavior.
    /// React declares it inline with no exported name; the mirror gives it
    /// one. Content twin of driver-api's `ForeignKeyDeferrability`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum ForeignKeyDeferrability {
        Unknown => "unknown",
        NotDeferrable => "notDeferrable",
        DeferrableInitiallyImmediate => "deferrableInitiallyImmediate",
        DeferrableInitiallyDeferred => "deferrableInitiallyDeferred",
    }
}

/// React `ForeignKeyInfo` — one declared foreign key of a table's schema.
///
/// Frontend-narrowed twin of driver-api's `ForeignKeyInfo` (which requires
/// `onUpdate`/`onDelete` as strings and defaults `deferrability`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ForeignKeyInfo {
    pub name: String,
    pub columns: Vec<String>,
    pub referenced_table: String,
    pub referenced_columns: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_update: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_delete: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deferrability: Option<ForeignKeyDeferrability>,
}

/// React `TableSchema` — a whole table's schema as the DDL/schema panels
/// consume it.
///
/// Frontend-narrowed twin of driver-api's `TableSchema` (which additionally
/// carries `checkConstraints` and `tableOptions` — the metadata family's
/// facts, never rendered by these panels).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TableSchema {
    pub table_name: String,
    pub columns: Vec<ColumnSchema>,
    pub primary_keys: Vec<String>,
    pub indexes: Vec<IndexInfo>,
    pub foreign_keys: Vec<ForeignKeyInfo>,
}

/// React `ForeignKeyTargetRef` — the referenced side of a foreign key, as
/// the host resolved it (DB-07).
///
/// The host is the only authority on where the target lives: the driver's
/// `referenced_table` differs per driver (PostgreSQL prefixes the schema,
/// MySQL and SQLite do not), so the front end must never split that string
/// itself. Field-for-field twin of backend-client's `ForeignKeyTargetRef`
/// — that port is the cross-shape contract, this is the host-side mirror.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForeignKeyTargetRef {
    /// Target database.
    pub database: String,
    /// Target namespace; `null` when the driver has no schema level
    /// (required-but-nullable: no skip, key stays present).
    pub schema: Option<String>,
    /// Target table.
    pub table: String,
    /// The referenced columns, in the same order as the local columns.
    pub columns: Vec<String>,
    /// The type names of `columns`, in the same order.
    pub data_types: Vec<String>,
    /// The effective primary key of the target table.
    pub primary_keys: Vec<String>,
    /// The referenced columns are covered by a primary key or a unique
    /// index.
    pub unique: bool,
    /// The candidate limit that was actually applied.
    pub candidate_limit: u64,
}

/// React `ForeignKeyTargetResolution` — the result of resolving a foreign
/// key (DB-07).
///
/// `exists: false` means the target table is readable but the referenced
/// row is gone — a successful answer, not an error.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForeignKeyTargetResolution {
    pub target: ForeignKeyTargetRef,
    pub exists: bool,
    /// Candidate rows: each cell a [`Value`] or `null`.
    pub candidates: Vec<Vec<Option<Value>>>,
    pub truncated: bool,
}

/// React `ResolveForeignKeyTargetsRequest` — the request of a
/// foreign-key resolution (DB-07). Field-for-field twin of
/// backend-client's `ResolveForeignKeyTargetsRequest`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveForeignKeyTargetsRequest {
    pub db_session_id: String,
    /// `?: string | null`: null on the wire when set to `None`; absent
    /// also accepted.
    pub database: Option<String>,
    /// `?: string | null`: null on the wire when set to `None`; absent
    /// also accepted.
    pub schema: Option<String>,
    pub table: String,
    /// `?: string | null`: null on the wire when set to `None`; absent
    /// also accepted.
    pub qualified_table: Option<String>,
    /// The local columns of the foreign key, in pairing order.
    pub columns: Vec<String>,
    /// Disambiguates two constraints over the same columns.
    /// `?: string | null`: null on the wire when set to `None`; absent
    /// also accepted.
    pub constraint_name: Option<String>,
    /// The local column values, positionally paired with `columns`.
    pub values: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
}

/// React `ExplainPlanDetail` — one `key`/`value` line of a plan node's
/// details.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplainPlanDetail {
    pub key: String,
    pub value: String,
}

/// React `ExplainPlanNode` — one node of an explain plan tree; `children`
/// recurses.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplainPlanNode {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<i64>,
    pub details: Vec<ExplainPlanDetail>,
    pub children: Vec<ExplainPlanNode>,
}

/// React `ExplainResult` — one explain run's output: the raw text, the
/// parsed JSON, and the host-normalized tree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplainResult {
    pub plan_text: String,
    /// Opaque driver JSON (the crate's `unknown` rule).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_json: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_tree: Option<ExplainPlanNode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_cost: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_rows: Option<i64>,
}

/// React `QueryHistoryEntry` — one executed statement as the history
/// panel lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryHistoryEntry {
    pub id: String,
    pub connection_id: String,
    pub database: String,
    /// Schema namespace when known (PG `search_path` is not
    /// session-tracked yet → usually absent). `?: string | null`: null on
    /// the wire when set to `None`; absent also accepted.
    pub schema: Option<String>,
    pub sql: String,
    pub executed_at: String,
    pub execution_time_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows_affected: Option<u64>,
    pub success: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}

/// React `ContextEntry` — one entry of an AI context tree (a file, a
/// directory with children, …); `children` recurses.
///
/// The facade's `ContextKind`/`ContextItem` siblings are not redefined
/// here — `crate::context_items` is their documented Rust home.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<ContextEntry>>,
}

#[cfg(test)]
mod tests;

/// Navigator group identities shared with the saved-folder repository.
pub const RECENT_CONNECTION_LIMIT: usize = 5;
pub const RECENT_GROUP_KEY: &str = "__recent__";
pub const PINNED_GROUP_KEY: &str = "__pinned__";
