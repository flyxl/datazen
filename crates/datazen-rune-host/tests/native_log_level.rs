//! Real Settings controls over the persisted native adapter and throwaway data roots.
use std::{fs, path::Path, sync::Arc};

use datazen_rune_host::{FileConnectionRepository, LiveAdapter};
use datazen_ui::{app_poll, start_shared_app_state, view, AppState};
use datazen_ui_api::types::LogLevel;
use rune::{ElementInfo, Env, Runtime};
use serde_json::{json, Value};

const TRIGGER: &str = "settings-log-level-trigger";

fn runtime(data: &Path) -> Runtime<AppState> {
    let repository = FileConnectionRepository::open(&data.join("connections.json")).unwrap();
    let adapter = LiveAdapter::with_data_dir(Arc::new(repository), data);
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
    rt
}

fn press(rt: &mut Runtime<AppState>, key: &str) {
    rt.settle_all();
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("{key}: missing live hit"));
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
}

fn page(rt: &mut Runtime<AppState>) {
    press(rt, "rail-settings");
    press(rt, "settings-nav-logging");
    assert_eq!(rt.state.settings_section(), "logging");
}

fn control(rt: &Runtime<AppState>) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(TRIGGER))
        .expect("real logging selector")
}

fn assert_value(rt: &Runtime<AppState>, label: &str) {
    let trigger = control(rt);
    assert_eq!(trigger.role, "combobox");
    assert!(trigger.focusable);
    assert!(
        rt.elements().iter().any(|e| !e.exiting
            && e.path.starts_with(&format!("{}/", trigger.path))
            && e.text.as_deref() == Some(label)),
        "selector did not display {label}"
    );
}

fn choose(rt: &mut Runtime<AppState>, label: &str) {
    press(rt, TRIGGER);
    let root = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("settings-log-level-content"))
        .expect("select opened");
    let choice = rt
        .elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.role == "option"
                && e.path.starts_with(&format!("{}/", root.path))
                && e.label.as_deref() == Some(label)
        })
        .expect("real Log Level option");
    press(rt, &choice.path);
    assert!(rt.find("settings-log-level-content").is_none());
}

#[test]
fn native_log_level_persists_only_its_field_and_reloads_in_a_fresh_adapter() {
    let profile = tempfile::tempdir().unwrap();
    let path = profile.path().join("settings.json");
    let original = json!({"ui":{"language":"en","tablePageSize":33},"unknown":[1,2]});
    fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();
    let mut rt = runtime(profile.path());
    page(&mut rt);
    assert_eq!(rt.state.desktop.native_log_level(), Some(LogLevel::Info));
    assert_value(&rt, "Info");
    let field = control(&rt);
    let content = rt
        .elements()
        .into_iter()
        .find(|el| !el.exiting && el.key.as_deref() == Some("settings-log-level-row-content"))
        .expect("logging control column");
    assert_eq!(
        field.rect, content.rect,
        "use the complete responsive value column"
    );
    assert_eq!(&field.rect[2..], &[496.0, 36.0], "reference 1440px layout");
    let has_path = rt.state.desktop.read_native_log_path().is_some();
    assert_eq!(has_path, cfg!(target_os = "macos"));
    for key in [
        "settings-log-path-row",
        "settings-log-path-input",
        "settings-log-path-browse",
    ] {
        assert_eq!(rt.find(key).is_some(), has_path, "log path control {key}");
    }
    for key in [
        "settings-log-level-error",
        "settings-view-logs-button",
        "data-cleanup-section",
    ] {
        assert!(
            rt.find(key).is_none(),
            "{key} is not a native Logging capability"
        );
    }
    choose(&mut rt, "Debug");
    assert_value(&rt, "Debug");
    let mut expected = original;
    expected["logLevel"] = json!("debug");
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap(),
        expected
    );
    drop(rt);

    let mut restarted = runtime(profile.path());
    page(&mut restarted);
    assert_eq!(
        restarted.state.desktop.native_log_level(),
        Some(LogLevel::Debug)
    );
    assert_value(&restarted, "Debug");
}

