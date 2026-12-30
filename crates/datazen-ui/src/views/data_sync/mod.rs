//! Shared comparison, mapping and job state for the native sync wizard.

pub mod compare_summary;
pub mod data_sync_compare_step;
pub mod data_sync_job_status_panel;
pub mod data_sync_objects_step;
pub mod data_sync_result_step;
pub mod mapping_panel;
pub mod mapping_view;
pub mod recordset_editor;
pub mod use_data_sync_feedback;
pub mod utils;

pub use data_sync_compare_step::{
    table_page_key, CompareSummaryStats, DataSyncMappingStatus, DataSyncOperation,
    DataSyncRowChange, DataSyncTableResult, SyncConflictPolicy, SyncLargeValueMode,
    SyncMatchingStrategy, SyncOptions, SyncState, TableDiffFilter,
};

pub use data_sync_job_status_panel::{
    committed_result, durable_job_state_label, js_number, js_number_to_string,
    DataSyncJobDetailsVm, DataSyncJobStatusPanel, DataSyncJobStatusPanelVm, DomainCounter,
    DurableJobView, JobRecoveryVerdict,
};

pub use use_data_sync_feedback::DataSyncFeedback;
