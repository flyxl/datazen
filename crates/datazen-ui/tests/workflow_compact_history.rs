use std::{cell::RefCell, rc::Rc};

use datazen_ui::{AppState, Section};
use datazen_ui_api::{
    ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage, WorkflowListItem,
    WorkflowRunListItem,
};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

#[derive(Default)]
struct History {
    attempts: usize,
    cleared: bool,
    fail: bool,
    workflow_delete_attempts: Vec<String>,
    workflow_deleted: bool,
    workflow_renamed: bool,
}

struct HistoryAdapter {
    history: Rc<RefCell<History>>,
    can_clear: bool,
}

datazen_ui_api::default_desktop_ports!(HistoryAdapter, except AiPort, WorkflowPort);

impl datazen_ui_api::ports::AiPort for HistoryAdapter {
    fn check_native_ai_workflow_history(&self, _connection_id: &str) -> Result<(), String> {
        Ok(())
    }
}

impl datazen_ui_api::ports::ConnectionPort for HistoryAdapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::TablePort for HistoryAdapter {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err("unavailable in the workflow history fixture".into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err("unavailable in the workflow history fixture".into())
    }
}

impl datazen_ui_api::ports::WorkflowPort for HistoryAdapter {
    fn list_native_workflow_history(&self) -> Result<Vec<WorkflowRunListItem>, String> {
        Ok(if self.history.borrow().cleared {
            Vec::new()
        } else {
            vec![WorkflowRunListItem {
                id: "compact-run".into(),
                workflow_id: "sample-workflow".into(),
                workflow_name: "Sample workflow".into(),
                success: true,
                total_time_ms: 4,
                created_at: "2026-11-01T09:00:00Z".into(),
            }]
        })
    }

    fn supports_native_workflow_history_clear(&self) -> bool {
        self.can_clear
    }

    fn clear_native_workflow_history(&mut self) -> Result<(), String> {
        let mut history = self.history.borrow_mut();
        history.attempts += 1;
        if history.fail {
            return Err("History is unavailable".into());
        }
        history.cleared = true;
        Ok(())
    }

    fn native_workflow_list(&self) -> Result<Vec<WorkflowListItem>, String> {
        let fixture = self.history.borrow();
        Ok(["target", "neighbor"]
            .into_iter()
            .filter(|id| *id != "target" || !fixture.workflow_deleted)
            .map(|id| WorkflowListItem {
                id: id.into(),
                name: if id == "target" && fixture.workflow_renamed {
                    "Replacement".into()
                } else {
                    "Same title".into()
                },
                description: String::new(),
                variables: Vec::new(),
                scheduled: None,
            })
            .collect())
    }

    fn delete_visible_workflow_by_id(&mut self, id: &str) -> Result<(), String> {
        let mut fixture = self.history.borrow_mut();
        fixture.workflow_delete_attempts.push(id.into());
        if fixture.fail || id != "target" {
            return Err("Delete refused by fixture".into());
        }
        fixture.workflow_deleted = true;
        Ok(())
    }
}

impl DesktopAdapter for HistoryAdapter {}

