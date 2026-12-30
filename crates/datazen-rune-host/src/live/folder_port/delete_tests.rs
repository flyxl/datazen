use super::*;
use crate::store::test_support::sqlite_config;
use datazen_ui_api::ports::ConnectionPort;
use datazen_ui_api::DesktopAdapter;
use serde_json::{json, Value};
use std::fs;

fn member(id: &str, group: &str) -> Value {
    let mut profile = serde_json::to_value(sqlite_config(id, None)).unwrap();
    profile["group"] = json!(group);
    profile
}

fn write(path: &std::path::Path, value: &Value) -> Vec<u8> {
    let bytes = serde_json::to_vec(value).unwrap();
    fs::write(path, &bytes).unwrap();
    bytes
}

fn review(
    port: &dyn NativeConnectionFolders,
    name: &str,
) -> Result<NativeFolderDraft, NativeFolderError> {
    port.begin(NativeFolderIntent::Delete { name: name.into() })
}

#[test]
fn delete_group_confirmation_only_ungroups_reviewed_members_and_persists() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("connections.json");
    let mut profile = member("member-1", "Team");
    profile["password"] = json!("synthetic-ciphertext");
    profile["passwordFormat"] = json!("synthetic-future-format");
    profile["future"] = json!({"nested": [1, 2]});
    profile["options"] = json!({"future": true});
    profile["pinned"] = json!(true);
    let mut document = json!({
        "groups": ["Team", "team", "Empty"],
        "connections": [profile, member("member-2", "Team"), member("decoy", "team")],
        "future": {"reserved": true},
    });
    let before = write(&path, &document);
    let repository = Arc::new(FileConnectionRepository::open(&path).unwrap());
    let adapter = crate::LiveAdapter::with_file_repository(repository, dir.path());
    let port = adapter.native_connection_folders().unwrap();

    let cancelled = review(port, "Team").unwrap();
    assert_eq!(fs::read(&path).unwrap(), before);
    port.cancel(&cancelled.token);
    assert_eq!(
        port.confirm_delete(&cancelled.token).unwrap(),
        NativeFolderOutcome::Stale
    );
    assert_eq!(fs::read(&path).unwrap(), before);

    let confirmed = review(port, "Team").unwrap();
    assert_eq!(
        port.submit(&confirmed.token, "team").unwrap(),
        NativeFolderOutcome::Stale
    );
    assert_eq!(
        port.confirm_delete(&confirmed.token).unwrap(),
        NativeFolderOutcome::Applied
    );
    assert_eq!(
        port.confirm_delete(&confirmed.token).unwrap(),
        NativeFolderOutcome::Stale
    );
    document["groups"] = json!(["team", "Empty"]);
    for index in 0..=1 {
        document["connections"][index]
            .as_object_mut()
            .unwrap()
            .remove("group");
    }
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap(),
        document
    );

    let restarted = Arc::new(FileConnectionRepository::open(&path).unwrap());
    let reopened = FileFolderPort::new(restarted);
    assert_eq!(
        reopened.snapshot().unwrap().memberships,
        vec![(String::from("decoy"), String::from("team"))]
    );
    let empty = review(&reopened, "Empty").unwrap();
    assert_eq!(
        reopened.confirm_delete(&empty.token).unwrap(),
        NativeFolderOutcome::Applied
    );
    assert_eq!(reopened.snapshot().unwrap().names, ["team"]);
}

#[test]
fn delete_group_rejects_ambiguous_targets_late_members_and_unavailable_store() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("connections.json");
    let mut document = json!({
        "groups": ["Target", "Duplicate", "Duplicate", "Ambiguous", "__recent__", "__pinned__", "", " "],
        "connections": [member("duplicate", "Ambiguous"), member("duplicate", "Implicit")],
    });
    let before = write(&path, &document);
    let repo = Arc::new(FileConnectionRepository::open(&path).unwrap());
    let port = FileFolderPort::new(repo);
    assert_eq!(port.snapshot().unwrap().deletable_names, ["Target"]);
    for name in [
        "Duplicate",
        "Ambiguous",
        "Implicit",
        "__recent__",
        "__pinned__",
        "",
        " ",
        "Absent",
    ] {
        assert_eq!(
            review(&port, name),
            Err(NativeFolderError::MissingSource),
            "{name:?}"
        );
    }
    assert_eq!(fs::read(&path).unwrap(), before);

    let open = review(&port, "Target").unwrap();
    document["connections"]
        .as_array_mut()
        .unwrap()
        .push(member("new", "Target"));
    let changed = write(&path, &document);
    assert_eq!(
        port.confirm_delete(&open.token).unwrap(),
        NativeFolderOutcome::Stale
    );
    assert_eq!(fs::read(&path).unwrap(), changed);

    let open = review(&port, "Target").unwrap();
    let invalid_store = b"malformed synthetic fixture";
    fs::write(&path, invalid_store).unwrap();
    assert_eq!(
        port.confirm_delete(&open.token),
        Err(NativeFolderError::Unavailable)
    );
    assert_eq!(fs::read(&path).unwrap().as_slice(), invalid_store);
    assert_eq!(review(&port, "Target"), Err(NativeFolderError::Unavailable));
    assert_eq!(write(&path, &document), changed);

    let open = review(&port, "Target").unwrap();
    let sidecar = path.with_added_extension("lock");
    fs::remove_file(&sidecar).unwrap();
    fs::create_dir(&sidecar).unwrap();
    assert_eq!(
        port.confirm_delete(&open.token),
        Err(NativeFolderError::Unavailable)
    );
    assert_eq!(fs::read(&path).unwrap(), changed);
    fs::remove_dir(&sidecar).unwrap();
    assert_eq!(
        port.confirm_delete(&open.token).unwrap(),
        NativeFolderOutcome::Stale
    );
}

