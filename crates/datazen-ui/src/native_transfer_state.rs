//! Shared migration state and wizard lifecycle.
use crate::components::migration::migration_endpoints_bar::SelectSlot;
use crate::state_def::AppState;
use datazen_ui_api::native_transfer::{
    FileReadComparison, NativeSchemaDiff, NativeSqlScope, NativeSyncHistoryReview, NativeSyncPreview,
    NativeTransferRequest, NativeTransferReview, TransferCatalog, TransferChoice,
};
use std::collections::BTreeMap;

mod endpoints;
pub(crate) mod engines;
mod file_compare;
mod legacy_transfer;

#[derive(Clone)]
pub(crate) struct MigrationSource {
    pub connection: String,
    pub database: String,
    pub schema: Option<String>,
}

#[derive(Default)]
pub(crate) struct EndpointState {
    pub active: Option<TransferChoice>,
    pub catalog: Option<TransferCatalog>,
    pub loading: bool,
    pub error: Option<String>,
    pub column: usize,
    epoch: u32,
    expected_named_identity: Option<String>,
    expected_database_catalog: Option<(String, Option<NativeSqlScope>)>,
    prefill_namespace: Option<(String, Option<String>)>,
    schema_request: bool,
    schema_file: Option<String>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum NativeTool {
    #[default]
    Transfer,
    SchemaDiff,
    SyncPreview,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum MigrationStep {
    #[default]
    Endpoints,
    Setup,
    Objects,
    Mapping,
    Compare,
    Plan,
    Deploy,
    Preview,
    Result,
}

pub(crate) enum MigrationHistoryLoad {
    Loading,
    Ready {
        rows: Vec<datazen_ui_api::native_transfer::NativeMigrationHistoryRow>,
        selected: Option<String>,
    },
    Error,
}

#[derive(Clone, Copy)]
pub(crate) enum SyncRecoveryScope {
    Restored,
    Review(NativeSyncHistoryReview),
    Reviewed,
}

#[derive(Default)]
pub(crate) struct NativeTransferState {
    pub(crate) limitations: Option<bool>,
    /// Context-menu source to apply after an async child-window connection
    /// inventory finishes loading.
    pub(crate) schema_config: crate::native_schema_config::SchemaConfigForm,
    pub(crate) schema_objects: crate::native_schema_objects_state::SchemaObjectsForm,
    pub(crate) schema_deployment: crate::native_schema_deploy_state::SchemaDeployForm,
    pub(crate) formal_sync: crate::native_data_sync_state::FormalSync,
    pub(crate) sync_jobs: Vec<datazen_ui_api::native_data_sync::ApplyJobReceipt>,
    pub(crate) sync_jobs_error: Option<String>,
    pub(crate) sync_explanation: crate::native_data_sync_explanation::Explanation,
    pub(crate) profiles: crate::native_migration_profiles::ProfileForm,
    pub(crate) source_selections: BTreeMap<String, crate::native_transfer_source::SourceDraft>,
    pub(crate) database_transfer: crate::native_database_transfer_state::DatabaseForm,
    pub(crate) sql_file: crate::native_transfer_sql_file::SqlFileForm,
    pub(crate) step: MigrationStep,
    pub(crate) endpoint_picker: Option<SelectSlot>,
    pub(crate) transfer_object_skipped: bool,
    pub(crate) sync_excluded_tables: std::collections::HashSet<String>,
    pub(crate) sync_profile_pairs: Option<Vec<datazen_ui_api::native_data_sync::TablePair>>,
    pub(crate) schema_tables: crate::native_schema_tables::SchemaTables,
    pub(crate) standalone_target_picker: bool,
    pub(crate) transfer_mapping_focus: Option<bool>,
    pub(crate) confirm_open: bool,
    pub(crate) operation_error_copy_until: Option<f64>,
    pub(crate) history: Option<MigrationHistoryLoad>,
    pub(crate) history_epoch: u64,
    pub(crate) history_reconciling: bool,
    pub(crate) history_reconcile_error: Option<&'static str>,
    pub(crate) sync_recovery_scope: Option<SyncRecoveryScope>,
    pub(crate) worker_error_epoch: Option<u32>,
    pub source: EndpointState,
    pub target: EndpointState,
    pub pairs: Vec<(String, String)>,
    pub mapping: crate::native_transfer_mapping::NativeColumnMapping,
    pub confirming: Option<NativeTransferRequest>,
    pub running: bool,
    pub reviewing: Option<NativeTransferRequest>,
    pub reviewed_transfer: Option<NativeTransferReview>,
    pub error: Option<String>,
    pub inserted: Option<u64>,
    pub tool: NativeTool,
    pub comparing_schema: bool,
    pub schema_error: Option<String>,
    pub schema_diff: Option<NativeSchemaDiff>,
    pub previewing_sync: bool,
    pub sync_error: Option<String>,
    pub sync_preview: Option<NativeSyncPreview>,
    sync_request_owner: Option<FileReadComparison>,
    pub(crate) compare_epoch: u32,
    epoch: u32,
}

impl NativeTransferState {
    pub(crate) fn tick_operation_error_copy(&mut self, now: f64) -> bool {
        if self
            .operation_error_copy_until
            .is_some_and(|until| now >= until)
        {
            self.operation_error_copy_until = None;
            return true;
        }
        false
    }

    pub fn busy(&self) -> bool {
        self.confirming.is_some()
            || self.reviewing.is_some()
            || self.running
            || self.comparing_schema
            || self.previewing_sync
            || self.history_reconciling
            || self.database_transfer.busy()
            || self.sql_file.busy()
            || self.schema_deployment.busy()
            || self.schema_objects.busy()
            || self.schema_config.importing()
            || self.formal_sync.busy()
    }

    pub(crate) fn migration_history_pending(&self) -> bool {
        matches!(self.history, Some(MigrationHistoryLoad::Loading)) || self.history_reconciling
    }
}

impl AppState {
    pub(crate) fn set_native_tool(&mut self, tool: NativeTool) {
        if self.native_transfer.tool != tool {
            self.retire_native_migration_history();
            self.retire_native_transfer_worker_error();
        }
        let state = &mut self.native_transfer;
        if !state.busy() && !state.source.loading && !state.target.loading && state.tool != tool {
            for endpoint in [&mut state.source, &mut state.target] {
                // No catalog read is pending here. Retire callbacks from the
                // previous surface even if we later return to the same tool.
                endpoint.epoch = endpoint.epoch.wrapping_add(1);
                if tool != NativeTool::Transfer
                    && endpoint
                        .catalog
                        .as_ref()
                        .is_some_and(|c| c.sql_scope.is_some())
                {
                    *endpoint = EndpointState {
                        epoch: endpoint.epoch,
                        ..Default::default()
                    };
                    state.pairs.clear();
                }
            }
            // An intervening transfer can change the same table pair.
            state.sync_preview = None;
            state.sync_error = None;
            state.sync_recovery_scope = None;
            state.mapping = Default::default();
            state.source_selections.clear();
            state.step = MigrationStep::Endpoints;
            state.endpoint_picker = None;
            state.transfer_object_skipped = false;
            state.standalone_target_picker = false;
            state.confirm_open = false;
            state.schema_objects.clear();
            state.reset_schema_selection();
            state.tool = tool;
        }
    }
}
