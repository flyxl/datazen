//! Injected desktop adapter: no real D-Bus, paths or file-manager activation.
use datazen_ui::{AppState, Section};
use datazen_ui_api::{
    native_ai_profiles::ContextOpenStatus as Status, ColumnFilter, ColumnSort, ConnectionProfile,
    DesktopAdapter, TablePage,
};
use rune::{Env, Runtime};
use std::{cell::RefCell, rc::Rc};

#[derive(Default)]
struct Probe {
    durable: bool,
    draft: Option<(u64, std::path::PathBuf)>,
    active: Option<(u64, std::path::PathBuf)>,
    opened: Vec<Option<std::path::PathBuf>>,
    begun: Vec<u64>,
    retired: Vec<u64>,
    reply: Option<Status>,
}
struct Host(bool, Rc<RefCell<Probe>>);
datazen_ui_api::default_desktop_ports!(Host, except AiPort);

impl datazen_ui_api::ports::AiPort for Host {
    fn supports_native_ai_profiles(&self) -> bool {
        true
    }

    fn supports_ai_context_open(&self) -> bool {
        self.0
    }

    fn supports_ai_context_session_directory(&self) -> bool {
        self.0
    }

    fn supports_ai_context_durable_directory(&self) -> bool {
        self.1.borrow().durable
    }

    fn save_ai_context_durable_directory(&mut self, owner: u64) -> bool {
        self.approve_ai_context_session_directory(owner)
    }

    fn revoke_ai_context_durable_directory(&mut self) -> bool {
        self.1.borrow_mut().active = None;
        true
    }

    fn stage_ai_context_session_directory(&mut self, id: u64, path: std::path::PathBuf) -> bool {
        self.1.borrow_mut().draft = Some((id, path));
        true
    }

    fn approve_ai_context_session_directory(&mut self, id: u64) -> bool {
        let mut p = self.1.borrow_mut();
        if p.draft.as_ref().is_none_or(|(owner, _)| *owner != id) {
            return false;
        }
        p.active = p.draft.take();
        true
    }

    fn begin_ai_context_open(&mut self, id: u64) -> Status {
        let mut p = self.1.borrow_mut();
        let path = p
            .active
            .as_ref()
            .filter(|(owner, _)| p.durable || *owner == id)
            .map(|(_, path)| path.clone());
        p.opened.push(path);
        p.begun.push(id);
        Status::Pending
    }

    fn poll_ai_context_open(&mut self, id: u64) -> Status {
        assert_eq!(self.1.borrow().begun.last(), Some(&id));
        self.1.borrow_mut().reply.take().unwrap_or(Status::Pending)
    }

    fn retire_ai_context_open(&mut self, id: u64) {
        self.1.borrow_mut().retired.push(id);
    }
}

