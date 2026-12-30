use datazen_ui::test_support::*;
use std::{cell::Cell, rc::Rc};

struct Port {
    attempts: Rc<Cell<usize>>,
    revokes: Rc<Cell<usize>>,
}
datazen_ui_api::default_desktop_ports!(Port);

impl datazen_ui_api::ports::ConnectionPort for Port {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        panic!("Rename must not refresh via a credential-capable list")
    }

    fn supports_connection_rename(&self) -> bool {
        true
    }

    fn begin_saved_connection_rename(&mut self, id: &str) -> Result<(String, String), String> {
        assert_eq!(id, "rename-fixture");
        Ok(("Before".into(), "current-review".into()))
    }

    fn cancel_saved_connection_rename(&mut self, id: &str, token: &str) {
        assert_eq!((id, token), ("rename-fixture", "current-review"));
        self.revokes.set(self.revokes.get() + 1);
    }

    fn rename_saved_connection(&mut self, id: &str, token: &str, name: &str) -> Result<(), String> {
        assert_eq!(
            (id, token, name),
            ("rename-fixture", "current-review", "Before")
        );
        self.attempts.set(self.attempts.get() + 1);
        Err("Synthetic stale review".into())
    }

    fn save_connection(&mut self, _: &ConnectionDraft) -> Result<(), String> {
        panic!("Rename must not call create")
    }
}

impl datazen_ui_api::ports::TablePort for Port {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        panic!("Rename must not connect")
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("Rename must not write database data")
    }
}

impl DesktopAdapter for Port {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        assert!(
            !matches!(job, AdapterJob::OpenConnection { .. }),
            "selecting Rename must not dispatch the parent card connection job"
        );
        false
    }
}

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

fn open_connection_menu(rt: &mut Runtime<AppState>) {
    rt.settle_all();
    rt.frame(0.0);
    let (x, y) = rt
        .find("nav-conn-rename-fixture")
        .expect("the saved connection in the sidebar");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
}

fn open_rename(rt: &mut Runtime<AppState>) {
    open_connection_menu(rt);
    click(rt, "navigator-rename-connection");
}

#[test]
fn mounted_rename_cancel_never_saves_and_failure_keeps_dialog() {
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
    open_rename(&mut rt);
    assert!(rt.find("connection-rename-dialog").is_some());
    assert!(!rt.state.connection_dialog_open);
    click(&mut rt, "connection-rename-cancel");
    assert!(rt.find("connection-rename-dialog").is_none());
    assert_eq!(attempts.get(), 0);
    assert_eq!(revokes.get(), 1);

    open_rename(&mut rt);
    click(&mut rt, "connection-rename-save");
    assert_eq!(attempts.get(), 1);
    assert!(rt.find("connection-rename-error").is_some());
    assert!(rt.find("connection-rename-dialog").is_some());
    assert_eq!(
        rt.state.desktop_connections.as_ref().unwrap()[0].name,
        "Before"
    );
    click(&mut rt, "connection-rename-cancel");
    assert_eq!(attempts.get(), 1);
    assert_eq!(revokes.get(), 2);
}

#[test]
fn sidebar_rename_does_not_connect_and_escape_revokes_exact_review() {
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
    assert!(
        rt.find("connection-rename-fixture").is_some(),
        "saved connection card remains"
    );
    assert!(
        rt.find("connection-rename-rename-fixture").is_none(),
        "the card has no Rename button"
    );
    open_rename(&mut rt);
    assert!(rt.find("connection-rename-dialog").is_some());
    assert_eq!(rt.state.active, Section::Connections);
    assert!(!rt.state.session_open());

    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: rune::Mods::default(),
    });
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.find("connection-rename-dialog").is_none());
    assert_eq!(attempts.get(), 0);
    assert_eq!(
        revokes.get(),
        1,
        "the adapter asserts the exact ID and review"
    );
    assert_eq!(rt.state.active, Section::Connections);
    assert!(!rt.state.session_open());
}

#[test]
fn rename_revoke_on_delayed_connect_or_owner_navigation_never_saves() {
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
    // Model the pending window before an OpenConnection reply assigns a session.
    rt.state.connect_loading = Some(1);
    rt.frame(0.0);
    assert!(!rt.state.session_open());
    open_connection_menu(&mut rt);
    assert!(rt.find("navigator-rename-connection").is_none());
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: rune::Mods::default(),
    });
    rt.frame(0.0);
    rt.state.connect_loading = None;
    rt.invalidate();
    open_rename(&mut rt);
    assert!(rt.find("connection-rename-dialog").is_some());
    rt.state.connect_loading = Some(2);
    click(&mut rt, "connection-rename-save");
    assert!(rt.find("connection-rename-dialog").is_none());
    assert_eq!(revokes.get(), 1);

    rt.state.connect_loading = None;
    rt.invalidate();
    open_rename(&mut rt);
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
