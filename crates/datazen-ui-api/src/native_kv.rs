//! Native key-value workbench protocol. The provider validates console requests.

pub(super) mod search;

use serde::Deserialize;

/// UI routing only. Native operations still require an admitted live handle.
pub const WORKBENCH_ENGINE: &str = "redis";

impl crate::ConnectionProfile {
    pub fn uses_kv_workbench(&self) -> bool {
        self.engine == WORKBENCH_ENGINE
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KvRead {
    pub connection_id: String,
    pub session_generation: u32,
    pub request_id: u64,
    pub db_index: Option<u32>,
    pub kind: KvReadKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KvReadKind {
    Scan {
        cursor: u64,
        pattern: String,
        key_type: RedisKeyType,
        persistent: bool,
    },
    /// One standalone, names-only SCAN MATCH round, scoped to an attached DB.
    ZipPatternPage {
        pattern: String,
        cursor: u64,
    },
    MemberScan {
        key: String,
        kind: KvMemberKind,
        cursor: u64,
        pattern: String,
    },
    /// Read-only exact UTF-8 Hash field scan, tied to one owned detail.
    HashScan {
        key: String,
        cursor: u64,
        pattern: String,
    },
    Folder {
        prefix: String,
        cursor: u64,
        key_type: RedisKeyType,
    },
    Detail {
        key: String,
    },
    /// Explicit Overview key jump; returns the same Detail reply.
    OverviewDetail {
        key: String,
    },
    /// Connection-scoped, never dispatched to Redis.
    OverviewRecent(KvOverviewRecentOp),
    /// Browse a nonzero page of an already selected List.
    ListPage {
        key: String,
        offset: usize,
    },
    Edit {
        key: String,
        change: KvChange,
    },
    /// Read-only server slow log, requested by the owning DB pane.
    SlowLog,
    /// Read-only XINFO GROUPS for the exact selected stream.
    StreamGroups {
        key: String,
    },
    /// A host-owned group operation for one concrete database pane incarnation.
    PubSubGroups {
        pane: u64,
        action: KvPubSubAction,
    },
    Tool(KvTool),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KvReply {
    Page(KvPage),
    ZipPatternPage(KvZipPatternPage),
    MemberScan(KvMemberPage),
    HashScan(KvHashPage),
    Folder(KvFolderPage),
    Detail(KvDetail),
    ListPage(KvListPage),
    Edited,
    CreatedTypedKey(KvCreateKeyOutcome),
    SlowLog(Vec<KvSlowLogEntry>),
    StreamGroups(Vec<KvStreamGroup>),
    PubSubGroups(KvPubSubGroups),
    Console(Vec<KvConsoleResult>),
    Overview(KvOverview),
    OverviewRecent(KvOverviewRecentReply),
    Tool(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KvOverviewRecentOp {
    Load,
    ConfirmVisit { detail_request_id: u64 },
    Clear,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KvOverviewRecentReply {
    Loaded(Vec<KvOverviewRecentEntry>),
    VisitSaved,
    Cleared,
    SessionOnly,
    Unavailable,
}

/// Shared by the in-memory overview and the private V1 history bucket.
/// A key can contain sensitive data. Never include it in diagnostics.
#[derive(Clone, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KvOverviewRecentEntry {
    pub db: u32,
    pub key: String,
    pub kind: RedisKeyType,
    pub visited_ms: u64,
}

impl KvOverviewRecentEntry {
    pub const LIMIT: usize = 10;

    pub fn from_detail(db: u32, key: &str, detail: &KvDetail, visited_ms: u64) -> Self {
        Self {
            db,
            key: key.into(),
            kind: RedisKeyType::from_token(&detail.key_type),
            visited_ms,
        }
    }

    pub fn same_key(&self, other: &Self) -> bool {
        self.db == other.db && self.key == other.key
    }
}

impl std::fmt::Debug for KvOverviewRecentEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KvOverviewRecentEntry")
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KvCreateKeyOutcome {
    Created,
    AlreadyExists,
    Conflict,
    Unsupported,
    Unknown,
}

#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum KvCreateKeyValue {
    Hash { field: String, value: String },
    List { element: String },
    Set { member: String },
    ZSet { member: String, score: String },
}

impl std::fmt::Debug for KvCreateKeyValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KvCreateKeyValue").finish_non_exhaustive()
    }
}

impl KvCreateKeyValue {
    pub fn is_valid_for(&self, key: &str) -> bool {
        let bounded = |s: &str| s.len() <= 4096 && !s.chars().any(char::is_control);
        if key.is_empty() || key.len() > 1024 || !bounded(key) {
            return false;
        }
        match self {
            Self::Hash { field, value } => bounded(field) && bounded(value),
            Self::List { element } => bounded(element),
            Self::Set { member } => bounded(member),
            Self::ZSet { member, score } => {
                bounded(member)
                    && score.len() <= 128
                    && score.parse::<f64>().is_ok_and(f64::is_finite)
            }
        }
    }
}

pub const KV_OVERVIEW_BIG_KEYS_LIMIT: usize = 3;

#[derive(Clone, PartialEq, Eq)]
pub struct KvOverviewBigKey {
    pub key: String,
    pub bytes: u64,
    pub key_type: Option<String>,
    pub ttl_ms: Option<i64>,
    pub missing: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub struct KvOverviewBigKeys {
    pub db_index: u32,
    pub truncated: bool,
    pub rows: Vec<KvOverviewBigKey>,
}

impl std::fmt::Debug for KvOverviewBigKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KvOverviewBigKeys").finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum KvOverviewBigKeysStatus {
    Ready(KvOverviewBigKeys),
    Unauthorized,
    Failed,
    #[default]
    Unavailable,
}

/// Overview-only projection from the already-issued INFO reply.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KvOverview {
    pub summary: String,
    pub memory: KvOverviewMemory,
    pub big_keys: KvOverviewBigKeysStatus,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KvOverviewMemory {
    /// Exact Redis used_memory bytes; absent or malformed values remain unknown.
    pub used_bytes: Option<u64>,
    /// Exact Redis maxmemory bytes; Some(0) means no configured limit.
    pub max_bytes: Option<u64>,
}

#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct KvStreamGroup {
    pub name: String,
    pub consumers: u64,
    pub pending: u64,
    pub last_delivered_id: String,
}

impl std::fmt::Debug for KvStreamGroup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KvStreamGroup").finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KvMemberKind {
    Set,
    ZSet,
}

#[derive(Clone, PartialEq, Eq)]
pub enum KvMemberRows {
    Set(Vec<String>),
    /// Exact member and finite score text (None for an unknown/nonfinite score).
    ZSet(Vec<(String, Option<String>)>),
}

impl std::fmt::Debug for KvMemberRows {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("KvMemberRows { .. }")
    }
}

