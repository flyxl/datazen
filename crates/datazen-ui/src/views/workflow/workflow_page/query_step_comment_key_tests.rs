use crate::state_def::AppState;
use crate::views::workflow_form::WorkflowStepDraft;
use rune::{Env, Ime, Key, KeyEvent, Mods, Runtime};

fn click_inner(rt: &mut Runtime<AppState>, key: &str) {
    rt.settle_all();
    rt.frame(0.0);
    let nodes = rt.elements();
    let frame = nodes
        .iter()
        .find(|node| node.key.as_deref() == Some(key) && !node.exiting)
        .expect("actual mounted workflow field");
    let prefix = format!("{}/", frame.path);
    let input = nodes
        .iter()
        .find(|node| {
            node.path.starts_with(&prefix)
                && node.key.as_deref() == Some("input")
                && node.focusable
                && !node.inert
                && !node.exiting
        })
        .expect("the actual editable child, not the padding wrapper");
    let path = input.path.clone();
    let [x, y, w, h] = input.rect;
    rt.pointer_down(x + w * 0.5, y + h * 0.5);
    rt.pointer_up(x + w * 0.5, y + h * 0.5);
    rt.frame(0.0);
    assert!(rt
        .elements()
        .iter()
        .any(|node| node.path == path && node.focused && !node.exiting));
}

fn command(rt: &mut Runtime<AppState>, key: char) {
    rt.key(KeyEvent {
        key: Key::Command(key),
        mods: Mods {
            cmd: true,
            ctrl: !cfg!(target_os = "macos"),
            logo: cfg!(target_os = "macos"),
            ..Mods::default()
        },
    });
    rt.frame(0.0);
}

