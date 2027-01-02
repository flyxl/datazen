use super::*;
use crate::ui::button::KeyedButton;
use datazen_ui_api::{ColumnFilter, ColumnSort, ConnectionProfile, TablePage};
use rune::{Cx, Env, Runtime};
use std::cell::RefCell;

const ORIGIN: &str = "test-sql-file-open";
const CONFIRM: &str = "workspace-sql-file-confirm";

fn selected() -> WorkspaceSqlFileTarget {
    WorkspaceSqlFileTarget {
        connection_id: "fixture-connection".into(),
        profile_revision: 17,
        database: "fixture-db".into(),
        attachment: "fixture-owner-attachment".into(),
    }
}

#[derive(Default)]
struct Observed {
    target: Option<WorkspaceSqlFileTarget>,
    opened: Vec<(WorkspaceSqlFileTarget, String)>,
}

struct Port(Rc<RefCell<Observed>>);
datazen_ui_api::default_desktop_ports!(Port, except SqlWorkspacePort);

impl datazen_ui_api::ports::ConnectionPort for Port {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        panic!("SQL-file review fixture must not list connections")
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
        panic!("SQL-file review fixture must not read table rows")
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("SQL-file review fixture must not write table cells")
    }
}

impl datazen_ui_api::ports::SqlWorkspacePort for Port {
    fn workspace_sql_file_target(&self, database: &str) -> Option<WorkspaceSqlFileTarget> {
        self.0
            .borrow()
            .target
            .as_ref()
            .filter(|target| target.database == database)
            .cloned()
    }

    fn open_workspace_sql_file_port(
        &self,
        target: &WorkspaceSqlFileTarget,
        connection_name: &str,
    ) -> Result<(Box<dyn DesktopAdapter>, BackupWindowSession), String> {
        self.0
            .borrow_mut()
            .opened
            .push((target.clone(), connection_name.to_owned()));
        Err("fixture port refused before file selection".into())
    }
}

impl DesktopAdapter for Port {}

fn view(state: &AppState, _: &mut Cx<AppState>) -> El {
    let mut layer = Vec::new();
    mount(state, false, &mut layer);
    let trigger = rune_kit::Button::new("Open SQL file review")
        .on_press(|state: &mut AppState, tx: &mut Tx| {
            open(state, tx, &selected(), "Fixture".into(), ORIGIN.into());
        })
        .build_keyed(crate::ui::kit::kit(false), ORIGIN);
    rune_kit::root(rune::col().w_full().h_full().child(trigger), layer)
}

fn runtime(target: Option<WorkspaceSqlFileTarget>) -> (Runtime<AppState>, Rc<RefCell<Observed>>) {
    let observed = Rc::new(RefCell::new(Observed {
        target,
        ..Default::default()
    }));
    let mut state = AppState::default();
    state.active = Section::Workspace;
    state.connection.desktop_connection = Some(selected().connection_id);
    state.desktop = Box::new(Port(observed.clone()));
    let mut rt = Runtime::new(state, view, (960.0, 640.0), Env::new(false, 1.0));
    rt.poll = Some(|state, _, tx| poll(state, tx));
    rt.frame(0.0);
    (rt, observed)
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    rt.click(key);
    rt.settle_all();
    rt.frame(0.0);
}

fn focused(rt: &Runtime<AppState>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.focused && e.key.as_deref() == Some(key))
}

#[test]
fn mounted_review_decline_then_explicit_confirmation_uses_exact_target_once() {
    let (mut rt, observed) = runtime(Some(selected()));
    click(&mut rt, ORIGIN);
    assert!(rt.find(crate::views::execute_sql_file_dialog::DIALOG_KEY).is_some());
    click(&mut rt, EXECUTE_KEY);
    assert!(rt.find(CONFIRM).is_some());
    assert!(observed.borrow().opened.is_empty());
    click(&mut rt, "confirm-dialog-cancel");
    assert!(rt.find(CONFIRM).is_none());
    assert!(rt.find(crate::views::execute_sql_file_dialog::STATUS_KEY).is_none());
    assert!(focused(&rt, EXECUTE_KEY));
    assert!(observed.borrow().opened.is_empty(), "decline never opens the Host port");

    click(&mut rt, EXECUTE_KEY);
    click(&mut rt, "confirm-dialog-ok");
    assert_eq!(
        observed.borrow().opened.as_slice(),
        &[(selected(), "Fixture".to_owned())],
        "only an explicit current confirmation opens the exact typed target"
    );
    let run = rt.state.query.workspace_sql_file.as_ref().unwrap();
    assert!(matches!(run.phase, Phase::Ready));
    assert!(!run.vm.state.running);
    assert_eq!(
        run.vm.state.status_kind,
        crate::views::execute_sql_file_dialog::SqlFileStatusKind::Error
    );
    assert_eq!(run.vm.state.status_message, "fixture port refused before file selection");
    assert!(focused(&rt, EXECUTE_KEY));
    click(&mut rt, "content-view-sql-file-dialog-cancel");
    assert!(rt.state.query.workspace_sql_file.is_none());
}

#[test]
fn mounted_stale_review_cannot_open_replacement_profile_or_attachment() {
    for replacement in [
        WorkspaceSqlFileTarget { profile_revision: 18, ..selected() },
        WorkspaceSqlFileTarget { attachment: "replacement-owner".into(), ..selected() },
    ] {
        let (mut rt, observed) = runtime(Some(selected()));
        click(&mut rt, ORIGIN);
        click(&mut rt, EXECUTE_KEY);
        assert!(rt.find(CONFIRM).is_some());
        let (x, y) = rt.find("confirm-dialog-ok").expect("actual confirmation control");
        observed.borrow_mut().target = Some(replacement);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(0.0);
        assert!(observed.borrow().opened.is_empty(), "stale confirmation cannot open a port");
        assert!(rt.state.query.workspace_sql_file.is_none());
        assert!(rt.find(CONFIRM).is_none());
        assert!(focused(&rt, ORIGIN));
    }
}

#[test]
fn absent_or_foreign_host_target_never_mounts_sql_file_review() {
    for target in [
        None,
        Some(WorkspaceSqlFileTarget { connection_id: "foreign".into(), ..selected() }),
        Some(WorkspaceSqlFileTarget { database: "other-db".into(), ..selected() }),
    ] {
        let (mut rt, observed) = runtime(target);
        click(&mut rt, ORIGIN);
        assert!(rt.state.query.workspace_sql_file.is_none());
        assert!(rt.find(crate::views::execute_sql_file_dialog::DIALOG_KEY).is_none());
        assert!(observed.borrow().opened.is_empty());
    }
}