/// A whole server batch. Cursor zero is completion, not a row count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KvMemberPage {
    pub cursor: u64,
    pub rows: KvMemberRows,
}

/// Bounded display projection of one accepted read-only Console command.
#[derive(Clone, PartialEq, Eq)]
pub enum KvConsoleResult {
    Success { text: String, truncated: bool },
    ReadFailed,
    Rejected,
}

impl std::fmt::Debug for KvConsoleResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Success { truncated, .. } => f
                .debug_struct("Success")
                .field("truncated", truncated)
                .finish_non_exhaustive(),
            Self::ReadFailed => f.write_str("ReadFailed"),
            Self::Rejected => f.write_str("Rejected"),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum KvPubSubAction {
    Add { channels: String, patterns: String },
    Remove { group: u64 },
    Read,
    Close,
}

#[derive(Clone, PartialEq, Eq)]
pub struct KvPubSubGroup {
    /// Opaque, host-minted pane-local ID; never the driver's ID.
    pub id: u64,
    pub channels: Vec<String>,
    pub patterns: Vec<String>,
}

impl std::fmt::Debug for KvPubSubAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Add { .. } => f.write_str("Add"),
            Self::Remove { group } => f.debug_tuple("Remove").field(group).finish(),
            Self::Read => f.write_str("Read"),
            Self::Close => f.write_str("Close"),
        }
    }
}

impl std::fmt::Debug for KvPubSubGroup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KvPubSubGroup")
            .field("id", &self.id)
            .field("channel_count", &self.channels.len())
            .field("pattern_count", &self.patterns.len())
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KvPubSubGroups {
    pub groups: Vec<KvPubSubGroup>,
    pub messages: KvPubSubSnapshot,
}

/// Oldest-first observations attributed only to the request's current subscription.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KvPubSubSnapshot {
    pub rows: Vec<KvPubSubMessage>,
    /// Monotonic host capture cursor at snapshot time, even if no owned rows remain.
    pub high_water: u64,
}

#[derive(Clone, PartialEq, Eq)]
pub struct KvPubSubMessage {
    pub id: u64,
    pub timestamp_ms: u64,
    pub channel: String,
    pub payload: String,
}

impl std::fmt::Debug for KvPubSubMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KvPubSubMessage")
            .field("id", &self.id)
            .field("timestamp_ms", &self.timestamp_ms)
            .finish_non_exhaustive()
    }
}

