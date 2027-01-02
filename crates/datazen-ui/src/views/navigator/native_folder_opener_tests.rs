use super::*;
use datazen_ui_api::{ColumnFilter, ColumnSort, DesktopAdapter, TablePage};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use std::cell::Cell;

#[derive(Default)]
struct Calls {
    opens: Cell<u8>,
    cancels: Cell<u8>,
    submits: Cell<u8>,
    delete_confirms: Cell<u8>,
}

struct Fixture(Rc<Calls>, NativeFolderIntent);
datazen_ui_api::default_desktop_ports!(Fixture);

impl datazen_ui_api::ports::ConnectionPort for Fixture {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }

    fn native_connection_folders(&self) -> Option<&dyn NativeConnectionFolders> {
        Some(self)
    }
}

impl datazen_ui_api::ports::TablePort for Fixture {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err("not used".into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err("not used".into())
    }
}

impl DesktopAdapter for Fixture {}
impl NativeConnectionFolders for Fixture {
    fn snapshot(&self) -> Result<NativeFolderView, NativeFolderError> {
        let names = match &self.1 {
            NativeFolderIntent::Delete { name } => vec![name.clone()],
            _ => Vec::new(),
        };
        Ok(NativeFolderView {
            deletable_names: names.clone(),
            names,
            memberships: Vec::new(),
            navigator: None,
        })
    }
    fn begin(&self, intent: NativeFolderIntent) -> Result<NativeFolderDraft, NativeFolderError> {
        assert_eq!(intent, self.1);
        self.0.opens.set(self.0.opens.get() + 1);
        Ok(NativeFolderDraft {
            token: format!("draft-{}", self.0.opens.get()),
            view: self.snapshot()?,
        })
    }
    fn cancel(&self, token: &str) {
        assert_eq!(token, format!("draft-{}", self.0.opens.get()));
        self.0.cancels.set(self.0.cancels.get() + 1);
    }
    fn confirm_delete(&self, _: &str) -> Result<NativeFolderOutcome, NativeFolderError> {
        self.0.delete_confirms.set(self.0.delete_confirms.get() + 1);
        Err(NativeFolderError::Unavailable)
    }
    fn submit(&self, _: &str, _: &str) -> Result<NativeFolderOutcome, NativeFolderError> {
        self.0.submits.set(self.0.submits.get() + 1);
        Err(NativeFolderError::Unavailable)
    }
}

fn settle(rt: &mut Runtime<AppState>) {
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
}

