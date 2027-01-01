//! Shared run history on the live migration tool routes.
use crate::ui::layout::Flexible;
use crate::{
    components::migration::migration_run_history_dialog::{
        MigrationRunHistoryDialog, MigrationRunRecord,
    },
    native_transfer_state::{MigrationHistoryLoad, NativeTool},
    state_def::AppState,
    types::Section,
};
use datazen_ui_api::{
    native_transfer::{
        MigrationOperation, NativeMigrationHistoryRow, NativeSyncHistoryError,
        NativeSyncHistoryRecovery,
    },
    AdapterJob,
};
use rune::{row, tok, El};

const READ_ERROR: &str = "Could not read migration run history.";

impl AppState {
    pub(super) fn in_migration_child_window(&self) -> bool {
        #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
        {
            self.native_sync_child_lifetime.is_some()
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
        {
            false
        }
    }

    fn native_migration_history_operation(&self) -> Option<MigrationOperation> {
        if self.active != Section::Tools
            || self.native_tools_backup_open
            || !self.desktop.supports_native_migration_history()
        {
            return None;
        }
        let transfer = &self.native_transfer;
        if transfer.tool == NativeTool::Transfer
            && (transfer.busy() || transfer.mapping.open)
            && !self.in_migration_child_window()
        {
            return None;
        }
        Some(transfer.tool.wizard().operation)
    }

    pub(crate) fn retire_native_migration_history(&mut self) {
        let state = &mut self.native_transfer;
        state.history_reconciling = false;
        state.history_reconcile_error = None;
        if state.history.take().is_some() {
            state.history_epoch = state.history_epoch.wrapping_add(1);
        }
    }

    fn open_native_migration_history(&mut self) {
        let Some(operation) = self.native_migration_history_operation() else {
            return;
        };
        let state = &mut self.native_transfer;
        if state.history.is_some() {
            return;
        }
        state.history_epoch = state.history_epoch.wrapping_add(1);
        state.history = Some(MigrationHistoryLoad::Loading);
        let epoch = state.history_epoch;
        if !self
            .desktop
            .begin_job(AdapterJob::ReadNativeMigrationHistory { epoch, operation })
        {
            self.apply_native_migration_history(epoch, operation, Err(READ_ERROR.into()));
        }
    }

    pub(crate) fn apply_native_migration_history(
        &mut self,
        epoch: u64,
        operation: MigrationOperation,
        result: Result<Vec<NativeMigrationHistoryRow>, String>,
    ) {
        if self.native_migration_history_operation() != Some(operation) {
            return;
        }
        let state = &mut self.native_transfer;
        if state.history_epoch != epoch
            || !matches!(state.history, Some(MigrationHistoryLoad::Loading))
        {
            return;
        }
        state.history = Some(match result {
            Ok(rows) => {
                let selected = (operation == MigrationOperation::DataTransfer)
                    .then(|| state.database_transfer.applied.as_ref())
                    .flatten()
                    .and_then(|result| result.history_run_id.as_ref())
                    .filter(|id| rows.iter().any(|row| &row.id == *id))
                    .cloned();
                MigrationHistoryLoad::Ready { rows, selected }
            }
            Err(_) => MigrationHistoryLoad::Error,
        });
    }

    fn select_native_migration_history_row(&mut self, epoch: u64, id: String) {
        if self.native_migration_history_operation().is_none()
            || self.native_transfer.history_epoch != epoch
            || self.native_transfer.history_reconciling
        {
            return;
        }
        if let Some(MigrationHistoryLoad::Ready { rows, selected }) =
            &mut self.native_transfer.history
        {
            if rows.iter().any(|row| row.id == id) {
                *selected = Some(id);
                self.native_transfer.history_reconcile_error = None;
            }
        }
    }

    fn recover_native_sync_history(&mut self, epoch: u64, id: &str) {
        if self.native_migration_history_operation() != Some(MigrationOperation::DataSync) {
            return;
        }
        let transfer = &mut self.native_transfer;
        if transfer.history_epoch != epoch || transfer.history_reconciling {
            return;
        }
        let Some(MigrationHistoryLoad::Ready { rows, selected }) = &transfer.history else {
            return;
        };
        if selected.as_deref() != Some(id) {
            return;
        }
        let Some(row) = rows
            .iter()
            .find(|row| row.id == id && row.outcome == "unknown")
        else {
            return;
        };
        if transfer.busy() || transfer.source.loading || transfer.target.loading {
            transfer.history_reconcile_error = Some("migrationHistory.syncReconcileBusy");
            return;
        }
        let run = row.clone();
        transfer.history_reconcile_error = None;
        transfer.history_reconciling = true;
        if !self
            .desktop
            .begin_job(AdapterJob::RecoverNativeSyncHistory { epoch, run })
        {
            self.apply_native_sync_history_recovery(
                epoch,
                Err(NativeSyncHistoryError::Unavailable),
            );
        }
    }

    pub(crate) fn apply_native_sync_history_recovery(
        &mut self,
        epoch: u64,
        result: Result<NativeSyncHistoryRecovery, NativeSyncHistoryError>,
    ) {
        if self.native_migration_history_operation() != Some(MigrationOperation::DataSync) {
            return;
        }
        let transfer = &mut self.native_transfer;
        if transfer.history_epoch != epoch || !transfer.history_reconciling {
            return;
        }
        transfer.history_reconciling = false;
        match result {
            Ok(scope) => {
                self.native_transfer.restore_sync_history_scope(scope);
                self.retire_native_migration_history();
            }
            Err(error) => {
                self.native_transfer.history_reconcile_error = Some(match error {
                    NativeSyncHistoryError::ChangedRun => {
                        "migrationHistory.syncReconcileRunChanged"
                    }
                    NativeSyncHistoryError::MissingConnection => {
                        "migrationHistory.syncReconcileMissingConnection"
                    }
                    NativeSyncHistoryError::Unavailable => {
                        "migrationHistory.syncReconcileUnavailable"
                    }
                });
            }
        }
    }
}

pub(super) fn header(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    title: impl Into<String>,
    viewport_height: Option<f32>,
) -> (El, Vec<El>) {
    let (trigger, layer) = header_action(state, dark, viewport_height);
    let header = row()
        .w_full()
        .center_y()
        .gap(8.0)
        .child(
            crate::ui::typography::title(theme, title.into())
                .flex_width()
                .wrap(),
        )
        .children(trigger);
    (header, layer)
}

pub(super) fn header_action(
    state: &AppState,
    dark: bool,
    viewport_height: Option<f32>,
) -> (Option<El>, Vec<El>) {
    let mut layer = build(state, dark, viewport_height);
    let trigger = (!layer.is_empty()).then(|| layer.remove(0));
    (trigger, layer)
}

fn build(state: &AppState, dark: bool, viewport_height: Option<f32>) -> Vec<El> {
    let Some(operation) = state.native_migration_history_operation() else {
        return Vec::new();
    };
    let epoch = state.native_transfer.history_epoch;
    let history = state.native_transfer.history.as_ref();
    let mut dialog = MigrationRunHistoryDialog::<AppState>::new(operation)
        .open(history.is_some())
        .open_epoch(epoch)
        .on_open(AppState::open_native_migration_history)
        .on_close(move |s| {
            if s.native_transfer.history_epoch == epoch {
                s.retire_native_migration_history();
            }
        })
        .on_select(move |s, id| s.select_native_migration_history_row(epoch, id));
    if operation == MigrationOperation::DataSync {
        dialog = dialog
            .reconciling(state.native_transfer.history_reconciling)
            .on_reconcile(move |s, id| s.recover_native_sync_history(epoch, &id));
        if let Some(key) = state.native_transfer.history_reconcile_error {
            dialog = dialog.error(Some(crate::i18n::t(key).to_string()));
        }
    }
    if let Some(height) = viewport_height {
        dialog = dialog.viewport_height(height);
    }
    match history {
        Some(MigrationHistoryLoad::Loading) => dialog = dialog.loading(true),
        Some(MigrationHistoryLoad::Error) => dialog = dialog.error(Some(READ_ERROR.into())),
        Some(MigrationHistoryLoad::Ready { rows, selected }) => {
            let items = rows
                .iter()
                .map(|row| MigrationRunRecord {
                    id: row.id.clone(),
                    operation,
                    status: row.status.clone(),
                    outcome: row.outcome.clone(),
                    phase: row.phase.clone(),
                    profile_id: row.profile_id.clone(),
                    profile_revision: row.profile_revision.clone(),
                    started_at: row.started_at.clone(),
                    selected_count: row.selected_count,
                    committed_count: row.committed_count,
                    failed_count: row.failed_count,
                    conflict_count: row.conflict_count,
                    rollback_outcome: row.rollback_outcome.clone(),
                    error_summary: row.error_summary.clone(),
                    confirmed_data_rows: row.confirmed_data_rows.clone(),
                })
                .collect();
            dialog = dialog.items(items).selected(selected.clone());
        }
        None => {}
    }
    dialog.build(dark)
}

#[cfg(test)]
mod tests;
