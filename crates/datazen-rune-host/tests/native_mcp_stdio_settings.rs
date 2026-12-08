//! Mounted stdio configuration editing without starting any transport.
#![cfg(unix)]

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
    press(&mut rt, "settings-nav-mcpClient");
    assert_eq!(rt.state.settings_section(), "mcpClient");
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

fn field(rt: &mut Runtime<AppState>, key: &str, text: &str) {
    press(rt, key);
    // Match the native primary shortcut: Command on macOS, Control on Linux.
    let select_all = KeyEvent {
        key: Key::Command('a'),
        mods: Mods {
            cmd: true,
            ctrl: !cfg!(target_os = "macos"),
            logo: cfg!(target_os = "macos"),
            ..Mods::default()
        },
    };
    assert_eq!(select_all.edit_command(), Some('a'));
    rt.key(select_all);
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

#[test]
fn mounted_stdio_create_rename_and_reopen_without_process() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path();
    let original = br#"{"ui":{"language":"en","themeMode":"light"}}"#;
    fs::write(path.join("settings.json"), original).unwrap();
    let mut rt = mount(path, 1440.0);
    press(&mut rt, "mcp-stdio-add");
    field(&mut rt, "mcp-stdio-id", "discard");
    press(&mut rt, "mcp-stdio-cancel");
    assert_eq!(fs::read(path.join("settings.json")).unwrap(), original);
    press(&mut rt, "mcp-stdio-add");
    field(&mut rt, "mcp-stdio-id", "offline");
    field(&mut rt, "mcp-stdio-name", "Synthetic");
    let command = path.join("absent").join("node");
    assert!(!command.exists());
    field(&mut rt, "mcp-stdio-command", command.to_str().unwrap());
    press(&mut rt, "mcp-stdio-save");
    assert!(rt.find("mcp-stdio-editor").is_none());
    drop(rt);
    let mut rt = mount(path, 960.0);
    press(&mut rt, "mcp-stdio-edit-offline");
    field(&mut rt, "mcp-stdio-name", "Renamed");
    press(&mut rt, "mcp-stdio-save");
    drop(rt);
    let rt = mount(path, 960.0);
    assert!(rt.find("mcp-client-inventory-row-offline").is_some());
    let doc: serde_json::Value =
        serde_json::from_slice(&fs::read(path.join("settings.json")).unwrap()).unwrap();
    let row = &doc["mcpClientServers"][0];
    assert_eq!(row["name"], "Renamed");
    assert_eq!(row["command"], command.to_str().unwrap());
    assert_eq!(row["transport"], "stdio");
    assert_eq!(row["enabled"], false);
    assert_eq!(row["enabledForAi"], false);
}
