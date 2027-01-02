use super::*;
use crate::views::workflow_page::WorkflowListItem;
use datazen_ui_api::{
    AdapterDelivery, AdapterJob, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter,
    NativeDashboardBoard, NativeDashboardCatalogError, NativeWorkflowDashboardBinding,
    NativeWorkflowRun, TablePage, WorkflowExecutionResult, DESKTOP_NOT_IMPLEMENTED,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[derive(Default)]
struct Calls {
    runs: Vec<(u32, String)>,
    saves: Vec<(NativeWorkflowDashboardTarget, String, String)>,
}

struct Probe(Rc<RefCell<Calls>>);
datazen_ui_api::default_desktop_ports!(Probe, except DashboardPort);

impl datazen_ui_api::ports::ConnectionPort for Probe {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::TablePort for Probe {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl datazen_ui_api::ports::DashboardPort for Probe {
    fn list_native_dashboard_boards(
        &self,
    ) -> Result<Vec<NativeDashboardBoard>, NativeDashboardCatalogError> {
        Ok(vec![NativeDashboardBoard {
            id: "nondefault".into(),
            name: "Existing".into(),
        }])
    }

    fn bind_native_workflow_dashboard(
        &mut self,
        target: NativeWorkflowDashboardTarget,
        workflow_id: &str,
        run_id: &str,
    ) -> Result<NativeWorkflowDashboardBinding, NativeWorkflowDashboardBindError> {
        self.0
            .borrow_mut()
            .saves
            .push((target, workflow_id.into(), run_id.into()));
        Err(NativeWorkflowDashboardBindError::CaptureUnavailable)
    }
}

impl DesktopAdapter for Probe {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        let AdapterJob::RunNativeWorkflowById {
            workflow_id,
            generation,
            ..
        } = job
        else {
            panic!("only an explicitly requested saved Workflow may run");
        };
        self.0.borrow_mut().runs.push((generation, workflow_id));
        true
    }
}

fn open_run(state: &mut AppState, id: &str) {
    state.select_workflow_list_item(&WorkflowListItem {
        id: id.into(),
        saved_id: Some(id.into()),
        name: "Same display name".into(),
        description: None,
        variables: Vec::new(),
        scheduled: false,
    });
}

fn reply(
    state: &mut AppState,
    calls: &Rc<RefCell<Calls>>,
    run_id: &str,
    report: &Arc<WorkflowExecutionResult>,
) {
    let (generation, workflow_id) = calls.borrow().runs.last().unwrap().clone();
    state.deliver_host_job(AdapterDelivery::NativeWorkflowRun {
        generation,
        results: Ok(NativeWorkflowRun {
            workflow_id,
            history_run_id: Some(run_id.into()),
            report: Arc::clone(report),
        }),
    });
}

fn fixture() -> (AppState, Rc<RefCell<Calls>>, Arc<WorkflowExecutionResult>) {
    let mut state = AppState::default();
    let calls = Rc::new(RefCell::new(Calls::default()));
    state.desktop = Box::new(Probe(Rc::clone(&calls)));
    state.active = Section::Workflows;
    let report = Arc::new(WorkflowExecutionResult {
        success: true,
        final_output: "saved".into(),
        steps: Vec::new(),
        total_time_ms: 2,
        error: None,
    });
    open_run(&mut state, "first");
    state.execute_active_workflow();
    reply(&mut state, &calls, "first-original", &report);
    (state, calls, report)
}

#[test]
fn dashboard_confirmation_uses_this_panels_exact_original_and_does_not_run_it_again() {
    let (mut state, calls, _) = fixture();
    state.open_add_to_dashboard();
    let dialog = &state.workflow.workflow_add_dashboard.dialog;
    assert!(dialog.can_confirm());
    let choice = dialog.confirm();
    state.confirm_dashboard_attach(choice);
    let calls = calls.borrow();
    assert_eq!(calls.runs, [(1, "first".to_owned())]);
    assert_eq!(
        calls.saves,
        [(
            NativeWorkflowDashboardTarget::Existing {
                id: "nondefault".into()
            },
            "first".into(),
            "first-original".into()
        )]
    );
}

#[test]
fn a_replaced_workflow_panel_or_newer_run_cannot_reuse_an_old_dashboard_confirmation() {
    for retired in ["closed-record", "new-report"] {
        let (mut state, calls, report) = fixture();
        state.open_add_to_dashboard();
        let dialog = &state.workflow.workflow_add_dashboard.dialog;
        assert!(dialog.can_confirm());
        let choice = dialog.confirm();
        if retired == "closed-record" {
            let original = state.workflow.active_workflow_run_panel().unwrap().id.clone();
            open_run(&mut state, "peer");
            state.close_workflow_panel(&original);
        }
        state.execute_active_workflow();
        assert!(state
            .workflow.active_workflow_run_panel()
            .unwrap()
            .history_run_id
            .is_none());
        reply(&mut state, &calls, "replacement-history", &report);
        assert!(Arc::ptr_eq(
            state
                .workflow.active_workflow_run_panel()
                .unwrap()
                .result
                .as_ref()
                .unwrap(),
            &report
        ));

        state.confirm_dashboard_attach(choice);
        assert_eq!(
            state.workflow.workflow_add_dashboard.dialog.error,
            Some("dashboard.nativeAttachStaleRun")
        );
        assert!(calls.borrow().saves.is_empty());
        assert_eq!(
            calls.borrow().runs.len(),
            2,
            "confirmation must never run a Workflow"
        );
    }
}
