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
                state.tools.native_transfer.comparing_schema = true;
                AdapterDelivery::NativeSchemaCompared {
                    epoch: 0,
                    result: Err("Comparison failed".into()),
                }
            }
            NativeTool::SyncPreview => {
                state.tools.native_transfer.previewing_sync = true;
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
        assert!(!rt.state.tools.native_transfer.busy());
        assert!(rt.find("migration-run-loading").is_some());

        rt.state
            .deliver_host_job(AdapterDelivery::NativeMigrationHistoryRead {
                epoch,
                operation: MigrationOperation::DataTransfer,
                result: Err("old operation".into()),
            });
        rt.frame(0.0);
        assert!(rt.find("migration-run-loading").is_some());

        let row = NativeMigrationHistoryRow {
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
        };
        rt.state
            .deliver_host_job(AdapterDelivery::NativeMigrationHistoryRead {
                epoch,
                operation: MigrationOperation::DataTransfer,
                result: Ok(vec![row.clone()]),
            });
        rt.frame(0.0);
        assert!(rt.find("migration-run-loading").is_some());
        assert!(rt.find("migration-run-scoped-run").is_none());

        rt.state
            .deliver_host_job(AdapterDelivery::NativeMigrationHistoryRead {
                epoch,
                operation,
                result: Ok(vec![row]),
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

    rt.state.tools.native_transfer.previewing_sync = true;
    press(&mut rt, Key::Enter);
    assert!(rt.find("migration-run-error").is_some());
    assert!(recoveries.borrow().is_empty());
    rt.state.tools.native_transfer.previewing_sync = false;
    tab_to(&mut rt, "migration-run-reconcile");
    press(&mut rt, Key::Enter);
    assert_eq!(recoveries.borrow().as_slice(), &[(epoch, row)]);
    assert!(rt.state.tools.native_transfer.history_reconciling);

    press(&mut rt, Key::Escape);
    assert!(has_focus(&rt, "migration-history-open"));
    assert!(!rt.state.tools.native_transfer.history_reconciling);
    rt.state
        .deliver_host_job(AdapterDelivery::NativeSyncHistoryRecovered {
            epoch,
            result: Ok(NativeSyncHistoryRecovery::ReviewScope {
                source: None,
                target: None,
                reason: datazen_ui_api::native_transfer::NativeSyncHistoryReview::ChangedProfile,
            }),
        });
    rt.frame(0.0);
    rt.settle_all();
    assert!(rt.state.tools.native_transfer.sync_recovery_scope.is_none());
    assert!(rt.find("migration-run-history").is_none());
    assert_eq!(recoveries.borrow().len(), 1);
}
