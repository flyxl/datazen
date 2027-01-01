//! Typed vocabulary for live native migration tools.
use crate::native_transfer_scope::{SourceSelection, SourceSelectionReview};

/// Selection hints for the migration UI. The worker revalidates each request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MigrationEngines {
    pub targets: Vec<MigrationTarget>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MigrationTarget {
    pub id: String,
    pub kind: MigrationTargetKind,
    pub catalog: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MigrationTargetKind {
    File,
    Server,
}

impl MigrationTarget {
    pub fn file(id: impl Into<String>, catalog: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            kind: MigrationTargetKind::File,
            catalog: Some(catalog.into()),
        }
    }

    pub fn server(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            kind: MigrationTargetKind::Server,
            catalog: None,
        }
    }
}

impl MigrationEngines {
    pub fn supports(&self, engine: &str, servers: bool) -> bool {
        self.targets.iter().any(|target| {
            target.id == engine && (servers || target.kind == MigrationTargetKind::File)
        })
    }

    pub fn supports_server(&self, engine: &str) -> bool {
        self.targets
            .iter()
            .any(|target| target.id == engine && target.kind == MigrationTargetKind::Server)
    }

    pub fn is_file(&self, engine: &str) -> bool {
        self.targets
            .iter()
            .any(|target| target.id == engine && target.kind == MigrationTargetKind::File)
    }

    pub fn file_engine(&self) -> Option<&str> {
        self.targets
            .iter()
            .find(|target| target.kind == MigrationTargetKind::File)
            .map(|target| target.id.as_str())
    }

    pub fn valid_file_scope(&self, database: Option<&str>, schema: Option<&str>) -> bool {
        self.targets
            .iter()
            .filter(|target| target.kind == MigrationTargetKind::File)
            .filter_map(|target| target.catalog.as_deref())
            .any(|catalog| {
                [database, schema]
                    .into_iter()
                    .flatten()
                    .all(|name| name == catalog)
            })
    }

    pub fn engine<'a>(&'a self, scope: Option<&'a NativeSqlScope>) -> &'a str {
        scope
            .map(|scope| scope.engine.as_str())
            .or_else(|| self.file_engine())
            .unwrap_or_default()
    }
}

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
    /// Explicit namespace selected by the user or restored from a migration profile.
    pub requested_scope: Option<NativeSqlScope>,
    pub connection_id: String,
    pub table: Option<String>,
}

/// Only a verified database file can authorize repeating a failed Schema Diff read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileSchemaCatalogFailure {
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
    /// Switchable namespaces for this SQL endpoint, when supported.
    pub scope_databases: Vec<String>,
    pub scope_schemas: Vec<String>,
    pub choice: TransferChoice,
    pub tables: Vec<String>,
    pub columns: Vec<String>,
    pub column_types: Vec<TransferColumnType>,
    pub primary_keys: Vec<String>,
    /// Opaque physical identity; the worker checks it again before executing.
    pub identity: String,
    pub read_only: bool,
    pub sql_scope: Option<NativeSqlScope>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferColumnType {
    pub column: String,
    pub source_native_type: String,
    pub suggested_targets: std::collections::BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferEndpoint {
    /// The SQL scope was chosen explicitly instead of using the saved connection defaults.
    pub explicit_scope: bool,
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
    pub options: NativeDatabaseTransferOptions,
    pub source_selection: SourceSelection,
    /// Required for server and scoped writes, issued by the read-only review.
    pub reviewed_schema: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeTransferReview {
    pub fingerprint: String,
    pub source_selection: SourceSelectionReview,
}

/// Settings for inserting data into an existing database table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeDatabaseTransferOptions {
    pub batch_size: u32,
    pub stop_on_error: bool,
}

impl Default for NativeDatabaseTransferOptions {
    fn default() -> Self {
        Self {
            batch_size: 500,
            stop_on_error: true,
        }
    }
}

/// Only a native save dialog may mint this destination. Its native path
/// remains owned by the Transfer window's host adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeSqlFileDestination {
    pub token: String,
    pub display_name: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NativeSqlFileEncoding {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NativeSqlFileCompression {
    #[default]
    None,
    Gzip,
}

pub use datazen_sql::transfer::{
    TransferMode as NativeSqlFileMode, WriteMode as NativeSqlFileWriteMode,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeSqlFileOptions {
    pub batch_size: u32,
    pub stop_on_error: bool,
    pub write_mode: NativeSqlFileWriteMode,
    pub confirmed_destructive: bool,
    pub use_target_default_collation: bool,
}

impl Default for NativeSqlFileOptions {
    fn default() -> Self {
        Self {
            batch_size: 500,
            stop_on_error: true,
            write_mode: NativeSqlFileWriteMode::Insert,
            confirmed_destructive: false,
            use_target_default_collation: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeSqlFileTableMapping {
    pub source_table: String,
    pub target_table: String,
    /// None resolves identity mappings from the verified source schema.
    pub columns: Option<Vec<(String, String)>>,
    pub source_selection: SourceSelection,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeSqlFileTransferRequest {
    pub source: TransferEndpoint,
    pub destination: NativeSqlFileDestination,
    pub dialect: Option<String>,
    pub encoding: NativeSqlFileEncoding,
    pub compression: NativeSqlFileCompression,
    pub database: Option<String>,
    pub schema: Option<String>,
    /// The explicitly selected base tables in the verified source scope.
    pub tables: Vec<NativeSqlFileTableMapping>,
    pub mode: NativeSqlFileMode,
    pub options: NativeSqlFileOptions,
    pub reviewed_schema: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeSqlFileReview {
    pub fingerprint: String,
    pub statements: Vec<String>,
    pub estimated_rows: Option<u64>,
    pub tables: Vec<NativeSqlFileTableReview>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeSqlFileTableReview {
    pub source_table: String,
    pub target_table: String,
    pub source_selection: SourceSelectionReview,
}

/// A read-only request. Unlike transfer, it carries no mappings or write mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileReadComparison {
    pub source: TransferEndpoint,
    pub target: TransferEndpoint,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeSchemaDiff {
    pub missing_on_target: Vec<String>,
    pub extra_on_target: Vec<String>,
    /// Column name plus the attributes that differ (not executable SQL).
    pub changed: Vec<(String, Vec<String>)>,
    /// None when either catalog has unrepresented driver syntax.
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

/// Existing settings keys for the real Host migration-limitations service.
pub const SCHEMA_DIFF_LIMITATIONS_DISMISSED_KEY: &str = "datazen:schema-diff-limitations-dismissed";
pub const TRANSFER_LIMITATIONS_DISMISSED_KEY: &str = "datazen:transfer-limitations-dismissed";

wire_enum! {
    /// Operation scopes used by the persisted migration run history.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum MigrationOperation {
        SchemaDiff => "schemaDiff",
        DataSync => "dataSync",
        DataTransfer => "dataTransfer",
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
    pub confirmed_data_rows: Vec<Option<u64>>,
    /// Opaque revision of the selected unknown run, including its redacted endpoints.
    pub recovery_revision: Option<[u8; 32]>,
}

/// A history recovery can only prepare an explicit, new comparison.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeSyncHistoryRecovery {
    Restored {
        source: TransferCatalog,
        target: TransferCatalog,
    },
    ReviewScope {
        source: Option<TransferCatalog>,
        target: Option<TransferCatalog>,
        reason: NativeSyncHistoryReview,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeSyncHistoryReview {
    MissingProfile,
    ChangedProfile,
    UnavailableScope,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeSyncHistoryError {
    ChangedRun,
    MissingConnection,
    Unavailable,
}

#[cfg(test)]
mod mode_tests;
