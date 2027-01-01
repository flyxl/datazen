//! Window-local Data Sync review. Row IDs refer to immutable host-owned changes.

pub use crate::DataSyncOperation as Operation;

use std::collections::BTreeMap;

use crate::{
    native_migration_profiles::SyncOptions, native_transfer::TransferEndpoint,
    native_transfer_scope::SourceSelection, DataSyncRowChange,
};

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
        options: SyncOptions,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplyResult {
    pub outcome: crate::DataSyncExecutionOutcome,
    pub message: Option<String>,
    pub inserted: u64,
    pub updated: u64,
    pub deleted: u64,
    pub job: Option<ApplyJobReceipt>,
    pub remaining: Option<Comparison>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplyJobReceipt {
    pub id: String,
    pub kind: String,
    pub state: crate::JobState,
    pub committed: u64,
    pub cancel_requested: bool,
}