#[test]
fn mounted_delete_group_cancel_and_confirm_restore_focus_without_removing_profiles() {
    use datazen_ui::{AppState, Section};
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    const GROUP: &str = "nav-folder-5465616d";
    const IMPLICIT: &str = "nav-folder-496d706c69636974";
    const DELETE_AREA: &str = "navigator-delete-group-dialog";
    const DELETE_ITEM: &str = "navigator-folder-context-item3";
    const CANCEL: &str = "confirm-dialog-cancel";
    const CONFIRM: &str = "confirm-dialog-ok";

    fn render(runtime: &mut Runtime<AppState>) {
        for _ in 0..20 {
            runtime.frame(1.0 / 60.0);
        }
        runtime.settle_all();
    }
    fn focus(runtime: &Runtime<AppState>, expected: &str) -> bool {
        runtime
            .elements()
            .iter()
            .any(|el| el.key.as_deref() == Some(expected) && el.focused && !el.exiting)
    }
    fn key(runtime: &mut Runtime<AppState>, key: Key) {
        runtime.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        render(runtime);
    }
    fn pointer(runtime: &mut Runtime<AppState>, key: &str, secondary: bool) {
        let (x, y) = runtime.find(key).unwrap_or_else(|| panic!("missing {key}"));
        if secondary {
            runtime.secondary_down(x, y);
            runtime.secondary_up(x, y);
        } else {
            runtime.pointer_down(x, y);
            runtime.pointer_up(x, y);
        }
        render(runtime);
    }

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("connections.json");
    let document = json!({
        "groups": ["Team"],
        "connections": [member("member-1", "Team"), member("decoy", "Implicit")],
    });
    let before = write(&path, &document);
    let repository = Arc::new(FileConnectionRepository::open(&path).unwrap());
    let mut state = AppState::default();
    state.active = Section::Connections;
    state.desktop = Box::new(crate::LiveAdapter::with_file_repository(
        repository,
        dir.path(),
    ));
    state.sync_desktop_connections();
    let mut runtime = Runtime::new(
        state,
        datazen_ui::view,
        (960.0, 640.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    render(&mut runtime);

    pointer(&mut runtime, IMPLICIT, true);
    pointer(&mut runtime, DELETE_ITEM, false);
    assert!(runtime.find(DELETE_AREA).is_none());
    assert_eq!(fs::read(&path).unwrap(), before);
    key(&mut runtime, Key::Escape);

    for dismiss_with_escape in [false, true] {
        pointer(&mut runtime, GROUP, true);
        pointer(&mut runtime, DELETE_ITEM, false);
        assert!(runtime.find(DELETE_AREA).is_some());
        assert_eq!(fs::read(&path).unwrap(), before);
        if dismiss_with_escape {
            key(&mut runtime, Key::Escape);
        } else {
            pointer(&mut runtime, CANCEL, false);
        }
        assert!(runtime.find(DELETE_AREA).is_none());
        assert!(
            focus(&runtime, GROUP),
            "dismiss restores the originating group"
        );
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    let lock = path.with_added_extension("lock");
    fs::create_dir(&lock).unwrap();
    pointer(&mut runtime, GROUP, true);
    pointer(&mut runtime, DELETE_ITEM, false);
    pointer(&mut runtime, CONFIRM, false);
    assert!(runtime
        .find("navigator-delete-group-dialog-description")
        .is_some());
    assert_eq!(fs::read(&path).unwrap(), before);
    key(&mut runtime, Key::Escape);
    assert!(focus(&runtime, GROUP));
    fs::remove_dir(lock).unwrap();

    key(&mut runtime, Key::ContextMenu);
    assert!(runtime.find(DELETE_ITEM).is_some());
    for _ in 0..3 {
        if focus(&runtime, DELETE_ITEM) {
            break;
        }
        key(&mut runtime, Key::Down);
    }
    assert!(focus(&runtime, DELETE_ITEM));
    key(&mut runtime, Key::Enter);
    assert!(runtime.find(DELETE_AREA).is_some());
    assert_eq!(fs::read(&path).unwrap(), before);
    for _ in 0..3 {
        if focus(&runtime, CONFIRM) {
            break;
        }
        key(&mut runtime, Key::Tab);
    }
    assert!(focus(&runtime, CONFIRM));
    key(&mut runtime, Key::Enter);
    assert!(runtime.find(DELETE_AREA).is_none());
    assert!(runtime.find(GROUP).is_none());
    assert!(runtime.find("nav-conn-member-1").is_some());
    assert!(runtime.find("nav-conn-decoy").is_some());
    assert!(focus(&runtime, "nav-group-all"));
    let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["groups"], json!([]));
    assert_eq!(saved["connections"][0].get("group"), None);
    assert_eq!(saved["connections"][1], document["connections"][1]);
}
