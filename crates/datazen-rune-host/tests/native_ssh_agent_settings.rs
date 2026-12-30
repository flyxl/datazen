//! Mounted local SSH agent settings. The host only persists definitions.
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
    press(&mut rt, "settings-nav-tunnels");
    assert_eq!(rt.state.settings_section(), "tunnels");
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
fn mounted_ssh_agent_create_cancel_edit_and_reopen() {
    let profile = tempfile::tempdir().unwrap();
    let path = profile.path();
    fs::write(
        path.join("settings.json"),
        br#"{"ui":{"language":"en","themeMode":"light"}}"#,
    )
    .unwrap();
    let catalog = path.join("tunnels.json");
    let mut rt = mount(path, 960.0);
    press(&mut rt, "tunnel-ssh-create");
    field(&mut rt, "tunnel-ssh-name", "Discard");
    press(&mut rt, "tunnel-ssh-cancel");
    assert!(!catalog.exists());
    press(&mut rt, "tunnel-ssh-create");
    field(&mut rt, "tunnel-ssh-name", "Fixture");
    field(&mut rt, "new-conn-ssh-host", "localhost");
    field(&mut rt, "new-conn-ssh-username", "synthetic");
    press(&mut rt, "new-conn-ssh-auth-agent");
    press(&mut rt, "tunnel-ssh-save");
    assert!(rt.find("tunnel-ssh-dialog").is_none());
    let rows = rt.state.desktop.native_saved_tunnel_summaries().unwrap();
    assert_eq!(rows.len(), 1);
    let id = &rows[0].id;
    drop(rt);
    let mut reopened = mount(path, 1440.0);
    press(&mut reopened, &format!("tunnel-ssh-edit-{id}"));
    field(&mut reopened, "tunnel-ssh-name", "Edited");
    press(&mut reopened, "tunnel-ssh-save");
    drop(reopened);
    let restarted = mount(path, 960.0);
    let saved = restarted
        .state
        .desktop
        .native_ssh_agent_definition(id)
        .unwrap();
    assert_eq!(saved.fields.name, "Edited");
    assert_eq!(saved.fields.host, "localhost");
    assert_eq!(saved.fields.username, "synthetic");
    assert_eq!(saved.fields.port, 22);
}