#[test]
fn light_log_level_popup_tracks_trigger_width_and_escape_does_not_save() {
    let profile = tempfile::tempdir().unwrap();
    let path = profile.path().join("settings.json");
    let initial = br#"{"logLevel":"info","ui":{"language":"en","themeMode":"light"}}"#;
    fs::write(&path, initial).unwrap();
    let mut rt = runtime(profile.path());
    page(&mut rt);
    press(&mut rt, TRIGGER);

    let check = |rt: &Runtime<AppState>, viewport_width: f32| {
        let trigger = control(rt);
        let popup = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("settings-log-level-content"))
            .expect("Log Level listbox");
        let [x, y, width, height] = trigger.rect;
        assert!(
            (popup.rect[0] - x).abs() <= 0.5,
            "left edge follows trigger"
        );
        assert!(
            (popup.rect[2] - width).abs() <= 0.5,
            "listbox follows trigger width"
        );
        assert!(
            (popup.rect[1] - (y + height + 4.0)).abs() <= 0.5,
            "four point gap under trigger"
        );
        assert!(
            popup.rect[0] >= 0.0 && popup.rect[0] + popup.rect[2] <= viewport_width,
            "listbox stays within a narrowed viewport"
        );
        let list_prefix = format!("{}/", popup.path);
        let labels: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.role == "option" && e.path.starts_with(&list_prefix))
            .filter_map(|e| e.label)
            .collect();
        assert_eq!(labels, ["Trace", "Debug", "Info", "Warn", "Error"]);
        width
    };
    let wide = check(&rt, 1440.0);
    assert_eq!(wide, 496.0);
    rt.set_viewport((780.0, 900.0), 1.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert!(
        check(&rt, 780.0) < wide,
        "resize does not leave a stale popup width"
    );

    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: rune::Mods::default(),
    });
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(rt.find("settings-log-level-content").is_none());
    assert!(control(&rt).focused, "Escape returns focus to Log Level");
    assert_eq!(fs::read(&path).unwrap(), initial);
    assert_value(&rt, "Info");
}

#[test]
fn native_log_level_cannot_replace_a_broken_or_unwritable_saved_snapshot() {
    let profile = tempfile::tempdir().unwrap();
    let path = profile.path().join("settings.json");
    let intact = br#"{"logLevel":"warn","ui":{"language":"en"}}"#;
    fs::write(&path, intact).unwrap();
    let mut rt = runtime(profile.path());
    page(&mut rt);
    assert_value(&rt, "Warn");

    // Simulate a bad external change while the app still has the last good cache.
    for corrupted in [b"{ broken".as_slice(), b"  ", b"[]"] {
        fs::write(&path, corrupted).unwrap();
        choose(&mut rt, "Debug");
        assert_eq!(fs::read(&path).unwrap(), corrupted);
        assert_value(&rt, "Warn");
        assert!(rt.find("settings-log-level-error").is_some());
    }
    fs::write(&path, intact).unwrap();
    // The existing atomic repository uses a sibling .json.tmp; a
    // directory there prevents a write without changing profile ACLs.
    fs::create_dir(path.with_extension("json.tmp")).unwrap();
    choose(&mut rt, "Debug");
    assert_eq!(fs::read(&path).unwrap(), intact);
    assert_value(&rt, "Warn");
    assert!(rt.find("settings-log-level-error").is_some());
}

