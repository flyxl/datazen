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
    press(&mut rt, "mcp-add-server");
    let args = rt
        .elements()
        .into_iter()
        .find(|element| !element.exiting && element.key.as_deref() == Some("mcp-server-args"))
        .expect("mounted argument textbox");
    assert!(args.focusable);
    assert_eq!(
        args.accessible_name.as_deref(),
        Some(datazen_ui::i18n::translate_for_view(
            None,
            rt.state.builtin_language(),
            "mcpClient.args",
        )),
    );
    field(&mut rt, "mcp-server-id", "discard");
    press(&mut rt, "mcp-server-cancel");
    assert_eq!(fs::read(path.join("settings.json")).unwrap(), original);
    press(&mut rt, "mcp-add-server");
    field(&mut rt, "mcp-server-id", "offline");
    field(&mut rt, "mcp-server-name", "Synthetic");
    let command = path.join("absent").join("node");
    assert!(!command.exists());
    field(&mut rt, "mcp-server-command", command.to_str().unwrap());
    press(&mut rt, "mcp-form-enabled-switch");
    press(&mut rt, "mcp-form-enabled-for-ai-switch");
    press(&mut rt, "mcp-save");
    assert!(rt.find("mcp-server-form").is_none());
    drop(rt);
    let mut rt = mount(path, 960.0);
    press(&mut rt, "mcp-config-edit-offline");
    field(&mut rt, "mcp-server-name", "Renamed");
    press(&mut rt, "mcp-save");
    drop(rt);
    let rt = mount(path, 960.0);
    assert!(rt.find("mcp-saved-config-name-offline").is_some());
    let doc: serde_json::Value =
        serde_json::from_slice(&fs::read(path.join("settings.json")).unwrap()).unwrap();
    let row = &doc["mcpClientServers"][0];
    assert_eq!(row["name"], "Renamed");
    assert_eq!(row["command"], command.to_str().unwrap());
    assert_eq!(row["transport"], "stdio");
    assert_eq!(row["enabled"], false);
    assert_eq!(row["enabledForAi"], false);
}


#[cfg(target_os = "linux")]
#[test]
fn mounted_mcp_server_has_no_launch_mutation_in_isolated_profile() {
    use datazen_ui_api::{ports::McpPort, NativeMcpLaunchPermission as P};

    let root = tempfile::tempdir().unwrap();
    let data = root.path();
    let original = br#"{"ui":{"language":"en","themeMode":"light"}}"#;
    let settings = data.join("settings.json");
    fs::write(&settings, original).unwrap();
    let repository =
        Arc::new(FileConnectionRepository::open(&data.join("connections.json")).unwrap());
    let mut adapter = LiveAdapter::with_data_dir(repository, data);
    assert_eq!(adapter.native_mcp_launch_permission(), P::Unavailable);
    assert!(!adapter.change_native_mcp_launch_permission(P::Disabled, true));
    assert!(!adapter.change_native_mcp_launch_permission(P::Enabled, false));

    let mut rt = Runtime::new(
        start_shared_app_state(Some(Box::new(adapter))),
        view,
        (960.0, 900.0),
        Env::new(false, 1.0),
    );
    rt.poll = Some(app_poll);
    rt.frame(0.0);
    press(&mut rt, "rail-settings");
    press(&mut rt, "settings-nav-mcpServer");
    assert_eq!(rt.state.settings_section(), "mcpServer");
    for key in [
        "native-mcp-command",
        "native-mcp-enable-command",
        "native-mcp-permission-status",
        "native-mcp-refresh",
    ] {
        assert!(rt.find(key).is_some(), "missing actual CLI control {key}");
    }
    for key in [
        "native-mcp-enable",
        "native-mcp-disable",
        "mcp-stdio-toggle",
        "mcp-stdio-status",
        "mcp-http-toggle",
        "mcp-agent-snippet",
        "mcp-audit",
    ] {
        assert!(rt.find(key).is_none(), "unexpected control {key}");
    }
    press(&mut rt, "native-mcp-refresh");
    let status = rt
        .elements()
        .into_iter()
        .find(|element| {
            !element.exiting && element.key.as_deref() == Some("native-mcp-permission-status")
        })
        .and_then(|element| element.text)
        .expect("mounted permission status");
    assert_eq!(
        rt.state.builtin_language(),
        datazen_ui_api::BuiltinLanguage::English,
    );
    assert_eq!(
        status,
        datazen_ui::i18n::translate_for_view(
            None,
            rt.state.builtin_language(),
            "settings.nativeMcpProfileUnavailable",
        ),
    );
    assert!(rt.find("native-mcp-enable").is_none());
    assert!(rt.find("native-mcp-disable").is_none());
    assert!(rt.find("native-mcp-permission-outcome").is_none());
    drop(rt);
    assert_eq!(fs::read(settings).unwrap(), original);
}
