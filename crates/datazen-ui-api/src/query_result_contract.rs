//! Query execution attachments, retained results, edits, and export receipts.

use crate::{native_batch_export, TablePage};

/// Immutable finalized artifacts published by one query execution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativePublishedQueryResults {
    pub execution_id: String,
    pub artifact_ids: Vec<String>,
    pub truncated: bool,
}

/// A successful, retained native query result. It refers to existing published
/// data; saving this result must not reconnect or run its SQL again.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeQueryArtifact {
    pub execution_id: String,
    pub artifact_id: String,
    pub statement_index: u32,
    pub columns: Vec<String>,
    pub row_count: u32,
    pub writable_keys: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeQueryEdit {
    pub row: usize,
    pub column: String,
    pub value: serde_json::Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeQueryEdits {
    pub result_id: u32,
    pub execution_id: String,
    pub preview: bool,
    pub cells: Vec<NativeQueryEdit>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeQueryEditPlan {
    pub table: String,
    pub fingerprint: String,
    pub updates: Vec<(String, Vec<String>)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NativeQueryEditsOutcome {
    pub applied: usize,
    pub plan: Option<NativeQueryEditPlan>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeQueryExportRequest {
    pub source: NativeQueryArtifact,
    pub format: native_batch_export::DataFormat,
    pub columns: Vec<usize>,
    /// Original artifact row indexes. None means the complete retained result.
    pub rows: Option<Vec<usize>>,
    pub database_type: Option<String>,
}

/// One ordered statement with its own export receipt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeQueryScriptPage {
    pub page: NativeQueryPage,
    pub artifact: Option<NativeQueryArtifact>,
    pub published: Option<NativePublishedQueryResults>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeQueryDatabase {
    pub connection_id: String,
    pub database: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryDatabaseContext {
    pub current: NativeQueryDatabase,
    pub choices: Vec<String>,
}

/// Current live editor target reported by the desktop adapter, with no
/// credentials, driver handle, or inferred schema.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeQueryToolTarget {
    pub live_generation: u32,
    pub current: NativeQueryDatabase,
    pub engine: String,
    pub connection_read_only: bool,
}

/// A native query result plus the reporting driver's type names in exact
/// column order. No names are inferred from SQL, labels, or cell strings.
/// An empty vector means there was no trustworthy header; a blank entry
/// means the attached header reported no type for that column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeQueryPage {
    pub page: TablePage,
    pub column_types: Vec<String>,
    /// Row-major SQL NULL provenance for the visible cells.
    pub null_cells: Vec<Vec<bool>>,
}

impl From<TablePage> for NativeQueryPage {
    fn from(page: TablePage) -> Self {
        Self {
            page,
            column_types: Vec::new(),
            null_cells: Vec::new(),
        }
    }
}

/// The native single-SELECT publication preference. No configured limit is
/// not a guarantee of unlimited results: existing engine and transport limits
/// still apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeSelectLimit {
    pub explicit: Option<bool>,
    pub effective_rows: Option<u32>,
}

/// The exact worksheet attachment and verified database selected for SQL file execution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceSqlFileTarget {
    pub connection_id: String,
    pub profile_revision: u64,
    pub database: String,
    pub attachment: String,
}
