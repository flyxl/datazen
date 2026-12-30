//! Real Settings row over a disposable Native profile, no renderer doubles.
#[path = "support/viewport.rs"]
mod viewport;

use std::{fs, path::Path, sync::Arc};

use datazen_rune_host::{FileConnectionRepository, LiveAdapter};
use datazen_ui::{app_poll, start_shared_app_state, view, AppState};
use rune::{Env, Runtime};
use serde_json::{json, Value};

const SWITCH: &str = "settings-editor-soft-wrap-switch";

fn press(rt: &mut Runtime<AppState>, key: &str) {
    rt.settle_all();
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("{key}: missing mounted control"));
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
}

fn settings(data: &Path) -> Runtime<AppState> {
    let repository =
        Arc::new(FileConnectionRepository::open(&data.join("connections.json")).unwrap());
    let adapter = LiveAdapter::with_data_dir(repository, data);
    let mut rt = Runtime::new(
        start_shared_app_state(Some(Box::new(adapter))),
        view,
        (1440.0, 900.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.poll = Some(app_poll);
    rt.frame(0.0);
    press(&mut rt, "rail-settings");
    press(&mut rt, "settings-nav-editor");
    assert_eq!(rt.state.settings_section(), "editor");
    viewport::reveal(&mut rt, SWITCH);
    rt
}

// This is an explicit gate for the renderer-enabled package. It must fail,
// not skip by discovering that a supposedly enabled build hid its switch.
#[test]
fn mounted_soft_wrap_switch_defaults_on_saves_off_and_restarts() {
    let profile = tempfile::tempdir().unwrap();
    let path = profile.path().join("settings.json");
    let original = br#"{"ui":{"language":"en","themeMode":"light"},"unrelated":{"revision":1}}"#;
    fs::write(&path, original).unwrap();
    let mut rt = settings(profile.path());
    let switch = rt
        .elements()
        .into_iter()
        .find(|node| node.key.as_deref() == Some(SWITCH) && !node.exiting)
        .expect("supported stock host must mount the Editor switch");
    assert_eq!(switch.role, "switch");
    assert_eq!(switch.label.as_deref(), Some("Soft Wrap"));
    assert_eq!(
        rt.state.desktop.read_native_editor_soft_wrap().unwrap(),
        Some(true)
    );
    assert_eq!(
        fs::read(&path).unwrap(),
        original,
        "mount does not seed the preference"
    );

    let newer = br#"{"ui":{"language":"en","themeMode":"light","tablePageSize":100},"unrelated":{"revision":2}}"#;
    fs::write(&path, newer).unwrap();
    let blocker = path.with_extension("json.tmp");
    fs::create_dir(&blocker).unwrap();
    press(&mut rt, SWITCH);
    assert_eq!(
        rt.state.desktop.read_native_editor_soft_wrap().unwrap(),
        Some(true)
    );
    assert_eq!(fs::read(&path).unwrap(), newer);
    assert!(rt.find("settings-error").is_some());
    fs::remove_dir(&blocker).unwrap();

    press(&mut rt, SWITCH);
    assert_eq!(
        rt.state.desktop.read_native_editor_soft_wrap().unwrap(),
        Some(false)
    );
    let expected = json!({"ui":{"language":"en","themeMode":"light","tablePageSize":100},
        "unrelated":{"revision":2},"editorSoftWrap":false});
    let saved = fs::read(&path).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&saved).unwrap(), expected);
    drop(rt);
    let reopened = settings(profile.path());
    assert!(reopened.find(SWITCH).is_some());
    assert_eq!(
        reopened
            .state
            .desktop
            .read_native_editor_soft_wrap()
            .unwrap(),
        Some(false)
    );
    assert_eq!(fs::read(&path).unwrap(), saved);
}
