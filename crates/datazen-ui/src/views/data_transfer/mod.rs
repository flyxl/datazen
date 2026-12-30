//! Shared controls and job results used by the native migration wizard.

pub mod column_mapping_editor;
pub mod column_mapping_row;
mod jobs;
pub mod recordset_editor;
pub mod source_filter_editor;
pub mod transfer_limitation_keys;
pub mod transfer_mapping_view;
pub mod transfer_pairing_note;

pub use column_mapping_editor::{ColumnMappingEditor, ColumnMappingEditorState};
pub use datazen_ui_api::JobState;
pub use jobs::{
    derive_migration_job_verdict, is_migration_job_in_flight, job_counter_or_zero,
    progress_counts_text, read_job_counter, JobCounter, JobProgress, MigrationJobVerdictInput,
};
// the mapping editors (T023 shell + T336) are the production consumers
pub use source_filter_editor::{
    rebuild_filter, SourceFilterEditor, SourceFilterSelect, StructuredSourceFilter, ValueDrafts,
    OPERATORS,
};
pub use transfer_mapping_view::{
    auto_match_column_mappings, clear_unmapped_column_mappings, mapping_gate_allows_advance,
    mapping_gate_block_reason, normalize_column_mappings, show_create_new_toggle, show_target_type,
    unmapped_target_columns, ColumnMappingTablePatch, TransferMappingStatus, TransferTableVm,
};

pub use column_mapping_row::{
    is_unmapped, target_options, ColumnMappingPatch, ColumnMappingRow, ColumnMappingRowVm,
    TargetOption, TransferColumnMapping,
};
pub use recordset_editor::{
    apply_bound_update, apply_tuple_bound_update, default_order, effective_order, enable_recordset,
    format_limit, order_options, parse_limit, BoundName, RecordsetBoundPatch, RecordsetEditor,
    RecordsetEditorVm, RecordsetHost, RecordsetPatch, RecordsetTupleBoundPatch, TransferRecordset,
    TransferRecordsetBound, TransferRecordsetTupleBound, TransferRecordsetTupleRange,
};
