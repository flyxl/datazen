//! Workspace SQL snippets, favorites, and connection-scoped/global query history.

/// One saved favorite query (T6): the desktop's `.sql`-file favorite as the
/// UI sees it. The id is the file name's stem — a ULID the host mints, a
/// rename changes the title, never the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FavoriteSpec {
    pub id: String,
    /// Owning persisted connection id ("" for an unsaved editor).
    pub connection: String,
    pub title: String,
    pub sql: String,
}

/// Metadata for snippets edited through the native Settings form.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnippetMetadata {
    pub id: String,
    pub description: String,
}

/// One saved SQL snippet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snippet {
    pub name: String,
    pub sql: String,
    pub metadata: Option<SnippetMetadata>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GlobalQueryHistoryEpoch(pub u64);

/// Read-only global history at the Connections landing page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlobalQueryHistoryRequest {
    pub connection_id: Option<String>,
    pub database: Option<String>,
    pub schema: Option<String>,
    pub search: String,
    pub range_days: Option<u32>,
    pub order: GlobalQueryHistoryOrder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlobalQueryHistoryOrder {
    Recent,
    Oldest,
    Slowest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlobalQueryHistoryEntry {
    pub connection_id: String,
    pub record: QueryHistoryRecord,
    pub schema: Option<String>,
    pub execution_time_ms: u64,
    pub rows_affected: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlobalQueryHistoryPage {
    pub entries: Vec<GlobalQueryHistoryEntry>,
    pub total: u64,
}

/// A connection-scoped page of the native host's persisted SQL history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryHistorySnapshot {
    /// Active logical database for the requested connection, not the file path.
    pub current_database: Option<String>,
    pub entries: Vec<ToolbarQueryHistoryEntry>,
    pub total: u64,
}

/// Additional persisted metadata for the connection-scoped toolbar only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolbarQueryHistoryEntry {
    pub record: QueryHistoryRecord,
    pub execution_time_ms: u64,
    pub rows_affected: Option<u64>,
}

pub const TOOLBAR_QUERY_HISTORY_SEARCH_MAX_BYTES: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolbarQueryHistoryScope {
    Current,
    All,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ToolbarQueryHistorySearchRequest {
    pub connection_id: String,
    pub scope: ToolbarQueryHistoryScope,
    /// The editor's logical selected database, not a path or a driver command.
    /// None lets the matching worker session supply its current database.
    pub selected_database: Option<String>,
    pub search: String,
}

// AdapterJob has a Debug implementation; don't let generic diagnostics print
// the search text, profile ID or database selection through it.
impl std::fmt::Debug for ToolbarQueryHistorySearchRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolbarQueryHistorySearchRequest")
            .field("scope", &self.scope)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolbarQueryHistoryEffectiveScope {
    Current(String),
    All,
    AllBecauseCurrentAbsent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolbarQueryHistoryGroup {
    /// None is the unknown bucket after existing label normalization.
    pub database: Option<String>,
    pub total: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolbarQueryHistorySearchPage {
    pub effective_scope: ToolbarQueryHistoryEffectiveScope,
    /// Unfiltered connection inventory, newest group first.
    pub groups: Vec<ToolbarQueryHistoryGroup>,
    pub connection_total: u64,
    /// Matches in the effective scope before the page cap.
    pub matched_total: u64,
    pub entries: Vec<ToolbarQueryHistoryEntry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolbarQueryHistorySearchError {
    InvalidSearch,
    SessionChanged,
    Unavailable,
}

/// Narrow live ownership receipt. Debug intentionally excludes the connection
/// identifier and the opaque attachment token.
#[derive(Clone, PartialEq, Eq)]
pub struct ToolbarFavoritesOwner {
    pub connection_id: String,
    pub session_generation: u32,
    pub attachment_token: String,
}

impl std::fmt::Debug for ToolbarFavoritesOwner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolbarFavoritesOwner")
            .field("session_generation", &self.session_generation)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ToolbarFavoriteRow {
    pub favorite: FavoriteSpec,
    pub artifact: [u8; 32],
    pub version: [u8; 32],
}

#[derive(Clone, PartialEq, Eq)]
pub struct ToolbarFavoritesSnapshot {
    pub owner: ToolbarFavoritesOwner,
    pub root_instance: [u8; 32],
    pub rows: Vec<ToolbarFavoriteRow>,
}

impl std::fmt::Debug for ToolbarFavoritesSnapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolbarFavoritesSnapshot")
            .field("rows", &self.rows.len())
            .finish_non_exhaustive()
    }
}

/// Failures do not certify identity of a previous snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolbarFavoritesError {
    Unavailable,
    Invalid,
    Bounds,
    Changed,
    SessionChanged,
    RootChanged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryHistoryRecord {
    pub id: String,
    pub database: Option<String>,
    pub executed_at: String,
    pub sql: String,
    pub success: bool,
    pub error_message: Option<String>,
}