/// Safe projection: no arguments, keys, values or client names cross the UI boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KvSlowLogEntry {
    pub id: u64,
    /// Unix seconds, as reported by the server.
    pub timestamp: i64,
    pub duration_us: u64,
    pub command: String,
    pub client_addr: Option<String>,
}

#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct KvZipPatternPage {
    pub next_cursor: u64,
    pub keys: Vec<String>,
    /// The page exceeded a hard bound. A zero cursor is not completion in this state.
    pub overflow: bool,
}

impl std::fmt::Debug for KvZipPatternPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KvZipPatternPage")
            .field("next_cursor", &self.next_cursor)
            .field("key_count", &self.keys.len())
            .field("overflow", &self.overflow)
            .finish()
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct KvPage {
    pub cursor: u64,
    pub keys: Vec<KvKey>,
    pub truncated: bool,
    #[serde(skip)]
    pub writable: bool,
    /// A host-confirmed writable standalone route for typed create-only.
    #[serde(skip)]
    pub create_typed_keys: bool,
    #[serde(skip)]
    pub db_index: u32,
    #[serde(skip)]
    pub databases: Vec<u32>,
    #[serde(skip)]
    pub cluster: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct KvFolderPage {
    pub children: Vec<KvFolderChild>,
    pub cursor: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum KvFolderChild {
    Folder { prefix: String },
    Key { key: String },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RedisKeyType {
    #[default]
    #[serde(rename = "unknown")]
    Any,
    String,
    Hash,
    List,
    Set,
    #[serde(rename = "zset")]
    SortedSet,
    Stream,
}

impl RedisKeyType {
    fn from_token(value: &str) -> Self {
        let mut kind = Self::Any.next();
        while let Some(token) = kind.token() {
            if token == value {
                return kind;
            }
            kind = kind.next();
        }
        Self::Any
    }

    pub fn token(self) -> Option<&'static str> {
        match self {
            Self::Any => None,
            Self::String => Some("string"),
            Self::Hash => Some("hash"),
            Self::List => Some("list"),
            Self::Set => Some("set"),
            Self::SortedSet => Some("zset"),
            Self::Stream => Some("stream"),
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Any => Self::String,
            Self::String => Self::Hash,
            Self::Hash => Self::List,
            Self::List => Self::Set,
            Self::Set => Self::SortedSet,
            Self::SortedSet => Self::Stream,
            Self::Stream => Self::Any,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct KvKey {
    pub key: String,
    pub key_type: String,
    pub ttl: i64,
}

/// Read-only prefix from the same raw String reply as the detail preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KvStringHex {
    pub bytes: Vec<u8>,
    /// Length of the complete decoded value, not a separate STRLEN observation.
    pub byte_len: usize,
}

impl KvStringHex {
    pub fn from_bytes(bytes: &[u8]) -> Self {
        Self {
            bytes: bytes[..bytes.len().min(256)].to_vec(),
            byte_len: bytes.len(),
        }
    }
}

#[cfg(test)]
mod hex_prefix_tests {
    use super::KvStringHex;

    #[test]
    fn preserves_binary_and_empty_values_and_bounds_the_prefix() {
        let bytes: Vec<u8> = (0..=255).chain([0xff, 0]).collect();
        let hex = KvStringHex::from_bytes(&bytes);
        assert_eq!(hex.bytes, bytes[..256]);
        assert_eq!(hex.byte_len, 258);
        let empty = KvStringHex::from_bytes(&[]);
        assert!(empty.bytes.is_empty());
        assert_eq!(empty.byte_len, 0);
    }
}

pub const KV_LIST_PAGE_SIZE: usize = 16;
pub const KV_LIST_MAX_OFFSET: usize = KV_LIST_PAGE_SIZE * 4095;

/// One browse-only snapshot. Absolute, zero-based indexes are not stable
/// identities if another Redis client changes the list between reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KvListPage {
    pub offset: usize,
    pub rows: Vec<(usize, String)>,
    pub has_next: bool,
}

/// Complete accepted HSCAN bucket, with exact UTF-8 field/value pairs.
#[derive(Clone, PartialEq, Eq)]
pub struct KvHashPage {
    pub cursor: u64,
    pub rows: Vec<(String, String)>,
}

impl std::fmt::Debug for KvHashPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KvHashPage")
            .field("rows", &self.rows.len())
            .finish_non_exhaustive()
    }
}

/// Bounded display-only rows from a single collection preview, not a total
/// or a source of exact data for edits. Cell text may be clipped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KvCollectionPreview {
    /// Bounded display only; partial means more rows than this preview.
    Hash {
        rows: Vec<(String, String)>,
        partial: bool,
    },
    /// (zero-based index, value)
    List(Vec<(usize, String)>),
    Set(Vec<String>),
    /// (member, score as returned by the driver)
    ZSet(Vec<(String, String)>),
    Stream(Vec<KvStreamPreviewRow>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KvStreamPreviewRow {
    pub id: String,
    pub fields: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KvDetail {
    pub key_type: String,
    pub ttl: i64,
    pub preview: String,
    pub string_edit: Option<String>,
    pub string_hex: Option<KvStringHex>,
    pub list_has_next: bool,
    pub collection_preview: Option<KvCollectionPreview>,
    pub hash_fields: Vec<(String, String)>,
    pub collection_edits: Vec<(String, KvCollectionEdit, String)>,
}

/// Existing-value edits only. The worker checks profile permissions again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KvChange {
    String {
        expected: String,
        value: String,
    },
    Hash {
        field: String,
        expected: String,
        value: String,
    },
    Collection {
        target: KvCollectionEdit,
        expected: String,
        value: String,
    },
    Ttl {
        expected_type: String,
        seconds: i64,
    },
}

pub const KV_EDIT_MAX_BYTES: usize = 4096;
pub const KV_TTL_MAX_SECONDS: i64 = 31_536_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RedisValueCodec {
    #[default]
    MessagePack,
    Base64,
    Gzip,
    Zlib,
    Deflate,
}

impl RedisValueCodec {
    pub fn token(self) -> &'static str {
        match self {
            Self::MessagePack => "msgpack",
            Self::Base64 => "base64",
            Self::Gzip => "gzip",
            Self::Zlib => "zlib",
            Self::Deflate => "deflate",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::MessagePack => Self::Base64,
            Self::Base64 => Self::Gzip,
            Self::Gzip => Self::Zlib,
            Self::Zlib => Self::Deflate,
            Self::Deflate => Self::MessagePack,
        }
    }
}

/// Ordered pairs of command name and support for loaded-key suggestions.
/// Suggestions are display hints only and never grant execution permission.
pub type KvConsoleCommands = &'static [(&'static str, bool)];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KvTool {
    Console(String),
    ConsoleBatch(Vec<String>),
    Overview,
    Info,
    SlowLog,
    MemorySample,
    ClusterNodes,
    KeyProperties(String),
    DecodeString {
        key: String,
        codec: RedisValueCodec,
    },
    StreamGroups(String),
    StreamConsumers {
        key: String,
        group: String,
    },
    StreamPending {
        key: String,
        group: String,
    },
    StreamCreateGroup {
        key: String,
        group: String,
    },
    StreamAck {
        key: String,
        group: String,
        entry: String,
    },
    SearchStart {
        query: String,
        pattern: String,
    },
    SearchNext,
    SearchStop,
    MonitorStart,
    MonitorRead,
    MonitorStop,
    Publish {
        channel: String,
        message: String,
    },
    Export {
        keys: Vec<String>,
        path: std::path::PathBuf,
    },
    Import {
        path: std::path::PathBuf,
    },
    CreateString {
        key: String,
        value: String,
    },
    CreateTypedKey {
        key: String,
        initial: KvCreateKeyValue,
    },
    RenameKey {
        key: String,
        target: String,
    },
    DeleteMarked {
        keys: Vec<String>,
        confirmation: String,
    },
    DeleteKey {
        key: String,
        confirmation: String,
    },
}

/// Probe failures are closed values. Raw driver errors never reach the form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KvProbeError {
    DraftRejected,
    Unavailable,
    NotLinked,
    TimedOut,
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KvTopology {
    #[default]
    Standalone,
    Sentinel,
    Cluster,
}

impl KvTopology {
    pub fn label(self) -> &'static str {
        match self {
            Self::Standalone => "standalone",
            Self::Sentinel => "sentinel",
            Self::Cluster => "cluster",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Standalone => Self::Sentinel,
            Self::Sentinel => Self::Cluster,
            Self::Cluster => Self::Standalone,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KvConnectionOptions {
    pub topology: KvTopology,
    pub sentinel_master: String,
    pub nodes: String,
    pub tls_ca: String,
    pub tls_cert: String,
    pub tls_key: String,
    pub tls: bool,
    pub read_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KvCollectionEdit {
    ListIndex(usize),
    ListAppend,
    ListRemoveHead(String),
    HashAdd,
    HashRemove { field: String, previous: String },
    SetAdd,
    SetRemove(String),
    SortedSetScore(String),
    SortedSetAdd,
    SortedSetRemove { member: String, score: String },
    StreamAppend,
    JsonRoot,
}