fn key(rt: &mut Runtime<AppState>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn real_new_group_toolbar_pointer_enter_space_and_dismiss_restore_focus() {
    let calls = Rc::new(Calls::default());
    let mut state = AppState::default();
    state.active = Section::Connections;
    state.desktop = Box::new(Fixture(calls.clone(), NativeFolderIntent::Create));
    refresh(&mut state);
    let mut rt = Runtime::new(
        state,
        crate::app::view,
        (1440.0, 900.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    settle(&mut rt);

    const OPENER: &str = "navigator-new-group";
    const DIALOG: &str = "navigator-new-group-dialog";
    const FIELD: &str = "navigator-new-group-dialog-input";
    for attempt in 0..3 {
        match attempt {
            0 => click(&mut rt, OPENER),
            1 => key(&mut rt, Key::Enter),
            _ => key(&mut rt, Key::Text(" ".into())),
        }
        assert_eq!(
            calls.opens.get(),
            attempt + 1,
            "one actual folder draft per activation"
        );
        let items = rt.elements();
        let shell = items
            .iter()
            .find(|n| n.key.as_deref() == Some(FIELD) && !n.exiting)
            .expect("live folder dialog field");
        assert!(items
            .iter()
            .any(|n| n.path == format!("{}/value/input", shell.path)
                && n.focusable
                && n.focused
                && !n.exiting));
        rt.paste("uncommitted");
        settle(&mut rt);
        assert_eq!(
            rt.state.connection.native_folders.vm.new_group_name.text,
            "uncommitted"
        );
        if attempt == 1 {
            click(&mut rt, "navigator-new-group-dialog-cancel");
        } else {
            key(&mut rt, Key::Escape);
        }
        let items = rt.elements();
        assert!(!items
            .iter()
            .any(|n| n.key.as_deref() == Some(DIALOG) && !n.exiting));
        assert!(
            items.iter().any(|n| n.key.as_deref() == Some(OPENER)
                && n.focusable
                && n.focused
                && !n.exiting),
            "real toolbar opener must regain focus"
        );
        assert_eq!(calls.cancels.get(), attempt + 1);
        assert_eq!(calls.submits.get(), 0);
    }
}

#[test]
fn actual_owned_delete_review_mounts_and_cancels_without_confirming() {
    let calls = Rc::new(Calls::default());
    let intent = NativeFolderIntent::Delete {
        name: "Reviewed folder".into(),
    };
    let mut state = AppState::default();
    state.active = Section::Connections;
    state.desktop = Box::new(Fixture(calls.clone(), intent.clone()));
    refresh(&mut state);
    begin(&mut state, intent, false);
    assert_eq!(calls.opens.get(), 1);
    let mut rt = Runtime::new(
        state,
        crate::app::view,
        (960.0, 640.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    settle(&mut rt);
    assert!(rt
        .elements()
        .iter()
        .any(|node| node.key.as_deref() == Some(DELETE_DIALOG) && !node.exiting));
    assert!(rt.find("confirm-dialog-ok").is_some());
    assert!(rt.find("confirm-dialog-cancel").is_some());
    assert_eq!(calls.delete_confirms.get(), 0);
    click(&mut rt, "confirm-dialog-cancel");
    assert!(!rt
        .elements()
        .iter()
        .any(|node| node.key.as_deref() == Some(DELETE_DIALOG) && !node.exiting));
    assert_eq!(calls.cancels.get(), 1);
    assert_eq!(calls.delete_confirms.get(), 0);
    assert_eq!(calls.submits.get(), 0);
    assert!(rt
        .state
        .connection.native_folders
        .view
        .as_ref()
        .unwrap()
        .names
        .iter()
        .any(|name| name == "Reviewed folder"));
}

#[test]
fn folder_partition_borrows_profiles_and_preserves_duplicates_and_unknown_memberships() {
    let mut state = AppState::default();
    let profiles: Vec<_> = ["a", "b", "a", "c", "d"].iter().enumerate().map(|(i, id)| {
        ConnectionProfile {
            id: (*id).into(),
            name: format!("profile {i}"),
            engine: "sqlite".into(),
            host: Some(format!("private-fixture-{i}")),
        }
    }).collect();
    let (groups, ungrouped) = group_rows(&state, &profiles);
    assert!(groups.is_empty());
    assert_eq!(ungrouped, profiles.iter().collect::<Vec<_>>());
    assert!(std::ptr::eq(ungrouped[2], &profiles[2]));

    state.connection.native_folders.view = Some(NativeFolderView {
        names: vec!["second".into(), "first".into(), "second".into(), "".into(), "empty".into()],
        deletable_names: vec![],
        memberships: vec![
            ("a".into(), "second".into()),
            ("b".into(), "second".into()),
            ("b".into(), "first".into()),
            ("c".into(), "missing".into()),
            ("d".into(), "".into()),
        ],
        navigator: None,
    });
    let (groups, ungrouped) = group_rows(&state, &profiles);
    assert_eq!(groups.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(),
        ["second", "first", "empty"]);
    assert_eq!(groups[0].1, vec![&profiles[0], &profiles[2]]);
    assert!(std::ptr::eq(groups[0].1[1], &profiles[2]));
    assert_eq!(groups[1].1, vec![&profiles[1]]);
    assert!(groups[2].1.is_empty());
    assert_eq!(ungrouped, vec![&profiles[3], &profiles[4]]);
}
