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
mod tests {
    use super::*;
    use datazen_ui_api::{
        AdapterDelivery, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage,
    };
    use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime};
    use std::{cell::RefCell, rc::Rc};

    struct Reads {
        history: Rc<RefCell<Vec<(u64, MigrationOperation)>>>,
        recovery: Rc<RefCell<Vec<(u64, NativeMigrationHistoryRow)>>>,
    }

    impl Reads {
        fn history(history: Rc<RefCell<Vec<(u64, MigrationOperation)>>>) -> Self {
            Self {
                history,
                recovery: Default::default(),
            }
        }
    }

    datazen_ui_api::default_desktop_ports!(Reads, except TransferPort);

    impl datazen_ui_api::ports::ConnectionPort for Reads {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![])
        }
    }

    impl datazen_ui_api::ports::TablePort for Reads {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("history is not a table read")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("history is read-only")
        }
    }

    impl datazen_ui_api::ports::TransferPort for Reads {
        fn native_migration_engines(&self) -> datazen_ui_api::native_transfer::MigrationEngines {
            crate::native_transfer_state::engines::test_engines()
        }

        fn supports_native_transfer(&self) -> bool {
            true
        }

        fn supports_native_migration_history(&self) -> bool {
            true
        }
    }

    impl DesktopAdapter for Reads {
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            match job {
                AdapterJob::ReadNativeMigrationHistory { epoch, operation } => {
                    self.history.borrow_mut().push((epoch, operation));
                }
                AdapterJob::RecoverNativeSyncHistory { epoch, run } => {
                    self.recovery.borrow_mut().push((epoch, run));
                }
                _ => panic!("history cannot dispatch a write or a comparison"),
            }
            true
        }
    }

    fn view(state: &AppState, cx: &mut Cx<AppState>) -> El {
        let dark = cx.system_dark();
        let mut layer = Vec::new();
        let page = crate::views::tools_sync::tools_page(
            state,
            crate::ui::theme::app_theme(dark),
            dark,
            &mut layer,
        );
        rune_kit::root(page, layer)
    }

    fn click(rt: &mut Runtime<AppState>, key: &str) {
        let (x, y) = rt
            .find(key)
            .unwrap_or_else(|| panic!("missing actual control {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        rt.settle_all();
    }

    #[test]
    fn mounted_migration_history_ignores_retired_reads_and_distinguishes_error_and_empty() {
        let jobs = Rc::new(RefCell::new(Vec::new()));
        let mut state = AppState::default();
        state.desktop = Box::new(Reads::history(jobs.clone()));
        state.active = Section::Tools;
        let mut rt = Runtime::new(state, view, (1100.0, 800.0), Env::new(false, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        click(&mut rt, "migration-history-open");
        let (old, operation) = jobs.borrow()[0];
        assert_eq!(operation, MigrationOperation::DataTransfer);
        assert!(rt.find("migration-run-loading").is_some());
        assert!(rt.find("migration-run-empty").is_none());

        rt.state.select(Section::Connections);
        rt.state.select(Section::Tools);
        rt.frame(0.0);
        rt.settle_all();
        click(&mut rt, "migration-history-open");
        let (next, operation) = jobs.borrow()[1];
        assert_eq!(operation, MigrationOperation::DataTransfer);
        assert_ne!(old, next);
        rt.state
            .deliver_host_job(AdapterDelivery::NativeMigrationHistoryRead {
                epoch: old,
                operation,
                result: Err("obsolete".into()),
            });
        rt.frame(0.0);
        rt.settle_all();
        assert!(rt.find("migration-run-loading").is_some());
        rt.state
            .deliver_host_job(AdapterDelivery::NativeMigrationHistoryRead {
                epoch: next,
                operation,
                result: Err("raw backend error".into()),
            });
        rt.frame(0.0);
        rt.settle_all();
        assert!(rt.find("migration-run-error").is_some());
        assert!(rt.find("migration-run-empty").is_none());

        click(&mut rt, "migration-run-history-dialog-close");
        click(&mut rt, "migration-history-open");
        let (last, operation) = jobs.borrow()[2];
        assert_eq!(operation, MigrationOperation::DataTransfer);
        rt.state
            .deliver_host_job(AdapterDelivery::NativeMigrationHistoryRead {
                epoch: last,
                operation,
                result: Ok(Vec::new()),
            });
        rt.frame(0.0);
        rt.settle_all();
        assert!(rt.find("migration-run-empty").is_some());
        assert!(rt.find("migration-run-error").is_none());
        assert!(rt.find("migration-run-loading").is_none());
        rt.state.set_native_tool(NativeTool::SchemaDiff);
        rt.frame(0.0);
        rt.settle_all();
        assert!(rt.find("migration-history-open").is_some());
        assert!(rt.find("migration-run-history").is_none());
        assert_eq!(jobs.borrow().len(), 3);
    }

    fn press(rt: &mut Runtime<AppState>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(0.0);
        rt.settle_all();
    }

    fn has_focus(rt: &Runtime<AppState>, key: &str) -> bool {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.focused && e.key.as_deref() == Some(key))
    }

    fn tab_to(rt: &mut Runtime<AppState>, key: &str) {
        for _ in 0..14 {
            if has_focus(rt, key) {
                return;
            }
            press(rt, Key::Tab);
        }
        panic!("could not Tab to {key}");
    }

    #[test]
    fn mounted_migration_history_during_compare_and_sync_selects_and_restores_focus() {
        for (tool, operation, dark) in [
            (
                NativeTool::SchemaDiff,
                MigrationOperation::SchemaDiff,
                false,
            ),
            (NativeTool::SyncPreview, MigrationOperation::DataSync, true),
        ] {
            let jobs = Rc::new(RefCell::new(Vec::new()));
            let mut state = AppState::default();
            state.desktop = Box::new(Reads::history(jobs.clone()));
            state.active = Section::Tools;
            state.set_native_tool(tool);
            let comparison_finished = match tool {
                NativeTool::SchemaDiff => {
                    state.native_transfer.comparing_schema = true;
                    AdapterDelivery::NativeSchemaCompared {
                        epoch: 0,
                        result: Err("Comparison failed".into()),
                    }
                }
                NativeTool::SyncPreview => {
                    state.native_transfer.previewing_sync = true;
                    AdapterDelivery::NativeSyncPreviewed {
                        epoch: 0,
                        result: Err("Preview failed".into()),
                    }
                }
                NativeTool::Transfer => unreachable!(),
            };
            let mut rt = Runtime::new(state, view, (560.0, 420.0), Env::new(dark, 1.0));
            rt.frame(0.0);
            rt.settle_all();

            tab_to(&mut rt, "migration-history-open");
            press(&mut rt, Key::Enter);
            let (epoch, requested_operation) = jobs.borrow()[0];
            assert_eq!(requested_operation, operation);
            assert!(rt.find("migration-run-loading").is_some());

            rt.state.deliver_host_job(comparison_finished);
            rt.frame(0.0);
            assert!(!rt.state.native_transfer.busy());
            assert!(rt.find("migration-run-loading").is_some());

            rt.state
                .deliver_host_job(AdapterDelivery::NativeMigrationHistoryRead {
                    epoch,
                    operation: MigrationOperation::DataTransfer,
                    result: Err("old operation".into()),
                });
            rt.frame(0.0);
            assert!(rt.find("migration-run-loading").is_some());

            rt.state
                .deliver_host_job(AdapterDelivery::NativeMigrationHistoryRead {
                    epoch,
                    operation,
                    result: Ok(vec![NativeMigrationHistoryRow {
                        id: "scoped-run".into(),
                        status: "failed".into(),
                        outcome: "failed".into(),
                        phase: "finished".into(),
                        profile_id: None,
                        profile_revision: None,
                        started_at: "2026-11-29T10:00:00Z".into(),
                        selected_count: 1,
                        committed_count: 0,
                        failed_count: 1,
                        conflict_count: 0,
                        rollback_outcome: "completed".into(),
                        error_summary: None,
                        confirmed_data_rows: Vec::new(),
                        recovery_revision: None,
                    }]),
                });
            rt.frame(0.0);
            rt.settle_all();
            assert!(rt.find("migration-run-detail").is_none());
            tab_to(&mut rt, "migration-run-scoped-run");
            press(&mut rt, Key::Enter);
            assert!(rt.find("migration-run-detail").is_some());
            let [x, y, w, h] = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some("migration-run-history-dialog"))
                .unwrap()
                .rect;
            assert!(x >= 0.0 && y >= 0.0 && x + w <= 560.0 && y + h <= 420.0);

            press(&mut rt, Key::Escape);
            assert!(rt.find("migration-run-detail").is_none());
            assert!(has_focus(&rt, "migration-history-open"));
            assert_eq!(jobs.borrow().len(), 1);
        }
    }

    #[test]
    fn mounted_sync_recovery_rejects_busy_submission_and_ignores_retired_results() {
        let jobs = Rc::new(RefCell::new(Vec::new()));
        let recoveries = Rc::new(RefCell::new(Vec::new()));
        let mut state = AppState::default();
        state.desktop = Box::new(Reads {
            history: jobs.clone(),
            recovery: recoveries.clone(),
        });
        state.active = Section::Tools;
        state.set_native_tool(NativeTool::SyncPreview);
        let mut rt = Runtime::new(state, view, (560.0, 420.0), Env::new(false, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        tab_to(&mut rt, "migration-history-open");
        press(&mut rt, Key::Enter);
        let (epoch, operation) = jobs.borrow()[0];
        let row = NativeMigrationHistoryRow {
            id: "uncertain".into(),
            status: "interrupted".into(),
            outcome: "unknown".into(),
            phase: "interrupted".into(),
            profile_id: None,
            profile_revision: None,
            started_at: "2026-11-29T10:00:00Z".into(),
            selected_count: 1,
            committed_count: 0,
            failed_count: 0,
            conflict_count: 0,
            rollback_outcome: "unknown".into(),
            error_summary: None,
            confirmed_data_rows: Vec::new(),
            recovery_revision: Some([42; 32]),
        };
        rt.state
            .deliver_host_job(AdapterDelivery::NativeMigrationHistoryRead {
                epoch,
                operation,
                result: Ok(vec![row.clone()]),
            });
        rt.frame(0.0);
        rt.settle_all();
        tab_to(&mut rt, "migration-run-uncertain");
        press(&mut rt, Key::Enter);
        tab_to(&mut rt, "migration-run-reconcile");

        rt.state.native_transfer.previewing_sync = true;
        press(&mut rt, Key::Enter);
        assert!(rt.find("migration-run-error").is_some());
        assert!(recoveries.borrow().is_empty());
        rt.state.native_transfer.previewing_sync = false;
        tab_to(&mut rt, "migration-run-reconcile");
        press(&mut rt, Key::Enter);
        assert_eq!(recoveries.borrow().as_slice(), &[(epoch, row)]);
        assert!(rt.state.native_transfer.history_reconciling);

        press(&mut rt, Key::Escape);
        assert!(has_focus(&rt, "migration-history-open"));
        assert!(!rt.state.native_transfer.history_reconciling);
        rt.state
            .deliver_host_job(AdapterDelivery::NativeSyncHistoryRecovered {
                epoch,
                result: Ok(NativeSyncHistoryRecovery::ReviewScope {
                    source: None,
                    target: None,
                    reason:
                        datazen_ui_api::native_transfer::NativeSyncHistoryReview::ChangedProfile,
                }),
            });
        rt.frame(0.0);
        rt.settle_all();
        assert!(rt.state.native_transfer.sync_recovery_scope.is_none());
        assert!(rt.find("migration-run-history").is_none());
        assert_eq!(recoveries.borrow().len(), 1);
    }
}
