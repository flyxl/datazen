
pub use datazen_ui_api::native_migration_profiles::{
    SyncConflictPolicy, SyncLargeValueMode, SyncMatchingStrategy, SyncOptions,
};
pub use datazen_ui_api::{DataSyncOperation, DataSyncRowChange};

pub use datazen_ui_api::native_data_sync::TableMappingStatus as DataSyncMappingStatus;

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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CompareSummaryStats {
    pub inserts: usize,
    pub updates: usize,
    pub deletes: usize,
    pub unchanged_tables: usize,
    pub incompatible: usize,
}
