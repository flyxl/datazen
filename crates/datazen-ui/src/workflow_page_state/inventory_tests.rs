use super::*;
use crate::types::Section;
use datazen_ui_api::{AdapterDelivery, DesktopAdapter};
use std::cell::RefCell;

struct ReadOnlyInventory(Rc<RefCell<Vec<u64>>>);
datazen_ui_api::default_desktop_ports!(ReadOnlyInventory, except WorkflowPort);
impl datazen_ui_api::ports::ConnectionPort for ReadOnlyInventory {
    fn list_connections(&mut self) -> Result<Vec<datazen_ui_api::ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}
impl datazen_ui_api::ports::TablePort for ReadOnlyInventory {}
impl datazen_ui_api::ports::WorkflowPort for ReadOnlyInventory {
    fn workflow_read_only(&self) -> bool {
        true
    }

    fn begin_workflow_inventory(&mut self, generation: u64) -> bool {
        self.0.borrow_mut().push(generation);
        true
    }
}
impl DesktopAdapter for ReadOnlyInventory {}

fn row(id: &str) -> datazen_ui_api::WorkflowListItem {
    datazen_ui_api::WorkflowListItem {
        id: id.into(),
        name: "Same title".into(),
        description: "Authoritative server inventory".into(),
        variables: vec![datazen_ui_api::WorkflowVariable {
            name: "limit".into(),
            r#type: "number".into(),
            description: "Exact limit".into(),
            required: Some(true),
            default: Some(serde_json::json!(i64::MAX)),
        }],
        scheduled: Some(false),
    }
}