#[test]
fn mounted_visual_query_comment_keys_edit_only_the_focused_duplicate_id_and_undo() {
    let mut state = AppState::default();
    state.select(crate::Section::Workflows);
    state.open_workflow_edit_panel(None);
    let same_sql = "  SELECT '多隆';
    SELECT 2;";
    state.workflow_draft_mut().steps[0].sql = rune::TextEdit::new(same_sql);
    let mut target = WorkflowStepDraft::query("step1");
    target.sql = rune::TextEdit::new(same_sql);
    state.workflow_draft_mut().steps.push(target);

    let mut rt = Runtime::new(
        state,
        crate::view,
        (1440.0, 1400.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.on_key = Some(crate::app_key);
    click_inner(&mut rt, "workflow-form-step-1-sql-input");
    rt.update(|s, _| {
        s.workflow_draft_mut().steps[1]
            .sql
            .set_selection(same_sql.len(), 0)
    });
    rt.frame(0.0);

    rt.ime(Ime::Preedit("未提交".into(), None, Vec::new()));
    rt.frame(0.0);
    assert!(rt.state.workflow_draft().steps[1].sql.is_composing());
    command(&mut rt, '/');
    assert_eq!(rt.state.workflow_draft().steps[1].sql.text, same_sql);
    assert!(rt.state.workflow_draft().steps[1].sql.is_composing());
    rt.ime(Ime::Preedit(String::new(), None, Vec::new()));
    rt.frame(0.0);
    rt.update(|s, _| {
        s.workflow_draft_mut().steps[1]
            .sql
            .set_selection(same_sql.len(), 0)
    });
    rt.frame(0.0);

    command(&mut rt, '/');
    assert_eq!(rt.state.workflow_draft().steps[0].sql.text, same_sql);
    let edited = &rt.state.workflow_draft().steps[1].sql;
    assert_eq!(
        edited.text,
        "  -- SELECT '多隆';
  --   SELECT 2;"
    );
    assert!(
        edited.anchor > edited.focus,
        "keep the real backward selection"
    );
    assert!(!rt.state.workflow_run_is_pending());
    command(&mut rt, 'z');
    let restored = &rt.state.workflow_draft().steps[1].sql;
    assert_eq!(restored.text, same_sql);
    assert_eq!((restored.anchor, restored.focus), (same_sql.len(), 0));

    click_inner(&mut rt, "workflow-form-name");
    command(&mut rt, '/');
    assert_eq!(rt.state.workflow_draft().steps[0].sql.text, same_sql);
    assert_eq!(rt.state.workflow_draft().steps[1].sql.text, same_sql);
    assert!(!rt.state.workflow_run_is_pending());
}

#[test]
fn mounted_workflow_format_uses_configured_key_real_selection_and_drops_stale_reply() {
    use std::{cell::RefCell, collections::VecDeque, rc::Rc};

    use crate::test_support::{
        ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage,
    };
    use datazen_ui_api::native_sql_format::{
        NativeSqlFormatError, WorkflowFormatDelivery, WorkflowFormatGeneration,
        WorkflowFormatRequest,
    };

    #[derive(Default)]
    struct Wire {
        requests: Vec<WorkflowFormatRequest>,
        shortcut_unavailable: bool,
        canceled: Vec<WorkflowFormatGeneration>,
        replies: VecDeque<WorkflowFormatDelivery>,
    }

    struct Adapter(Rc<RefCell<Wire>>);
    datazen_ui_api::default_desktop_ports!(Adapter, except QueryPort, WorkflowPort);

    impl datazen_ui_api::ports::ConnectionPort for Adapter {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(Vec::new())
        }
    }

    impl datazen_ui_api::ports::QueryPort for Adapter {
        fn native_sql_format_context(
            &self,
        ) -> Option<datazen_ui_api::native_sql_format::NativeSqlFormatContext> {
            panic!("Workflow editor cannot ask for the Query formatter")
        }
    }

    impl datazen_ui_api::ports::TablePort for Adapter {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("Workflow Format does not read tables")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("Workflow Format does not write tables")
        }
    }

    impl datazen_ui_api::ports::WorkflowPort for Adapter {
        fn workflow_format_shortcut(&self) -> Option<String> {
            (!self.0.borrow().shortcut_unavailable).then(|| "Mod-Shift-j".into())
        }

        fn begin_workflow_format(
            &mut self,
            request: WorkflowFormatRequest,
        ) -> Result<(), NativeSqlFormatError> {
            self.0.borrow_mut().requests.push(request);
            Ok(())
        }

        fn poll_workflow_format(
            &mut self,
            _: WorkflowFormatGeneration,
        ) -> Option<WorkflowFormatDelivery> {
            self.0.borrow_mut().replies.pop_front()
        }

        fn cancel_workflow_format(&mut self, generation: WorkflowFormatGeneration) {
            self.0.borrow_mut().canceled.push(generation);
        }
    }

    impl DesktopAdapter for Adapter {}

    fn key(rt: &mut Runtime<AppState>, ch: char) {
        rt.key(KeyEvent {
            key: Key::Command(ch),
            mods: Mods {
                shift: true,
                cmd: true,
                ctrl: !cfg!(target_os = "macos"),
                logo: cfg!(target_os = "macos"),
                ..Mods::default()
            },
        });
        rt.frame(0.0);
    }

    let doc = "select 1;\n    select 2;\nselect 3;";
    let a = doc.find("select 2;").unwrap();
    let b = a + "select 2;".len();
    let wire = Rc::new(RefCell::new(Wire::default()));
    let mut state = AppState::default();
    state.select(crate::Section::Workflows);
    state.open_workflow_edit_panel(None);
    state.workflow_draft_mut().connection = Some("saved-default-pg".into());
    state.workflow_draft_mut().steps[0].sql = rune::TextEdit::new(doc);
    let mut target = WorkflowStepDraft::query("step1");
    target.connection = Some("saved-explicit-mysql".into());
    target.sql = rune::TextEdit::new(doc);
    state.workflow_draft_mut().steps.push(target);
    state.desktop = Box::new(Adapter(Rc::clone(&wire)));

    let mut rt = Runtime::new(
        state,
        crate::view,
        (1440.0, 1400.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.on_key = Some(crate::app_key);
    rt.poll = Some(crate::app_poll);
    click_inner(&mut rt, "workflow-form-step-1-sql-input");
    rt.update(|s, _| s.workflow_draft_mut().steps[1].sql.set_selection(b, a));
    rt.frame(0.0);
    key(&mut rt, 'f');
    assert!(
        wire.borrow().requests.is_empty(),
        "configured key replaces default"
    );
    rt.ime(Ime::Preedit("未提交".into(), None, Vec::new()));
    rt.frame(0.0);
    assert!(rt.state.workflow_draft().steps[1].sql.is_composing());
    key(&mut rt, 'j');
    assert!(
        wire.borrow().requests.is_empty(),
        "intermediate IME input must never be submitted"
    );
    rt.ime(Ime::Preedit(String::new(), None, Vec::new()));
    rt.frame(0.0);
    rt.update(|s, _| s.workflow_draft_mut().steps[1].sql.set_selection(b, a));
    rt.frame(0.0);
    key(&mut rt, 'j');
    let first = {
        let wire = wire.borrow();
        let [request] = wire.requests.as_slice() else {
            panic!("exactly one mounted keyboard request")
        };
        assert_eq!(request.saved_profile_id, "saved-explicit-mysql");
        assert_eq!(request.sql, "select 2;");
        request.generation
    };
    {
        let mut wire = wire.borrow_mut();
        // LiveHost's nonblocking shortcut read can yield None while
        // its worker holds the cached settings lock.
        wire.shortcut_unavailable = true;
        wire.replies.push_back(WorkflowFormatDelivery {
            generation: first,
            result: Ok("SELECT\n2;".into()),
        });
    }
    rt.frame(0.05);
    assert!(!wire.borrow().canceled.contains(&first));
    wire.borrow_mut().shortcut_unavailable = false;
    assert_eq!(rt.state.workflow_draft().steps[0].sql.text, doc);
    let edit = &rt.state.workflow_draft().steps[1].sql;
    assert_eq!(edit.text, "select 1;\n    SELECT\n    2;\nselect 3;");
    assert_eq!(&edit.text[edit.anchor..edit.focus], "SELECT\n    2;");
    command(&mut rt, 'z');
    let edit = &rt.state.workflow_draft().steps[1].sql;
    assert_eq!(edit.text, doc);
    assert_eq!((edit.anchor, edit.focus), (b, a));

    rt.update(|s, _| {
        s.workflow_draft_mut().steps[1].connection = None;
        s.workflow_draft_mut().steps[1].sql.set_selection(a, a);
    });
    rt.frame(0.0);
    key(&mut rt, 'j');
    let second = {
        let wire = wire.borrow();
        let request = &wire.requests[1];
        assert_eq!(request.saved_profile_id, "saved-default-pg");
        assert_eq!(request.sql, doc);
        request.generation
    };
    assert_ne!(first, second);
    // Move the actual cursor while the formatter is in flight.
    rt.update(|s, _| s.workflow_draft_mut().steps[1].sql.set_selection(0, 0));
    rt.frame(0.05);
    assert!(wire.borrow().canceled.contains(&second));
    wire.borrow_mut().replies.push_back(WorkflowFormatDelivery {
        generation: second,
        result: Ok("MUST NOT APPLY".into()),
    });
    rt.frame(0.05);
    click_inner(&mut rt, "workflow-form-name");
    key(&mut rt, 'j');
    assert_eq!(wire.borrow().requests.len(), 2);
    assert_eq!(rt.state.workflow_draft().steps[0].sql.text, doc);
    assert_eq!(rt.state.workflow_draft().steps[1].sql.text, doc);
    assert!(!rt.state.workflow_run_is_pending());

    // Park an in-flight request, then reopen immediately with exactly the
    // same row, text, profile and selection. The old mount must still fail.
    let first_panel = rt.state.workflow_active_panel.clone().unwrap();
    click_inner(&mut rt, "workflow-form-step-1-sql-input");
    rt.update(|s, _| s.workflow_draft_mut().steps[1].sql.set_selection(0, 0));
    rt.frame(0.0);
    key(&mut rt, 'j');
    let third = {
        let wire = wire.borrow();
        assert_eq!(wire.requests.len(), 3);
        assert_eq!(wire.requests[2].saved_profile_id, "saved-default-pg");
        assert_eq!(wire.requests[2].sql, doc);
        wire.requests[2].generation
    };
    rt.update(|s, _| {
        s.open_workflow_edit_panel(Some("decoy"));
        s.workflow_draft_mut().steps[0].sql = rune::TextEdit::new("SELECT 'decoy'");
        s.select_workflow_panel(&first_panel);
    });
    wire.borrow_mut().replies.push_back(WorkflowFormatDelivery {
        generation: third,
        result: Ok("MUST NOT APPLY AFTER RETURN".into()),
    });
    rt.frame(0.05);
    assert!(wire.borrow().canceled.contains(&third));
    assert_eq!(rt.state.workflow_draft().steps[1].sql.text, doc);
    rt.update(|s, _| s.open_workflow_edit_panel(Some("decoy")));
    assert_eq!(rt.state.workflow_draft().steps[0].sql.text, "SELECT 'decoy'");
}

#[test]
fn late_variable_edit_after_reopening_the_same_workflow_cannot_mutate_its_new_panel() {
    use crate::views::page_model::{WorkflowListItem, WorkflowVariableItem};
    let mut state = AppState::default();
    let mut workflow = WorkflowListItem::from_workflow(&datazen_ui_api::Workflow {
        name: "Orders".into(),
        steps: vec!["SELECT 1".into()],
    });
    workflow.variables.push(WorkflowVariableItem {
        name: "city".into(),
        var_type: "string".into(),
        description: None,
        required: true,
        default: None,
    });
    state.workflow_list = [workflow.clone()].into();
    state.select_workflow_list_item(&workflow);
    let old = state.active_workflow_panel().unwrap().id().to_owned();
    state.set_workflow_variable("city", "old".into());
    assert_eq!(state.workflow_variable("city"), Some("old"));
    state.close_workflow_panel(&old);
    state.select_workflow_list_item(&workflow);
    assert_ne!(state.active_workflow_panel().unwrap().id(), old);
    state.set_workflow_variable("city", "current".into());
    *state.edit_workflow_variable(&old, "city") = rune::TextEdit::new("late");
    assert_eq!(state.workflow_variable("city"), Some("current"));
}
