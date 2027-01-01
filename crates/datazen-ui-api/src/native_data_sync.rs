//! Window-local Data Sync review. Row IDs refer to immutable host-owned changes.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::{
    native_migration_profiles::SyncOptions as MigrationOptions,
    native_transfer::{NativeSqlScope, TransferCatalog, TransferEndpoint},
    native_transfer_scope::SourceSelection,
};

// The real native review's operation and row contracts; the old root paths
// remain available to Host and shared Rune consumers.
wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum DataSyncOperation {
        Insert => "INSERT",
        Update => "UPDATE",
        Delete => "DELETE",
        Unchanged => "UNCHANGED",
    }
}

pub use DataSyncOperation as Operation;

#[derive(Clone, Debug, PartialEq)]
pub struct DataSyncRowChange {
    pub operation: DataSyncOperation,
    pub key: Vec<Value>,
    pub source_row: Option<Vec<Option<Value>>>,
    pub target_row: Option<Vec<Option<Value>>>,
    pub changed_columns: Vec<String>,
    pub selected: bool,
}

// The real mapping selection and rendered review grid also consume these
// original root helpers. Retain their exact semantics, without the unused
// React diff-detail state/paging implementation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncOptions {
    pub insert: bool,
    pub update: bool,
    pub delete: bool,
}

pub fn operation_allowed(operation: DataSyncOperation, options: &SyncOptions) -> bool {
    match operation {
        DataSyncOperation::Insert => options.insert,
        DataSyncOperation::Update => options.update,
        DataSyncOperation::Delete => options.delete,
        DataSyncOperation::Unchanged => false,
    }
}

pub fn format_cell(value: Option<&Value>) -> String {
    match value {
        None => "NULL".to_owned(),
        Some(Value::Null) => "NULL".to_owned(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(value @ (Value::Array(_) | Value::Object(_))) => value.to_string(),
    }
}

pub const PAGE_SIZE: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TablePair {
    pub source_table: String,
    pub target_table: String,
}

/// The mapping-list verdict. Column metadata belongs to the selected
/// table's separately requested TableEditorMetadata, not every list row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingInspection {
    pub table: TablePair,
    pub incompatible_reason: Option<String>,
}

/// A user-selected namespace for read-only recovery. Unlike a table
/// transfer, recovery does not invent or require a selected table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryEndpoint {
    pub explicit_scope: bool,
    pub connection_id: String,
    pub identity: String,
    pub sql_scope: Option<NativeSqlScope>,
}

impl From<&TransferCatalog> for RecoveryEndpoint {
    fn from(catalog: &TransferCatalog) -> Self {
        Self {
            explicit_scope: catalog.choice.requested_scope.is_some(),
            connection_id: catalog.choice.connection_id.clone(),
            identity: catalog.identity.clone(),
            sql_scope: catalog.sql_scope.clone(),
        }
    }
}

impl From<&TransferEndpoint> for RecoveryEndpoint {
    fn from(endpoint: &TransferEndpoint) -> Self {
        Self {
            explicit_scope: endpoint.explicit_scope,
            connection_id: endpoint.connection_id.clone(),
            identity: endpoint.identity.clone(),
            sql_scope: endpoint.sql_scope.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    InspectMappings {
        source: TransferEndpoint,
        target: TransferEndpoint,
        tables: Vec<TablePair>,
    },
    InspectTable {
        source: TransferEndpoint,
        target: TransferEndpoint,
        table: TablePair,
    },
    Compare {
        source: TransferEndpoint,
        target: TransferEndpoint,
        tables: Vec<TablePair>,
        /// Structured scopes are keyed by source table in `tables`.
        scopes: BTreeMap<String, SourceSelection>,
        options: MigrationOptions,
    },
    Page {
        plan: String,
        table: String,
        offset: usize,
        filter: Option<Operation>,
    },
    Preview {
        plan: String,
        rows: Vec<usize>,
    },
    Apply {
        review: String,
        confirm_delete: bool,
    },
    VerifyRecovery {
        job_id: String,
        state_version: u64,
        source: RecoveryEndpoint,
        target: RecoveryEndpoint,
    },
    Discard,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Response {
    InspectedMappings(Vec<MappingInspection>),
    Inspected(TableEditorMetadata),
    Compared(Comparison),
    Page(Page),
    Preview(Preview),
    Applied(ApplyResult),
    RecoveryVerified(ApplyJobReceipt),
    Discarded,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableEditorMetadata {
    pub table: TablePair,
    pub columns: Vec<String>,
    pub primary_keys: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparison {
    pub plan: String,
    pub tables: Vec<TableSummary>,
    pub incompatible: Vec<TablePair>,
    pub default_rows: Vec<usize>,
    pub apply_unavailable: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableSummary {
    pub table: TablePair,
    pub columns: Vec<String>,
    pub inserts: usize,
    pub updates: usize,
    pub deletes: usize,
    pub unchanged: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub plan: String,
    pub table: String,
    pub offset: usize,
    pub total: usize,
    pub rows: Vec<ReviewRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReviewRow {
    pub id: usize,
    pub change: DataSyncRowChange,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub review: String,
    pub statements: Vec<String>,
    pub inserts: usize,
    pub updates: usize,
    pub deletes: usize,
    pub apply_unavailable: Option<String>,
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum DataSyncExecutionOutcome {
        NotStarted => "not_started",
        Committed => "committed",
        PartiallyApplied => "partially_applied",
        RolledBack => "rolled_back",
        Unknown => "unknown",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplyResult {
    pub outcome: DataSyncExecutionOutcome,
    pub message: Option<String>,
    pub inserted: u64,
    pub updated: u64,
    pub deleted: u64,
    pub job: Option<ApplyJobReceipt>,
    pub remaining: Option<Comparison>,
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum JobRecoveryVerdict {
        NotExecuted => "notExecuted",
        PendingVerification => "pendingVerification",
        ResumeAfterVerify => "resumeAfterVerify",
        Reject => "reject",
        RequireManualReview => "requireManualReview",
    }
}

impl JobRecoveryVerdict {
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "notExecuted" => Some(Self::NotExecuted),
            "pendingVerification" => Some(Self::PendingVerification),
            "resumeAfterVerify" => Some(Self::ResumeAfterVerify),
            "reject" => Some(Self::Reject),
            "requireManualReview" => Some(Self::RequireManualReview),
            _ => None,
        }
    }
}

/// A manual-review verdict may record a fresh endpoint check or a failed
/// verification. Neither establishes whether the earlier row effects occurred.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryEvidence {
    ScopeReauthorized,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplyJobReceipt {
    pub id: String,
    pub kind: String,
    pub state: crate::JobState,
    /// A confirmed count in its native integer representation. Missing evidence
    /// must remain distinct from a confirmed zero.
    pub committed: Option<u64>,
    pub cancel_requested: bool,
    /// Terminal details carry the exact durable CAS version. Live progress
    /// alone does not claim a recovery snapshot.
    pub state_version: Option<u64>,
    pub recovery_verdict: Option<JobRecoveryVerdict>,
    pub recovery_evidence: Option<RecoveryEvidence>,
}

#[cfg(test)]
mod tests;
