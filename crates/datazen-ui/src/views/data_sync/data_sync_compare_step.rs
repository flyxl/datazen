//! Comparison types and table keys shared by the native sync wizard and mapping views.

use crate::views::data_transfer::source_filter_editor::StructuredSourceFilter;

/// React `SyncState` (`windows/data-sync/utils.ts:18`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SyncState {
    #[default]
    Idle,
    Inspecting,
    Comparing,
    Compared,
    Executing,
    Unknown,
    Done,
}

/// React `DataSyncOperation` (`backend-client/types/dataSync.ts:33`):
/// the row operation of one comparison change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataSyncOperation {
    Insert,
    Update,
    Delete,
    Unchanged,
}

/// React `DataSyncRowChange` (`backend-client/types/dataSync.ts:217-224`).
///
/// `Value` is `serde_json::Value` (the frontend `Value` is
/// `string | number | boolean | null | Record<string, unknown> | unknown[]`),
/// so a `null` cell rides as `Value::Null` inside the row vector.
#[derive(Clone, Debug, PartialEq)]
pub struct DataSyncRowChange {
    pub operation: DataSyncOperation,
    pub key: Vec<serde_json::Value>,
    pub source_row: Option<Vec<serde_json::Value>>,
    pub target_row: Option<Vec<serde_json::Value>>,
    pub changed_columns: Vec<String>,
    pub selected: bool,
}

/// React `DataSyncMappingStatus` (`backend-client/types/dataSync.ts:36-41`):
/// the table-pair classification of one inspection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DataSyncMappingStatus {
    #[default]
    Matched,
    UnmappedSource,
    UnmappedTarget,
    Disabled,
    Incompatible,
}

/// React `TableResult` (`backend-client/types/dataSync.ts:233-261`),
/// aliased `DataSyncTableResult` in `commands/sync.ts:59`.
///
/// The interface deliberately spans two projections — the inspect result
/// (columns/rows, no row counts) and the frozen preview summary (counts
/// and paging, never row payloads) — so the count/paging fields are
/// `Option`: absent on the face that does not carry them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DataSyncTableResult {
    pub source_table: String,
    pub target_table: String,
    pub status: DataSyncMappingStatus,
    pub incompatible_reason: Option<String>,
    pub warnings: Vec<String>,
    pub columns: Vec<String>,
    pub column_types: Vec<String>,
    pub primary_keys: Vec<String>,
    pub unchanged_count: Option<usize>,
    pub insert_count: Option<usize>,
    pub update_count: Option<usize>,
    pub delete_count: Option<usize>,
    pub row_count: Option<usize>,
    pub page_size: Option<usize>,
    pub first_cursor: Option<String>,
    pub has_more: Option<bool>,
    pub rows: Vec<DataSyncRowChange>,
    /// React `sourceFilter?: DataSyncSourceFilter` — the structured filter
    /// this table's predicate/recordset editors edit. T024 left it
    /// unmodelled (the compare step never reads it); T336 (MappingPanel)
    /// is the first consumer, so it lands here. The mirror is
    /// `StructuredSourceFilter` (`views/data_transfer/source_filter_editor.rs`,
    /// T202) — the `{filters, logic, recordset}` shape.
    pub source_filter: Option<StructuredSourceFilter>,
}

/// React `TableDiffFilter` (`windows/data-sync/mappingView.ts:16`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TableDiffFilter {
    #[default]
    All,
    Insert,
    Update,
    Delete,
    Unchanged,
    Incompatible,
}

/// React `CompareSummaryStats` (`windows/data-sync/mappingView.ts:95-101`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CompareSummaryStats {
    pub inserts: usize,
    pub updates: usize,
    pub deletes: usize,
    pub unchanged_tables: usize,
    pub incompatible: usize,
}

/// React `SyncOptions` (`backend-client/types/dataSync.ts:136-144`).
///
/// The optional fields are `Option` because the wire leaves them absent
/// when the caller does not set them; [`SyncOptions::default`] is
/// `DEFAULT_SYNC_OPTIONS` (`commands/sync.ts:88-96`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncOptions {
    pub insert: bool,
    pub update: bool,
    pub delete: bool,
    pub matching_strategy: Option<SyncMatchingStrategy>,
    pub batch_size: Option<u32>,
    pub large_value_mode: Option<SyncLargeValueMode>,
    pub conflict_policy: Option<SyncConflictPolicy>,
}

impl Default for SyncOptions {
    fn default() -> Self {
        Self {
            insert: true,
            update: true,
            delete: false,
            matching_strategy: Some(SyncMatchingStrategy::PrimaryKey),
            batch_size: Some(1000),
            large_value_mode: Some(SyncLargeValueMode::Full),
            conflict_policy: Some(SyncConflictPolicy::Abort),
        }
    }
}

/// React `SyncOptions['matchingStrategy']`: only `'primaryKey'` exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SyncMatchingStrategy {
    #[default]
    PrimaryKey,
}

/// React `SyncOptions['largeValueMode']`: `'full' | 'hash'`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SyncLargeValueMode {
    #[default]
    Full,
    Hash,
}

/// React `SyncOptions['conflictPolicy']`: `'abort' | 'skip' | 'force'`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SyncConflictPolicy {
    #[default]
    Abort,
    Skip,
    Force,
}

/// React `tablePageKey` (`windows/data-sync/mappingView.ts:74-79`):
/// the composite key of a table pair, used to address the paged
/// comparison cursors of one table. The separator is NUL, so no table
/// name can collide with another pair's key.
pub fn table_page_key(source_table: &str, target_table: &str) -> String {
    format!("{source_table}\u{0}{target_table}")
}
