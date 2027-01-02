
use crate::{native_batch_export, PlannedStatement, TablePage};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativePublishedQueryResults {
    pub execution_id: String,
    pub artifact_ids: Vec<String>,
    pub truncated: bool,
}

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
    pub updates: Vec<PlannedStatement>,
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
    pub rows: Option<Vec<usize>>,
    pub database_type: Option<String>,
}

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeQueryToolTarget {
    pub live_generation: u32,
    pub current: NativeQueryDatabase,
    pub engine: String,
    pub connection_read_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeQueryPage {
    pub page: TablePage,
    pub column_types: Vec<String>,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeSelectLimit {
    pub explicit: Option<bool>,
    pub effective_rows: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceSqlFileTarget {
    pub connection_id: String,
    pub profile_revision: u64,
    pub database: String,
    pub attachment: String,
}
