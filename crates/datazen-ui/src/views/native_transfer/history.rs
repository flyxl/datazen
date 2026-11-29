
//! Transfer-only History on the mounted native Tools route.
use crate::{
    components::migration::migration_run_history_dialog::{
        MigrationOperation, MigrationRunHistoryDialog, MigrationRunRecord,
    },
    native_transfer_state::{NativeTool, TransferHistoryLoad},
    state_def::AppState, types::Section,
};
use datazen_ui_api::{native_transfer::NativeTransferHistoryRow, AdapterJob};
use rune::El;

impl AppState {
    pub(crate) fn native_transfer_history_available(&self) -> bool {
        self.active == Section::Tools
            && self.native_transfer.tool == NativeTool::Transfer
            && !self.native_tools_backup_open
            && !self.native_transfer.busy()
            && !self.native_transfer.mapping.open
            && self.desktop.supports_native_transfer_history()
    }

    pub(crate) fn retire_native_transfer_history(&mut self) {
        let state = &mut self.native_transfer;
        if state.history.take().is_some() {
            state.history_epoch = state.history_epoch.wrapping_add(1);
        }
    }

    fn open_native_transfer_history(&mut self) {
        if !self.native_transfer_history_available() || self.native_transfer.history.is_some() {
            return;
        }
        let state = &mut self.native_transfer;
        state.history_epoch = state.history_epoch.wrapping_add(1);
        state.history = Some(TransferHistoryLoad::Loading);
        let epoch = state.history_epoch;
        if !self.desktop.begin_job(AdapterJob::ReadNativeTransferHistory { epoch }) {
            self.apply_native_transfer_history(epoch, Err("Could not read migration run history.".into()));
        }
    }

    pub(crate) fn apply_native_transfer_history(
        &mut self, epoch: u64, result: Result<Vec<NativeTransferHistoryRow>, String>,
    ) {
        if !self.native_transfer_history_available() {
            self.retire_native_transfer_history();
            return;
        }
        let state = &mut self.native_transfer;
        if state.history_epoch != epoch || !matches!(state.history.as_ref(), Some(TransferHistoryLoad::Loading)) {
            return;
        }
        state.history = Some(match result {
            Ok(rows) => TransferHistoryLoad::Ready { rows, selected: None },
            Err(_) => TransferHistoryLoad::Error,
        });
    }

    fn select_native_transfer_history_row(&mut self, epoch: u64, id: String) {
        if !self.native_transfer_history_available() || self.native_transfer.history_epoch != epoch {
            return;
        }
        if let Some(TransferHistoryLoad::Ready { rows, selected }) = &mut self.native_transfer.history {
            if rows.iter().any(|row| row.id == id) {
                *selected = Some(id);
            }
        }
    }
}

