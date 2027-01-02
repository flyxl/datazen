//! Read-only embedded file comparisons and recovery scope transitions.
use super::{EndpointState, MigrationStep, NativeTool, NativeTransferState, SyncRecoveryScope};
use crate::state_def::AppState;
use datazen_ui_api::{
    native_transfer::{
        FileReadComparison, NativeSchemaDiff, NativeSyncHistoryRecovery, NativeSyncPreview,
    },
    AdapterJob,
};

impl NativeTransferState {
    pub(crate) fn needs_sync_scope_review(&self) -> bool {
        matches!(self.sync_recovery_scope, Some(SyncRecoveryScope::Review(_)))
    }

    pub(crate) fn can_review_sync_scope(&self) -> bool {
        self.tool == NativeTool::SyncPreview
            && self.needs_sync_scope_review()
            && !self.busy()
            && !self.source.loading
            && !self.target.loading
            && self.comparison_request().is_ok()
    }

    pub(crate) fn restore_sync_history_scope(&mut self, recovery: NativeSyncHistoryRecovery) {
        use NativeSyncHistoryRecovery::{Restored, ReviewScope};
        let (source, target, scope) = match recovery {
            Restored { source, target } => {
                (Some(source), Some(target), SyncRecoveryScope::Restored)
            }
            ReviewScope {
                source,
                target,
                reason,
            } => (source, target, SyncRecoveryScope::Review(reason)),
        };
        for (endpoint, catalog) in [(&mut self.source, source), (&mut self.target, target)] {
            *endpoint = EndpointState {
                active: catalog.as_ref().map(|catalog| catalog.choice.clone()),
                catalog,
                epoch: endpoint.epoch.wrapping_add(1),
                ..Default::default()
            };
        }
        self.pairs.clear();
        self.mapping = Default::default();
        self.error = None;
        self.inserted = None;
        self.reset_schema_selection();
        self.schema_diff = None;
        self.schema_error = None;
        self.sync_preview = None;
        self.sync_error = None;
        self.sync_excluded_tables.clear();
        self.sync_profile_pairs = None;
        self.source_selections.clear();
        self.sync_recovery_scope = Some(scope);
        self.sync_request_owner = None;
        if self.source.catalog.is_some() && self.target.catalog.is_some() {
            self.step = MigrationStep::Objects;
        }
    }

    pub(crate) fn embedded_schema_compared(
        &mut self,
        epoch: u32,
        result: Result<NativeSchemaDiff, String>,
    ) {
        if epoch != self.compare_epoch || !self.comparing_schema {
            return;
        }
        self.comparing_schema = false;
        match result {
            Ok(diff) => self.schema_diff = Some(diff),
            Err(error) => self.schema_error = Some(error),
        }
    }

    pub fn sync_completed(&mut self, epoch: u32, result: Result<NativeSyncPreview, String>) {
        if epoch != self.compare_epoch || !self.previewing_sync {
            return;
        }
        self.previewing_sync = false;
        let owner = self.sync_request_owner.take();
        if self.tool != NativeTool::SyncPreview
            || owner.is_none()
            || self.comparison_request().ok() != owner
        {
            self.sync_preview = None;
            self.sync_error = None;
            return;
        }
        match result {
            Ok(preview) => {
                self.sync_preview = Some(preview);
                self.sync_recovery_scope = None;
            }
            Err(error) => self.sync_error = Some(error),
        }
    }

    pub(crate) fn comparison_request(&self) -> Result<FileReadComparison, String> {
        let (Some(source), Some(target)) = (self.source.endpoint(), self.target.endpoint()) else {
            return Err("Select an existing source and target table.".into());
        };
        if source.identity == target.identity {
            return Err("Select two different SQLite files.".into());
        }
        if source.sql_scope.is_some() || target.sql_scope.is_some() {
            return Err("Select two SQLite files to compare.".into());
        }
        Ok(FileReadComparison { source, target })
    }
}

impl AppState {
    pub(crate) fn compare_embedded_native_schema(&mut self) {
        let state = &mut self.native_transfer;
        if state.busy() || state.source.loading || state.target.loading {
            return;
        }
        state.schema_diff = None;
        state.schema_error = None;
        let request = match state.comparison_request() {
            Ok(request) => request,
            Err(error) => {
                state.schema_error = Some(error);
                return;
            }
        };
        state.compare_epoch = state.compare_epoch.wrapping_add(1);
        let epoch = state.compare_epoch;
        state.comparing_schema = true;
        if !self
            .desktop
            .begin_job(AdapterJob::CompareNativeSchema { epoch, request })
        {
            state
                .embedded_schema_compared(epoch, Err("Cannot start the schema comparison.".into()));
        }
    }

    pub(crate) fn confirm_native_sync_history_scope(&mut self) {
        let state = &mut self.native_transfer;
        if state.can_review_sync_scope() {
            state.sync_recovery_scope = Some(SyncRecoveryScope::Reviewed);
        }
    }

    pub(crate) fn preview_native_sync(&mut self) {
        let state = &mut self.native_transfer;
        if state.busy()
            || state.source.loading
            || state.target.loading
            || state.needs_sync_scope_review()
        {
            return;
        }
        state.sync_preview = None;
        state.sync_error = None;
        let request = match state.comparison_request() {
            Ok(request) => request,
            Err(error) => {
                state.sync_error = Some(error);
                return;
            }
        };
        state.compare_epoch = state.compare_epoch.wrapping_add(1);
        state.previewing_sync = true;
        state.sync_request_owner = Some(request.clone());
        if !self.desktop.begin_job(AdapterJob::PreviewNativeSync {
            epoch: state.compare_epoch,
            request,
        }) {
            state.sync_completed(
                state.compare_epoch,
                Err("Cannot start the data sync preview.".into()),
            );
        }
    }
}
