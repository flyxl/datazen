//! The mapping verdict and presentation filters for the native sync wizard.

// Preserve one authoritative type for sync options and row changes.
pub use datazen_ui_api::native_migration_profiles::{
    SyncConflictPolicy, SyncLargeValueMode, SyncMatchingStrategy, SyncOptions,
};
pub use datazen_ui_api::{DataSyncOperation, DataSyncRowChange};

pub use datazen_ui_api::native_data_sync::TableMappingStatus as DataSyncMappingStatus;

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