#[test]
fn asynchronous_inventory_owns_the_exact_rows_and_cannot_run_or_write() {
    let requests = Rc::new(RefCell::new(Vec::new()));
    let mut state = AppState::default();
    state.desktop = Box::new(ReadOnlyInventory(requests.clone()));
    state.active = Section::Workflows;
    state.fetch_workflow_list();
    state.fetch_workflow_list();
    state.reload_workflows();
    state.reload_workflows();
    assert_eq!(requests.borrow().as_slice(), &[1]);
    assert!(state.workflow.workflow_list_loading);
    state.deliver_host_job(AdapterDelivery::WorkflowInventory {
        generation: 1,
        result: Ok(vec![row("superseded")]),
    });
    assert_eq!(requests.borrow().as_slice(), &[1, 2]);
    assert!(state.workflow.workflow_list.is_empty());
    state.deliver_host_job(AdapterDelivery::WorkflowInventory {
        generation: 1,
        result: Ok(vec![row("retired")]),
    });
    assert!(state.workflow.workflow_list_loading);
    state.deliver_host_job(AdapterDelivery::WorkflowInventory {
        generation: 2,
        result: Ok(vec![row("one"), row("two")]),
    });
    assert_eq!(state.workflow.workflow_list.len(), 2);
    let owner = Rc::downgrade(&state.workflow.workflow_list);
    state.select_rendered_workflow_row(&owner, 1);
    let panel = state.workflow.active_workflow_run_panel().unwrap();
    assert_eq!(panel.saved_id.as_deref(), Some("two"));
    assert_eq!(panel.variables[0].1.text, i64::MAX.to_string());
    state.execute_active_workflow();
    assert!(!state.workflow_run_is_pending());
    state.open_workflow_edit_panel(None);
    state.open_workflow_ai_create_panel();
    state.edit_saved_workflow_from_list("two");
    state.ask_workflow_row_delete("two", Some("two"));
    assert!(state.workflow.workflow_confirm_request.is_none());
    assert_eq!(state.workflow.workflow_panels.len(), 1);
    state.set_workflow_side_tab(WorkflowSideTab::History);
    assert_eq!(state.workflow.workflow_side_tab, WorkflowSideTab::Workflows);
    let mut runtime = rune::Runtime::new(
        state,
        crate::view,
        (960.0, 720.0),
        rune::Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    runtime.frame(0.0);
    assert!(runtime.find("workflow-inventory-readonly-hint").is_some());
    assert!(runtime.find("workflow-create").is_none());
    assert!(runtime.find("workflow-ai-create-button").is_none());
    let (x, y) = runtime.find("workflow-execute-button").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(1.0);
    assert!(!runtime.state.workflow_run_is_pending());
    runtime.state.reload_workflows();
    assert_eq!(requests.borrow().as_slice(), &[1, 2, 3]);
    runtime
        .state
        .deliver_host_job(AdapterDelivery::WorkflowInventory {
            generation: 3,
            result: Err("The signed-in identity changed.".into()),
        });
    assert!(runtime.state.workflow.workflow_list.is_empty());
    assert!(runtime.state.workflow.workflow_panels.is_empty());
    assert!(owner.upgrade().is_none());
    runtime.state.select_rendered_workflow_row(&owner, 0);
    assert!(runtime.state.workflow.workflow_panels.is_empty());
    runtime.invalidate();
    runtime.settle_all();
    runtime.frame(1.2);
    assert!(runtime.find("workflow-store-error-text").is_some());
    assert!(runtime.find("workflow-operation-error").is_some());
    let text = runtime.state.workflow.workflow_store_error.as_deref().unwrap();
    assert_eq!(text, "The signed-in identity changed.");
    assert_eq!(runtime.state.workflow.workflow_operation_error().unwrap().as_ptr(), text.as_ptr());
    let (x, y) = runtime.find("workflow-operation-error-dismiss").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.settle_all();
    runtime.frame(1.4);
    assert!(runtime.state.workflow.workflow_operation_error().is_none());
    assert!(runtime.find("workflow-operation-error").is_none());
    assert!(runtime.find("workflow-store-error-text").is_some());
    runtime.state.reload_workflows();
    assert_eq!(requests.borrow().as_slice(), &[1, 2, 3, 4]);
    assert!(runtime.state.workflow.workflow_store_error.is_none());
    runtime.state.deliver_host_job(AdapterDelivery::WorkflowInventory {
        generation: 4,
        result: Ok(vec![row("fresh")]),
    });
    runtime.invalidate();
    runtime.settle_all();
    runtime.frame(1.6);
    assert_eq!(runtime.state.workflow.workflow_list.len(), 1);
    assert!(runtime.find("workflow-store-error-text").is_none());
    assert!(runtime.find("workflow-operation-error").is_none());
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum HistoryCall {
    List(u64),
    Report(u64, String, String),
}

struct ReadOnlyHistory(Rc<RefCell<Vec<HistoryCall>>>);
datazen_ui_api::default_desktop_ports!(ReadOnlyHistory, except WorkflowPort);
impl datazen_ui_api::ports::ConnectionPort for ReadOnlyHistory {
    fn list_connections(&mut self) -> Result<Vec<datazen_ui_api::ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}
impl datazen_ui_api::ports::TablePort for ReadOnlyHistory {}
impl datazen_ui_api::ports::WorkflowPort for ReadOnlyHistory {
    fn workflow_read_only(&self) -> bool { true }
    fn supports_workflow_history_read(&self) -> bool { true }
    fn begin_workflow_inventory(&mut self, _: u64) -> bool { true }
    fn begin_workflow_history(&mut self, generation: u64) -> bool {
        self.0.borrow_mut().push(HistoryCall::List(generation));
        true
    }
    fn begin_workflow_report(&mut self, generation: u64, id: &str, workflow: &str) -> bool {
        self.0.borrow_mut().push(HistoryCall::Report(generation, id.into(), workflow.into()));
        true
    }
}
impl DesktopAdapter for ReadOnlyHistory {}

fn history(id: &str, workflow: &str) -> HistoryListItem {
    HistoryListItem {
        id: id.into(), workflow_id: workflow.into(), workflow_name: "Same".into(),
        success: true, total_time_ms: 9, created_at: "2026-12-30".into(),
    }
}

#[test]
fn workflow_history_read_is_exactly_owned_and_never_simulates_a_report_or_clear() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let mut state = AppState::default();
    state.desktop = Box::new(ReadOnlyHistory(calls.clone()));
    state.active = Section::Workflows;
    state.set_workflow_side_tab(WorkflowSideTab::History);
    state.set_workflow_side_tab(WorkflowSideTab::History);
    assert_eq!(calls.borrow().as_slice(), &[HistoryCall::List(1)]);
    assert!(state.workflow.workflow_history_loading());
    let rows = vec![history("one", "flow-a"), history("two", "flow-b")];
    state.deliver_host_job(AdapterDelivery::WorkflowHistory { generation: 0, result: Ok(rows.clone()) });
    assert!(state.workflow.workflow_history_items.is_empty());
    state.deliver_host_job(AdapterDelivery::WorkflowHistory { generation: 1, result: Ok(rows.clone()) });
    assert_eq!(state.workflow.workflow_history_items, rows);
    state.open_workflow_history_detail("missing", "Same");
    state.open_workflow_history_detail("two", "Same");
    state.open_workflow_history_detail("one", "Same");
    assert_eq!(calls.borrow().as_slice(), &[
        HistoryCall::List(1), HistoryCall::Report(2, "two".into(), "flow-b".into())
    ]);
    assert!(state.workflow.workflow_panels.is_empty());
    let report = Arc::new(datazen_ui_api::WorkflowExecutionResult {
        success: true, final_output: "Authoritative recorded report".into(),
        steps: Vec::new(), total_time_ms: 9, error: None,
    });
    state.set_workflow_side_tab(WorkflowSideTab::Workflows);
    state.deliver_host_job(AdapterDelivery::WorkflowReport { generation: 2, result: Ok(report.clone()) });
    assert!(state.workflow.workflow_panels.is_empty());
    state.set_workflow_side_tab(WorkflowSideTab::History);
    state.deliver_host_job(AdapterDelivery::WorkflowHistory { generation: 3, result: Ok(rows) });
    state.open_workflow_history_detail("two", "Same");
    state.deliver_host_job(AdapterDelivery::WorkflowReport { generation: 2, result: Ok(report.clone()) });
    assert!(state.workflow.workflow_panels.is_empty());
    state.deliver_host_job(AdapterDelivery::WorkflowReport { generation: 4, result: Ok(report.clone()) });
    let Some(WorkflowPanel::History(opened)) = state.workflow.active_workflow_panel() else {
        panic!("read-only report did not mount");
    };
    assert_eq!(opened.history_id, "two");
    assert!(Arc::ptr_eq(&opened.result, &report));
    state.ask_workflow_history_clear();
    assert!(state.workflow.workflow_confirm_request.is_none());

    let mut rt = rune::Runtime::new(state, crate::view, (960.0, 720.0),
        rune::Env { system_dark: false, scale: 1.0 });
    rt.frame(0.0);
    assert!(rt.find("workflow-history-list").is_some());
    assert!(rt.find("workflow-history-list-item-two").is_some());
    assert!(rt.find("workflow-history-list-clear").is_none());

    rt.state.load_workflow_history();
    rt.state.deliver_host_job(AdapterDelivery::WorkflowHistory {
        generation: 5, result: Err("PermissionDenied".into()),
    });
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.state.workflow.workflow_history_items.is_empty());
    assert!(rt.state.workflow.workflow_panels.is_empty());
    assert!(rt.state.workflow.workflow_history_read.failed);
    assert!(rt.find("workflow-history-unavailable").is_some());
    assert!(rt.find("workflow-operation-error").is_some());
    assert!(rt.find("workflow-history-list-empty").is_none());
    assert!(rt.find("workflow-history-list-item-two").is_none());
}