#[test]
fn normal_native_process_uses_the_profile_level_on_stderr_without_a_gui_fixture() {
    use std::process::Command;

    let profile = tempfile::tempdir().unwrap();
    let connections = profile.path().join("connections.json");
    let settings = profile.path().join("settings.json");
    // GUI startup keeps an unreadable inventory open for retry. Render the
    // recovery screen once without creating a desktop window or waiting for input.
    let malformed = b"{ unreadable";
    fs::write(&connections, malformed).unwrap();
    for (level, expect_debug) in [("warn", false), ("debug", true)] {
        let tree = profile.path().join(format!("{level}.json"));
        fs::write(
            &settings,
            serde_json::to_vec(&json!({"logLevel": level})).unwrap(),
        )
        .unwrap();
        let run = Command::new(env!("CARGO_BIN_EXE_datazen-native"))
            .arg("--tree")
            .arg(&tree)
            .env_remove("RUST_LOG")
            .env("DATAZEN_NATIVE_CONNECTIONS", &connections)
            .output()
            .expect("normal native binary launch");
        assert_eq!(run.status.code(), Some(0));
        assert!(run.stdout.is_empty());
        assert_eq!(fs::read(&connections).unwrap(), malformed);
        let snapshot: Value = serde_json::from_slice(&fs::read(tree).unwrap()).unwrap();
        let elements = snapshot["elements"].as_array().unwrap();
        let message = elements
            .iter()
            .find(|node| node["key"] == "main-load-error-message")
            .expect("the connection store error is visible");
        assert_eq!(
            message["text"],
            "connection storage unavailable: parse the connection store at line 1, column 3"
        );
        assert!(elements.iter().any(|node| node["key"] == "main-load-retry"));
        let stderr = String::from_utf8(run.stderr).unwrap();
        assert!(
            !stderr.contains("unreadable"),
            "malformed connection data must not appear in diagnostics"
        );
        assert_eq!(
            stderr.contains("Opening the native profile"),
            expect_debug,
            "{stderr}"
        );
        // macOS logs from the window callback. Other platforms log before
        // app.run(), including when Rune is going to render headlessly.
        assert_eq!(
            stderr.contains("Native GUI is starting"),
            !cfg!(target_os = "macos") && expect_debug,
            "unexpected startup diagnostics for {level}"
        );
    }
}

#[test]
fn mounted_log_level_save_preserves_latest_peer_preference_and_restarts() {
    let profile = tempfile::tempdir().unwrap();
    let path = profile.path().join("settings.json");
    let original = json!({"logLevel":"info","ui":{"language":"en","tablePageSize":33}});
    fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();

    let mut rt = runtime(profile.path());
    page(&mut rt);
    assert_value(&rt, "Info");
    press(&mut rt, TRIGGER);
    let menu = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("settings-log-level-content"))
        .expect("select opened");
    let choice = rt
        .elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.role == "option"
                && e.path.starts_with(&format!("{}/", menu.path))
                && e.label.as_deref() == Some("Debug")
        })
        .expect("real Debug option");

    let mut latest = original;
    latest["ui"]["tablePageSize"] = json!(50);
    latest["peerExtension"] = json!({"revision":2});
    let pending = profile.path().join("peer-write.json");
    fs::write(&pending, serde_json::to_vec(&latest).unwrap()).unwrap();
    fs::rename(pending, &path).unwrap();

    press(&mut rt, &choice.path);
    assert_value(&rt, "Debug");
    latest["logLevel"] = json!("debug");
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap(),
        latest
    );
    drop(rt);

    let mut reopened = runtime(profile.path());
    page(&mut reopened);
    assert_value(&reopened, "Debug");
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap(),
        latest
    );
}

#[test]
fn mounted_native_logging_unreadable_has_status_without_file_or_level_actions() {
    let profile = tempfile::tempdir().unwrap();
    let path = profile.path().join("settings.json");
    for malformed in [b"{ broken".as_slice(), b"  ", b"[]"] {
        fs::write(&path, malformed).unwrap();
        let mut rt = runtime(profile.path());
        page(&mut rt);
        assert!(rt.find("settings-logging-unavailable").is_some());
        for key in [
            TRIGGER,
            "settings-log-path-row",
            "settings-view-logs-button",
        ] {
            assert!(rt.find(key).is_none(), "{key} must not appear");
        }
        assert_eq!(fs::read(&path).unwrap(), malformed);
        rt.state.set_settings_section("general");
        fs::write(&path, br#"{"logLevel":"warn"}"#).unwrap();
        rt.state.open_settings(Some("logging"));
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        assert!(rt.find("settings-logging-unavailable").is_none());
        assert_value(&rt, "Warn");
        assert!(rt.find("settings-view-logs-button").is_none());
    }
}