impl datazen_ui_api::ports::ConnectionPort for Host {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::TablePort for Host {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err("unused".into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err("unused".into())
    }
}

impl DesktopAdapter for Host {}
fn mount(on: bool) -> (Runtime<AppState>, Rc<RefCell<Probe>>) {
    let probe = Rc::new(RefCell::new(Probe::default()));
    let mut state = datazen_ui::start_shared_app_state(Some(Box::new(Host(on, probe.clone()))));
    state.active = Section::Settings;
    state.set_settings_section("ai");
    let mut rt = Runtime::new(
        state,
        datazen_ui::view,
        (1440., 900.),
        Env {
            system_dark: false,
            scale: 1.,
        },
    );
    rt.poll = Some(datazen_ui::app_poll);
    rt.frame(0.);
    rt.frame(0.05);
    (rt, probe)
}
const OPEN: &str = "settings-native-ai-open-context";
fn click(rt: &mut Runtime<AppState>) {
    click_key(rt, OPEN);
}
fn click_key(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap();
    rt.pointer_down(x, y);
    rt.frame(0.02);
    rt.pointer_up(x, y);
    rt.frame(0.02);
}
#[test]
fn capability_and_mount_do_not_send_open() {
    let (rt, probe) = mount(false);
    assert!(rt.find(OPEN).is_none());
    assert!(probe.borrow().begun.is_empty());
    let (mut rt, probe) = mount(true);
    assert!(probe.borrow().begun.is_empty());
    click(&mut rt);
    click(&mut rt);
    assert_eq!(probe.borrow().begun.len(), 1);
    let old = probe.borrow().begun[0];
    rt.state.set_settings_section("general");
    rt.frame(0.05);
    assert_eq!(probe.borrow().retired.as_slice(), &[old]);
    rt.state.set_settings_section("ai");
    rt.frame(0.05);
    click(&mut rt);
    assert_ne!(probe.borrow().begun[1], old);
}
#[test]
fn desktop_outcomes_complete_and_enable_an_explicit_retry() {
    for receipt in [Status::Accepted, Status::Cancelled, Status::Refused] {
        let (mut rt, p) = mount(true);
        click(&mut rt);
        p.borrow_mut().reply = Some(receipt);
        rt.frame(0.1);
        rt.frame(0.1);
        assert!(rt.find("settings-native-ai-open-context-status").is_some());
        assert_eq!(p.borrow().begun.len(), 1);
        click(&mut rt);
        assert_eq!(p.borrow().begun.len(), 2);
    }
}

#[test]
fn folder_result_is_a_draft_and_only_explicit_approval_changes_open_target() {
    const BROWSE: &str = "settings-native-ai-browse-context";
    const USE: &str = "settings-native-ai-use-context-session";
    let (mut rt, probe) = mount(true);
    let a = std::path::PathBuf::from("/fixture/a");
    let b = std::path::PathBuf::from("/fixture/b");
    let choose = |rt: &mut Runtime<AppState>, path| {
        click_key(rt, BROWSE);
        assert_eq!(rt.file_dialog().unwrap().0, rune::FileDialogKind::Folder);
        rt.resolve_file_dialog(path).unwrap();
        rt.frame(0.05);
    };
    choose(&mut rt, Some(a.clone()));
    click_key(&mut rt, USE);
    choose(&mut rt, Some(b.clone()));
    choose(&mut rt, None);
    click(&mut rt);
    assert_eq!(probe.borrow().opened.last(), Some(&Some(a)));
    probe.borrow_mut().reply = Some(Status::Accepted);
    rt.frame(0.1);
    rt.frame(0.1);
    click_key(&mut rt, USE);
    click(&mut rt);
    assert_eq!(probe.borrow().opened.last(), Some(&Some(b)));
    rt.state.set_settings_section("general");
    rt.frame(0.05);
    rt.state.set_settings_section("ai");
    rt.frame(0.05);
    click(&mut rt);
    assert_eq!(probe.borrow().opened.last(), Some(&None));
}

#[test]
fn durable_folder_requires_explicit_save_and_forget() {
    let (mut rt, probe) = mount(true);
    probe.borrow_mut().durable = true;
    rt.frame(0.05);
    let a = std::path::PathBuf::from("/fixture/a");
    let choose = |rt: &mut Runtime<AppState>, path| {
        click_key(rt, "settings-native-ai-browse-context");
        rt.resolve_file_dialog(path).unwrap();
        rt.frame(0.05);
    };
    choose(&mut rt, Some(a.clone()));
    assert!(probe.borrow().active.is_none());
    click_key(&mut rt, "settings-native-ai-save-context-durable");
    choose(&mut rt, Some(std::path::PathBuf::from("/fixture/b")));
    choose(&mut rt, None);
    rt.state.set_settings_section("general");
    rt.frame(0.05);
    rt.state.set_settings_section("ai");
    rt.frame(0.05);
    click(&mut rt);
    assert_eq!(probe.borrow().opened.last(), Some(&Some(a)));
    probe.borrow_mut().reply = Some(Status::Accepted);
    rt.frame(0.1);
    click_key(&mut rt, "settings-native-ai-forget-context-durable");
    assert!(probe.borrow().active.is_none());
}
