#![cfg(target_os = "linux")]

#[path = "support/viewport.rs"]
mod viewport;

use std::{fs, path::Path, sync::Arc};

use datazen_rune_host::{FileConnectionRepository, LiveAdapter};
use datazen_ui::{app_poll, start_shared_app_state, view, AppState};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

fn mount(data: &Path, width: f32) -> Runtime<AppState> {
    let repository =
        Arc::new(FileConnectionRepository::open(&data.join("connections.json")).unwrap());
    let adapter = LiveAdapter::with_data_dir(repository, data);
    let mut rt = Runtime::new(
        start_shared_app_state(Some(Box::new(adapter))),
        view,
        (width, 900.0),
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

fn press_visible_setting(rt: &mut Runtime<AppState>, key: &str) {
    viewport::reveal(rt, key);
    let (x, y) = rt.find(key).expect("setting survives scroll");
    assert!(
        rt.element_at(x, y)
            .is_some_and(|hit| hit.path().contains(key)),
        "{key} must be visible and clickable in the actual Settings viewport"
    );
    press(rt, key);
}

use datazen_ui_api::{native_ai_profiles::NativeAiProfileEdit, AiModelProfile};

fn field(rt: &mut Runtime<AppState>, key: &str, text: &str) {
    press(rt, key);
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods {
            cmd: true,
            ctrl: true,
            ..Mods::default()
        },
    });
    rt.frame(1.0 / 60.0);
    if text.is_empty() {
        rt.key(KeyEvent {
            key: Key::Backspace,
            mods: Mods::default(),
        });
    } else {
        rt.paste(text);
    }
    rt.frame(1.0 / 60.0);
    rt.settle_all();
}

fn fixture() -> tempfile::TempDir {
    assert_eq!(
        std::env::var("DATAZEN_NATIVE_KEYRING").as_deref(),
        Ok("file")
    );
    let profile = tempfile::tempdir().unwrap();
    fs::write(
        profile.path().join("settings.json"),
        br#"{"ui":{"language":"en","themeMode":"light"}}"#,
    )
    .unwrap();
    profile
}

#[test]
#[ignore = "requires explicit synthetic-only DATAZEN_NATIVE_KEYRING=file"]
fn mounted_model_add_cancel_and_encrypted_save() {
    for width in [960.0, 1440.0] {
        let profile = fixture();
        let path = profile.path();
        let mut rt = mount(path, width);
        let encrypted = path.join("ai").join("profiles.enc");
        press_visible_setting(&mut rt, "add-ai-model-button");
        let panel = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("model-profile-dialog") && !e.exiting)
            .unwrap();
        assert!(panel.rect[0] >= 0.0 && panel.rect[0] + panel.rect[2] <= width);
        field(&mut rt, "ai-profile-form-model", "");
        press(&mut rt, "ai-profile-save");
        assert!(rt.find("model-profile-dialog").is_some());
        assert!(!encrypted.exists());
        press(&mut rt, "ai-profile-cancel");
        assert!(rt.find("model-profile-dialog").is_none());
        assert!(!encrypted.exists());
        press_visible_setting(&mut rt, "add-ai-model-button");
        field(&mut rt, "ai-profile-form-name", "Synthetic model");
        field(
            &mut rt,
            "ai-profile-form-endpoint",
            "https://example.invalid/v1",
        );
        field(&mut rt, "ai-profile-form-api-key", "synthetic-dialog-key");
        assert!(
            rt.elements().iter().all(|e| {
                !e.text
                    .as_deref()
                    .unwrap_or("")
                    .contains("synthetic-dialog-key")
            }),
            "key must not be exposed by Rune's element data"
        );
        press(&mut rt, "ai-profile-save");
        let stored = rt.state.desktop.read_native_ai_profiles().unwrap();
        assert_eq!(stored.profiles.len(), 1);
        assert_eq!(stored.profiles[0].name, "Synthetic model");
        assert_eq!(
            stored.profiles[0].endpoint.as_deref(),
            Some("https://example.invalid/v1")
        );
        assert!(stored.profiles[0].api_key.is_none());
        assert!(rt.find("model-profile-dialog").is_none());
        let ciphertext = fs::read_to_string(encrypted).unwrap();
        assert!(!ciphertext.contains("Synthetic model"));
        assert!(!ciphertext.contains("synthetic-dialog-key"));
    }
}

