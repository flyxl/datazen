//! Mounted Settings controls with an isolated profile and synthetic OS theme events.
use datazen_rune_host::{FileConnectionRepository, LiveAdapter};
use datazen_ui::{start_shared_app_state, view, AppState};
use rune::{Env, Runtime};
use serde_json::{json, Value};
use std::{fs, path::Path, sync::Arc};

fn open(data: &Path, section: &str, system_dark: bool) -> Runtime<AppState> {
    let profiles = FileConnectionRepository::open(&data.join("connections.json")).unwrap();
    let adapter = LiveAdapter::with_data_dir(Arc::new(profiles), data);
    let state = start_shared_app_state(Some(Box::new(adapter)));
    let mut rt = Runtime::new(
        state,
        view,
        (1440.0, 1000.0),
        Env {
            system_dark,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    press(&mut rt, "rail-settings");
    press(&mut rt, &format!("settings-nav-{section}"));
    rt
}

fn press(rt: &mut Runtime<AppState>, key: &str) {
    rt.settle_all();
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
}

#[test]
fn system_tracks_live_changes_and_forced_light_stays_light_without_extra_writes() {
    let profile = tempfile::tempdir().unwrap();
    let path = profile.path().join("settings.json");
    let original = br#"{"ui":{"language":"en","themeMode":"light","themeDark":false},"keep":7}"#;
    fs::write(&path, original).unwrap();
    let mut rt = open(profile.path(), "appearance", true);
    assert!(!rt.state.dark_theme());
    press(&mut rt, "appearance-color-scheme-select-trigger");
    press(&mut rt, "option2");
    assert!(rt.state.dark_theme());
    let saved = fs::read(&path).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&saved).unwrap(),
        json!({"ui":{"language":"en","themeMode":"system","themeDark":false},"keep":7})
    );
    for dark in [false, true] {
        rt.set_system_dark(dark);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.dark_theme(), dark);
        assert_eq!(fs::read(&path).unwrap(), saved);
    }
    drop(rt);
    let mut rt = open(profile.path(), "appearance", false);
    assert!(!rt.state.dark_theme());
    assert_eq!(fs::read(&path).unwrap(), saved);
    press(&mut rt, "appearance-color-scheme-select-trigger");
    press(&mut rt, "option0");
    rt.set_system_dark(true);
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.dark_theme());
}

#[test]
fn editor_switch_persists_both_directions_and_rejects_other_owner_and_old_revision() {
    const SWITCH: &str = "settings-toggle-enableFkPrediction-switch";
    let profile = tempfile::tempdir().unwrap();
    let path = profile.path().join("settings.json");
    let original = br#"{"ui":{"language":"en"},"other":7}"#;
    fs::write(&path, original).unwrap();
    let mut rt = open(profile.path(), "editor", false);
    let before = rt.state.desktop.native_fk_prediction().unwrap();
    assert!(!before.enabled);
    assert_eq!(fs::read(&path).unwrap(), original);
    press(&mut rt, SWITCH);
    let after = rt.state.desktop.native_fk_prediction().unwrap();
    assert!(after.enabled);
    assert_ne!(before.revision, after.revision);
    assert!(rt
        .state
        .desktop
        .save_native_fk_prediction(before, false)
        .is_err());
    let saved = fs::read(&path).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&saved).unwrap(),
        json!({"ui":{"language":"en"},"other":7,"enableFkPrediction":true})
    );
    drop(rt);
    let mut rt = open(profile.path(), "editor", false);
    assert!(rt.state.desktop.native_fk_prediction().unwrap().enabled);
    assert!(rt
        .state
        .desktop
        .save_native_fk_prediction(after, false)
        .is_err());
    assert_eq!(fs::read(&path).unwrap(), saved);
    press(&mut rt, SWITCH);
    assert!(!rt.state.desktop.native_fk_prediction().unwrap().enabled);
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap(),
        json!({"ui":{"language":"en"},"other":7,"enableFkPrediction":false})
    );
}

#[test]
fn focused_safe_mode_return_persists_once_and_ignores_modified_and_repeated_keys() {
    let profile = tempfile::tempdir().unwrap();
    let path = profile.path().join("settings.json");
    let original = br#"{"ui":{"language":"en"},"keep":19}"#;
    fs::write(&path, original).unwrap();
    let mut rt = open(profile.path(), "behavior", false);
    rt.update(|_, tx| tx.focus("settings-safe-mode", true));
    rt.frame(0.0);
    let enter = rune::KeyEvent::from(rune::Key::Enter);
    rt.key(rune::KeyEvent {
        mods: rune::Mods {
            cmd: true,
            ..Default::default()
        },
        ..enter.clone()
    });
    assert_eq!(fs::read(&path).unwrap(), original);
    rt.key(enter.clone());
    rt.frame(0.0);
    let saved = fs::read(&path).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&saved).unwrap(),
        json!({"ui":{"language":"en"},"keep":19,"safeMode":false})
    );
    rt.repeat_key(enter);
    rt.frame(0.0);
    assert_eq!(fs::read(&path).unwrap(), saved);
    drop(rt);
    let rt = open(profile.path(), "behavior", false);
    assert!(!rt.state.desktop.read_native_safe_mode().unwrap());
    assert_eq!(fs::read(&path).unwrap(), saved);
}

#[test]
fn editor_rejects_an_external_change_and_preserves_an_invalid_preference() {
    let profile = tempfile::tempdir().unwrap();
    let path = profile.path().join("settings.json");
    fs::write(&path, br#"{"ui":{"language":"en"}}"#).unwrap();
    let mut rt = open(profile.path(), "editor", false);
    let before = rt.state.desktop.native_fk_prediction().unwrap();
    let peer = br#"{"ui":{"language":"en"},"enableFkPrediction":true,"peer":43}"#;
    fs::write(&path, peer).unwrap();
    assert!(rt
        .state
        .desktop
        .save_native_fk_prediction(before, true)
        .is_err());
    assert_eq!(fs::read(&path).unwrap(), peer);
    let after = rt.state.desktop.native_fk_prediction().unwrap();
    assert!(after.enabled);
    assert_ne!(after.revision, before.revision);
    let invalid = br#"{"ui":{"language":"en"},"enableFkPrediction":"false","peer":43}"#;
    fs::write(&path, invalid).unwrap();
    assert!(rt
        .state
        .desktop
        .save_native_fk_prediction(after, false)
        .is_err());
    assert!(rt.state.desktop.native_fk_prediction().is_none());
    assert_eq!(fs::read(&path).unwrap(), invalid);
    drop(rt);
    let rt = open(profile.path(), "editor", false);
    assert!(rt
        .find("settings-toggle-enableFkPrediction-switch")
        .is_none());
    assert_eq!(fs::read(&path).unwrap(), invalid);
}
