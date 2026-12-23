//! Native Settings entry + actual encrypted store, without provider traffic.
//! Run with DATAZEN_NATIVE_KEYRING=file and --ignored.
#![cfg(target_os = "linux")]

use std::{fs, path::Path, sync::Arc};

use datazen_rune_host::{FileConnectionRepository, LiveAdapter};
use datazen_ui::{app_poll, start_shared_app_state, view, AppState};
use rune::{Env, Runtime};

fn mount(data: &Path) -> Runtime<AppState> {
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
    press(&mut rt, "settings-nav-ai");
    assert_eq!(rt.state.settings_section(), "ai");
    rt
}

fn press(rt: &mut Runtime<AppState>, key: &str) {
    rt.settle_all();
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("{key}: no mounted control"));
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
}

fn input(rt: &mut Runtime<AppState>, text: &str) {
    press(rt, "ai-global-instructions");
    rt.paste(text);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
}

#[test]
#[ignore = "requires explicit synthetic-only DATAZEN_NATIVE_KEYRING=file"]
fn native_ai_context_mounts_saves_restarts_and_rejects_stale_window() {
    assert_eq!(
        std::env::var("DATAZEN_NATIVE_KEYRING").as_deref(),
        Ok("file")
    );
    let profile = tempfile::tempdir().unwrap();
    let path = profile.path();
    fs::write(
        path.join("settings.json"),
        br#"{"ui":{"language":"en","themeMode":"light"}}"#,
    )
    .unwrap();
    let mut first = mount(path);
    let mut stale = mount(path);
    let encrypted = path.join("ai").join("profiles.enc");
    assert!(
        !encrypted.exists(),
        "mount alone must not write configuration"
    );
    input(&mut first, "Synthetic instructions");
    press(&mut first, "ai-context-save");
    let written = fs::read(&encrypted).expect("saved ciphertext");
    assert!(!String::from_utf8_lossy(&written).contains("Synthetic instructions"));

    input(&mut stale, "Old window must not overwrite");
    press(&mut stale, "ai-context-save");
    assert_eq!(fs::read(&encrypted).unwrap(), written);

    drop(first);
    drop(stale);
    let reopened = mount(path);
    let stored = reopened.state.desktop.read_native_ai_profiles().unwrap();
    assert_eq!(stored.global_instructions, "Synthetic instructions");
    assert!(stored.profiles.is_empty());
    assert!(reopened.find("ai-global-instructions").is_some());
    assert_eq!(fs::read(&encrypted).unwrap(), written);
}
