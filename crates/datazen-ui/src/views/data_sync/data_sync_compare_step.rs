//! The mapping verdict and presentation filters for the native sync wizard.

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

// Preserve one authoritative type for sync options and row changes.
pub use datazen_ui_api::native_migration_profiles::{
    SyncConflictPolicy, SyncLargeValueMode, SyncMatchingStrategy, SyncOptions,
};
pub use datazen_ui_api::{DataSyncOperation, DataSyncRowChange};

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
/// A lightweight presentation of mapping verdicts and authoritative counts.
/// Actual row selection, page navigation and source drafts remain in the
/// native Data Sync contract and its host-owned review.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DataSyncTableResult {
    pub source_table: String,
    pub target_table: String,
    pub status: DataSyncMappingStatus,
    pub incompatible_reason: Option<String>,
    pub unchanged_count: Option<usize>,
    pub insert_count: Option<usize>,
    pub update_count: Option<usize>,
    pub delete_count: Option<usize>,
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
