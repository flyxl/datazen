//! Typed vocabulary for live native migration tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferSide {
    Source,
    Target,
}

impl TransferSide {
    pub fn key(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Target => "target",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferChoice {
    pub connection_id: String,
    pub table: Option<String>,
}

/// Only a verified SQLite file can authorize repeating a failed Schema Diff read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqliteSchemaCatalogFailure {
    pub message: String,
    pub retry_file: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeSqlScope {
    pub engine: String,
    pub database: String,
    pub schema: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferCatalog {
    pub choice: TransferChoice,
    pub tables: Vec<String>,
    pub columns: Vec<String>,
    /// Opaque physical identity; the worker checks it again before executing.
    pub identity: String,
    pub read_only: bool,
    pub sql_scope: Option<NativeSqlScope>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferEndpoint {
    pub connection_id: String,
    pub table: String,
    pub identity: String,
    pub sql_scope: Option<NativeSqlScope>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeTransferRequest {
    pub source: TransferEndpoint,
    pub target: TransferEndpoint,
    pub columns: Vec<(String, String)>,
    /// Required for server-to-server writes, supplied by the read-only review.
    pub reviewed_schema: Option<String>,
}

/// A read-only request. Unlike transfer, it carries no mappings or write mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqliteReadComparison {
    pub source: TransferEndpoint,
    pub target: TransferEndpoint,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeSchemaDiff {
    pub missing_on_target: Vec<String>,
    pub extra_on_target: Vec<String>,
    /// Column name plus the attributes that differ (not executable SQL).
    pub changed: Vec<(String, Vec<String>)>,
    /// None when either catalog has unrepresented SQLite syntax.
    pub objects: Option<NativeSchemaObjects>,
    pub unresolved: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeSchemaObjects {
    pub checks: NativeNamedDefinitionDiff,
    pub indexes: NativeNamedDefinitionDiff,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeNamedDefinitionDiff {
    /// Object name and descriptive definition, not a deploy operation.
    pub expected_on_target: Vec<(String, String)>,
    pub unexpected_on_target: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeSyncPreview {
    pub source_only: usize,
    pub changed: usize,
    pub unchanged: usize,
    pub target_only: usize,
    /// Existing column names and the exact number of changed (updated) rows
    /// in which each differs. This never carries values or row identities.
    pub changed_columns: Vec<(String, usize)>,
    pub omitted_changed_columns: usize,
}

pub const NATIVE_SYNC_ROW_LIMIT: u32 = 1000;

/// Operation scopes used by the persisted migration run history.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MigrationOperation {
    SchemaDiff,
    DataSync,
    DataTransfer,
}

impl MigrationOperation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SchemaDiff => "schemaDiff",
            Self::DataSync => "dataSync",
            Self::DataTransfer => "dataTransfer",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeMigrationHistoryRow {
    pub id: String,
    pub status: String,
    pub outcome: String,
    pub phase: String,
    pub profile_id: Option<String>,
    pub profile_revision: Option<String>,
    pub started_at: String,
    pub selected_count: u64,
    pub committed_count: u64,
    pub failed_count: u64,
    pub conflict_count: u64,
    pub rollback_outcome: String,
    pub error_summary: Option<String>,
}
