use datazen_ui::test_support::*;
use std::{cell::Cell, rc::Rc};

struct Port {
    attempts: Rc<Cell<usize>>,
    revokes: Rc<Cell<usize>>,
}
impl DesktopAdapter for Port {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        panic!("Rename must not refresh via a credential-capable list")
    }
    fn read_table_page(&mut self, _: &str, _: u32, _: u32, _: Option<&ColumnSort>,
                       _: Option<&ColumnFilter>) -> Result<TablePage, String> {
        panic!("Rename must not connect")
    }
    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("Rename must not write database data")
    }
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        assert!(!matches!(job, AdapterJob::OpenConnection { .. }),
                "clicking nested Rename must not dispatch the parent card connection job");
        false
    }
    fn supports_connection_rename(&self) -> bool { true }
    fn begin_saved_connection_rename(&mut self, id: &str) -> Result<(String, String), String> {
        assert_eq!(id, "rename-fixture");
        Ok(("Before".into(), "current-review".into()))
    }
    fn cancel_saved_connection_rename(&mut self, id: &str, token: &str) {
        assert_eq!((id, token), ("rename-fixture", "current-review"));
        self.revokes.set(self.revokes.get() + 1);
    }
    fn rename_saved_connection(&mut self, id: &str, token: &str, name: &str) -> Result<(), String> {
        assert_eq!((id, token, name), ("rename-fixture", "current-review", "Before"));
        self.attempts.set(self.attempts.get() + 1);
        Err("Synthetic stale review".into())
    }
    fn save_connection(&mut self, _: &ConnectionDraft) -> Result<(), String> {
        panic!("Rename must not call create")
    }
}

#[test]
fn mounted_rename_cancel_never_saves_and_failure_keeps_dialog() {
    fn click(rt: &mut Runtime<AppState>, key: &str) {
        rt.settle_all();
        rt.frame(0.0);
        let (x, y) = rt.find(key).expect(key);
        rt.pointer_move(x, y);
        rt.frame(0.0);
        let (x, y) = rt.find(key).expect(key);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
    }

    let mut rt = runtime();
    let attempts = Rc::new(Cell::new(0));
    let revokes = Rc::new(Cell::new(0));
    rt.state.desktop = Box::new(Port { attempts: Rc::clone(&attempts), revokes: Rc::clone(&revokes) });
    rt.state.desktop_connections = Some(vec![ConnectionProfile {
        id: "rename-fixture".into(), name: "Before".into(),
        engine: "sqlite".into(), host: None,
    }]);
    rt.frame(0.0);
    click(&mut rt, "connection-rename-rename-fixture");
    assert!(rt.find("connection-rename-dialog").is_some());
    assert!(!rt.state.connection_dialog_open);
    click(&mut rt, "connection-rename-cancel");
    assert!(rt.find("connection-rename-dialog").is_none());
    assert_eq!(attempts.get(), 0);
    assert_eq!(revokes.get(), 1);

    click(&mut rt, "connection-rename-rename-fixture");
    click(&mut rt, "connection-rename-save");
    assert_eq!(attempts.get(), 1);
    assert!(rt.find("connection-rename-error").is_some());
    assert!(rt.find("connection-rename-dialog").is_some());
    assert_eq!(rt.state.desktop_connections.as_ref().unwrap()[0].name, "Before");
    click(&mut rt, "connection-rename-cancel");
    assert_eq!(attempts.get(), 1);
    assert_eq!(revokes.get(), 2);
}

#[test]
fn nested_rename_click_does_not_connect_and_escape_revokes_exact_review() {
    let mut rt = runtime();
    let attempts = Rc::new(Cell::new(0));
    let revokes = Rc::new(Cell::new(0));
    rt.state.desktop = Box::new(Port {
        attempts: Rc::clone(&attempts),
        revokes: Rc::clone(&revokes),
    });
    rt.state.desktop_connections = Some(vec![ConnectionProfile {
        id: "rename-fixture".into(),
        name: "Before".into(),
        engine: "sqlite".into(),
        host: None,
    }]);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    assert!(!rt.state.session_open());
    assert!(rt.find("connection-rename-fixture").is_some(), "real parent connection card");
    let button = "connection-rename-rename-fixture";
    let (x, y) = rt.find(button).expect("real nested Rename button");
    rt.pointer_move(x, y);
    rt.frame(0.0);
    let (x, y) = rt.find(button).expect("Rename after hover");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.find("connection-rename-dialog").is_some());
    assert_eq!(rt.state.active, Section::Connections);
    assert!(!rt.state.session_open());

    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.find("connection-rename-dialog").is_none());
    assert_eq!(attempts.get(), 0);
    assert_eq!(revokes.get(), 1, "the adapter asserts the exact ID and review");
    assert_eq!(rt.state.active, Section::Connections);
    assert!(!rt.state.session_open());
}

#[test]
fn rename_revoke_on_delayed_connect_or_owner_navigation_never_saves() {
    fn click(rt: &mut Runtime<AppState>, key: &str) {
        rt.settle_all();
        rt.frame(0.0);
        let (x, y) = rt.find(key).expect(key);
        rt.pointer_move(x, y);
        rt.frame(0.0);
        let (x, y) = rt.find(key).expect(key);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
    }
    let mut rt = runtime();
    let attempts = Rc::new(Cell::new(0));
    let revokes = Rc::new(Cell::new(0));
    rt.state.desktop = Box::new(Port {
        attempts: Rc::clone(&attempts),
        revokes: Rc::clone(&revokes),
    });
    rt.state.desktop_connections = Some(vec![ConnectionProfile {
        id: "rename-fixture".into(), name: "Before".into(),
        engine: "sqlite".into(), host: None,
    }]);
    let trigger = "connection-rename-rename-fixture";
    // Model the pending window before an OpenConnection reply assigns a session.
    rt.state.connect_loading = Some(1);
    rt.frame(0.0);
    assert!(!rt.state.session_open());
    assert!(rt.find(trigger).is_none());
    rt.state.connect_loading = None;
    rt.invalidate();
    click(&mut rt, trigger);
    assert!(rt.find("connection-rename-dialog").is_some());
    rt.state.connect_loading = Some(2);
    click(&mut rt, "connection-rename-save");
    assert!(rt.find("connection-rename-dialog").is_none());
    assert_eq!(revokes.get(), 1);

    rt.state.connect_loading = None;
    rt.invalidate();
    click(&mut rt, trigger);
    // Actual app transition used by the Settings route, not a field overwrite.
    rt.state.open_settings(None);
    rt.invalidate();
    rt.frame(0.0);
    assert_eq!(rt.state.active, Section::Settings);
    assert!(!rt.state.session_open());
    assert!(rt.find("connection-rename-dialog").is_none());
    assert_eq!(revokes.get(), 2);
    assert_eq!(attempts.get(), 0);
}