fn runtime(can_clear: bool, configured: bool) -> (Runtime<AppState>, Rc<RefCell<History>>) {
    let history = Rc::new(RefCell::new(History::default()));
    let mut state = datazen_ui::start_shared_app_state(Some(Box::new(HistoryAdapter {
        history: history.clone(),
        can_clear,
    })));
    state.active = Section::Workspace;
    state.desktop_connection = Some("test-connection".into());
    state.ai_chat_open = true;
    state.ai_chat_panel.set_is_configured(configured);
    let mut rt = Runtime::new(
        state,
        datazen_ui::view,
        (1100.0, 680.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    (rt, history)
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("{key} must be mounted"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0);
}

fn press(rt: &mut Runtime<AppState>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(1.0);
}

fn focused(rt: &Runtime<AppState>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.key.as_deref() == Some(key) && element.focused)
}

fn activate(rt: &mut Runtime<AppState>, key: &str) {
    for _ in 0..120 {
        if focused(rt, key) {
            press(rt, Key::Enter);
            return;
        }
        press(rt, Key::Tab);
    }
    panic!("Tab could not focus {key}");
}

fn open_history(rt: &mut Runtime<AppState>) {
    click(rt, "ai-tab-workflows");
    click(rt, "ai-workflow-history-tab");
    assert!(rt.find("workflow-history-tab-item-compact-run").is_some());
}

#[test]
fn compact_history_shows_clear_only_on_a_configured_live_route_with_clear_authority() {
    let (rt, history) = runtime(true, false);
    assert!(rt.find("ai-tab-workflows").is_none());
    assert_eq!(history.borrow().attempts, 0);

    let (mut rt, history) = runtime(false, true);
    open_history(&mut rt);
    assert!(rt.find("workflow-history-tab-clear").is_none());
    assert_eq!(history.borrow().attempts, 0);
}

#[test]
fn compact_history_cancel_error_and_success_keep_the_right_focus_and_scope() {
    let (mut rt, history) = runtime(true, true);
    open_history(&mut rt);
    activate(&mut rt, "workflow-history-tab-clear");
    assert!(rt.find("workflow-confirm-dialog").is_some());

    press(&mut rt, Key::Escape);
    assert!(focused(&rt, "workflow-history-tab-clear"));
    assert_eq!(history.borrow().attempts, 0);

    history.borrow_mut().fail = true;
    activate(&mut rt, "workflow-history-tab-clear");
    activate(&mut rt, "workflow-confirm-dialog-confirm");
    assert_eq!(history.borrow().attempts, 1);
    assert!(rt.find("ai-workflow-history-error").is_some());
    assert!(rt.find("workflow-history-tab-item-compact-run").is_some());

    history.borrow_mut().fail = false;
    activate(&mut rt, "workflow-history-tab-clear");
    activate(&mut rt, "workflow-confirm-dialog-confirm");
    assert_eq!(history.borrow().attempts, 2);
    assert!(history.borrow().cleared);
    assert!(rt.find("workflow-history-tab-clear").is_none());
    assert!(focused(&rt, "ai-workflow-history-tab"));
}

#[test]
fn compact_history_confirmation_expires_if_the_connection_changes() {
    let (mut rt, history) = runtime(true, true);
    open_history(&mut rt);
    activate(&mut rt, "workflow-history-tab-clear");
    assert!(rt.find("workflow-confirm-dialog").is_some());

    rt.state.desktop_connection = Some("other-connection".into());
    rt.state.answer_workflow_confirm(true);
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(history.borrow().attempts, 0);
    assert!(rt.find("workflow-confirm-dialog").is_none());
}

#[test]
fn compact_workflow_delete_reuses_confirmation_and_mutates_only_the_reviewed_saved_id() {
    let (mut rt, history) = runtime(true, true);
    click(&mut rt, "ai-tab-workflows");
    click(&mut rt, "ai-workflow-list-tab");
    let target = "ai-workflow-delete-target";
    let neighbor = "ai-workflow-delete-neighbor";
    activate(&mut rt, target);
    assert!(rt.find("workflow-confirm-dialog").is_some());
    press(&mut rt, Key::Escape);
    assert!(focused(&rt, target));
    assert!(history.borrow().workflow_delete_attempts.is_empty());

    activate(&mut rt, target);
    history.borrow_mut().workflow_renamed = true;
    activate(&mut rt, "workflow-confirm-dialog-confirm");
    assert!(rt.find("ai-workflow-history-error").is_some());
    assert!(history.borrow().workflow_delete_attempts.is_empty());

    history.borrow_mut().workflow_renamed = false;
    history.borrow_mut().fail = true;
    activate(&mut rt, target);
    activate(&mut rt, "workflow-confirm-dialog-confirm");
    assert!(rt.find(target).is_some());
    assert!(rt.find("ai-workflow-history-error").is_some());

    history.borrow_mut().fail = false;
    activate(&mut rt, target);
    activate(&mut rt, "workflow-confirm-dialog-confirm");
    assert_eq!(
        history.borrow().workflow_delete_attempts,
        ["target", "target"]
    );
    assert!(rt.find(target).is_none());
    assert!(rt.find(neighbor).is_some());
    assert_eq!(history.borrow().attempts, 0);
}