pub(super) fn build(state: &AppState, dark: bool) -> Vec<El> {
    if !state.native_transfer_history_available() {
        return Vec::new();
    }
    let epoch = state.native_transfer.history_epoch;
    let history = state.native_transfer.history.as_ref();
    let mut dialog = MigrationRunHistoryDialog::<AppState>::new(MigrationOperation::DataTransfer)
        .open(history.is_some())
        .open_epoch(epoch)
        .on_open(AppState::open_native_transfer_history)
        .on_close(move |s| {
            if s.native_transfer.history_epoch == epoch {
                s.retire_native_transfer_history();
            }
        })
        .on_select(move |s, id| s.select_native_transfer_history_row(epoch, id));
    match history {
        Some(TransferHistoryLoad::Loading) => { dialog = dialog.loading(true); }
        Some(TransferHistoryLoad::Error) => {
            dialog = dialog.error(Some("Could not read migration run history.".into()));
        }
        Some(TransferHistoryLoad::Ready { rows, selected }) => {
            let items = rows.iter().map(|row| MigrationRunRecord {
                id: row.id.clone(), operation: MigrationOperation::DataTransfer,
                status: row.status.clone(), outcome: row.outcome.clone(), phase: row.phase.clone(),
                profile_id: None, profile_revision: None, started_at: row.started_at.clone(),
                selected_count: row.selected_count, committed_count: row.committed_count,
                failed_count: row.failed_count, conflict_count: row.conflict_count,
                rollback_outcome: row.rollback_outcome.clone(), error_summary: row.error_summary.clone(),
            }).collect();
            dialog = dialog.items(items).selected(selected.clone());
        }
        None => {}
    }
    dialog.build(dark)
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{AdapterDelivery, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage};
    use rune::{Cx, Env, Runtime};
    use std::{cell::RefCell, rc::Rc};

    struct Reads(Rc<RefCell<Vec<u64>>>);

    impl DesktopAdapter for Reads {
        fn supports_native_transfer(&self) -> bool { true }
        fn supports_native_transfer_history(&self) -> bool { true }
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> { Ok(vec![]) }

        fn read_table_page(&mut self, _: &str, _: u32, _: u32,
            _: Option<&ColumnSort>, _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> { panic!("history is not a table read") }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("history is read-only")
        }

        fn begin_job(&mut self, job: AdapterJob) -> bool {
            let AdapterJob::ReadNativeTransferHistory { epoch } = job else {
                panic!("history cannot dispatch an operation")
            };
            self.0.borrow_mut().push(epoch);
            true
        }
    }

    fn view(state: &AppState, _: &mut Cx<AppState>) -> El {
        crate::views::tools_sync::tools_page(state, crate::ui::theme::app_theme(false), false)
    }

    fn click(rt: &mut Runtime<AppState>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing actual control {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        rt.settle_all();
    }

    #[test]
    fn mounted_transfer_history_ignores_retired_reads_and_distinguishes_error_and_empty() {
        let jobs = Rc::new(RefCell::new(Vec::new()));
        let mut state = AppState::default();
        state.desktop = Box::new(Reads(jobs.clone()));
        state.active = Section::Tools;
        let mut rt = Runtime::new(state, view, (1100.0, 800.0), Env::new(false, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        click(&mut rt, "migration-history-open");
        let old = jobs.borrow()[0];
        assert!(rt.find("migration-run-loading").is_some());
        assert!(rt.find("migration-run-empty").is_none());

        rt.state.select(Section::Connections);
        rt.state.select(Section::Tools);
        rt.frame(0.0);
        rt.settle_all();
        click(&mut rt, "migration-history-open");
        let next = jobs.borrow()[1];
        assert_ne!(old, next);
        rt.state.deliver_host_job(AdapterDelivery::NativeTransferHistoryRead {
            epoch: old, result: Err("obsolete".into()),
        });
        rt.frame(0.0);
        rt.settle_all();
        assert!(rt.find("migration-run-loading").is_some());
        rt.state.deliver_host_job(AdapterDelivery::NativeTransferHistoryRead {
            epoch: next, result: Err("raw backend error".into()),
        });
        rt.frame(0.0);
        rt.settle_all();
        assert!(rt.find("migration-run-error").is_some());
        assert!(rt.find("migration-run-empty").is_none());

        click(&mut rt, "migration-run-history-dialog-close");
        click(&mut rt, "migration-history-open");
        let last = jobs.borrow()[2];
        rt.state.deliver_host_job(AdapterDelivery::NativeTransferHistoryRead {
            epoch: last, result: Ok(Vec::new()),
        });
        rt.frame(0.0);
        rt.settle_all();
        assert!(rt.find("migration-run-empty").is_some());
        assert!(rt.find("migration-run-error").is_none());
        assert!(rt.find("migration-run-loading").is_none());
        rt.state.set_native_tool(NativeTool::SchemaDiff);
        rt.frame(0.0);
        rt.settle_all();
        assert!(rt.find("migration-history-open").is_none());
        assert!(rt.find("migration-run-history").is_none());
        assert_eq!(jobs.borrow().len(), 3);
    }
}