#[test]
#[ignore = "requires explicit synthetic-only DATAZEN_NATIVE_KEYRING=file"]
fn risky_edit_cancel_then_confirm_never_calls_provider() {
    for width in [960.0, 1440.0] {
        let profile = fixture();
        let path = profile.path();
        let mut rt = mount(path, width);
        let synthetic: AiModelProfile = serde_json::from_value(serde_json::json!({
        "id": "", "name": "Synthetic risk fixture", "model": "fixture",
        "providerType": "open_ai", "endpoint": "https://example.invalid/v1", "apiKey": "fixture-only",
        "safetyGate": {
            "redactCredentials": true, "dataEgressLevel": "unrestricted", "maxSampleRows": 0,
            "dbToolPolicy": "disabled", "mcpToolPolicy": "disabled", "requireSqlConfirm": true,
            "maxContextBytes": 1024, "maxToolRounds": 1, "maxToolTokens": 1024,
            "maxToolResultBytes": 1024, "maxToolDurationSecs": 30, "apiRetries": 0
        }
    })).unwrap();
        let previous = rt
            .state
            .desktop
            .edit_native_ai_profiles(NativeAiProfileEdit::Save {
                profile: synthetic,
                existing_id: None,
            })
            .unwrap();
        let id = previous.profiles[0].id.clone();
        let encrypted = path.join("ai").join("profiles.enc");
        let before = fs::read(&encrypted).unwrap();
        drop(rt);
        let mut rt = mount(path, width);
        press_visible_setting(&mut rt, &format!("model-profile-item-{id}-edit"));
        press(&mut rt, "ai-profile-save");
        let risk = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("ai-profile-high-risk") && !e.exiting)
            .unwrap();
        assert!(risk.rect[0] >= 0.0 && risk.rect[0] + risk.rect[2] <= width);
        press(&mut rt, "ai-profile-high-risk-cancel");
        assert!(rt.find("model-profile-dialog").is_some());
        assert_eq!(fs::read(&encrypted).unwrap(), before);
        press(&mut rt, "ai-profile-save");
        press(&mut rt, "ai-profile-confirm-risk");
        assert!(rt.find("model-profile-dialog").is_none());
        let stored = rt.state.desktop.read_native_ai_profiles().unwrap();
        assert_eq!(stored.profiles[0].id, id);
        assert!(stored.profiles[0].api_key.is_none());
        assert!(!fs::read_to_string(encrypted)
            .unwrap()
            .contains("fixture-only"));
    }
}

fn focused_key(rt: &Runtime<AppState>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

fn keyboard(rt: &mut Runtime<AppState>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
}

#[test]
#[ignore = "requires explicit synthetic-only DATAZEN_NATIVE_KEYRING=file"]
fn profile_dialog_keyboard_dismiss_reopen_and_focus_restore() {
    for width in [960.0, 1440.0] {
        let profile = fixture();
        let path = profile.path();
        let mut rt = mount(path, width);
        let add = "add-ai-model-button";
        for _ in 0..64 {
            if focused_key(&rt).as_deref() == Some(add) {
                break;
            }
            keyboard(&mut rt, Key::Tab);
        }
        assert_eq!(
            focused_key(&rt).as_deref(),
            Some(add),
            "Add must be reachable by Tab at width {width}"
        );
        keyboard(&mut rt, Key::Text(" ".into()));
        assert!(rt.find("model-profile-dialog").is_some());
        assert_ne!(focused_key(&rt).as_deref(), Some(add));
        keyboard(&mut rt, Key::Escape);
        assert!(rt.find("model-profile-dialog").is_none());
        assert_eq!(
            focused_key(&rt).as_deref(),
            Some(add),
            "Escape restores the opener"
        );
        keyboard(&mut rt, Key::Text(" ".into()));
        assert!(rt.find("model-profile-dialog").is_some());
        press(&mut rt, "model-profile-dialog-close");
        assert!(rt.find("model-profile-dialog").is_none());
        assert_eq!(
            focused_key(&rt).as_deref(),
            Some(add),
            "Header Close restores the opener"
        );
        keyboard(&mut rt, Key::Text(" ".into()));
        press(&mut rt, "ai-profile-cancel");
        assert!(rt.find("model-profile-dialog").is_none());
        assert_eq!(
            focused_key(&rt).as_deref(),
            Some(add),
            "Cancel restores the opener"
        );
        assert!(!path.join("ai").join("profiles.enc").exists());
    }
}
