//! Mounted Native settings against a disposable real settings document.
use std::{fs, path::Path, sync::Arc};

use datazen_rune_host::{FileConnectionRepository, LiveAdapter};
use datazen_ui::{app_poll, start_shared_app_state, view, AppState};
use rune::{Env, Runtime};

fn runtime(data: &Path, width: f32) -> Runtime<AppState> {
    let repository = FileConnectionRepository::open(&data.join("connections.json")).unwrap();
    let adapter = LiveAdapter::with_data_dir(Arc::new(repository), data);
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

#[test]
fn light_settings_projects_names_only_and_drops_stale_content_on_invalid_reload() {
    const FIXTURE: &[u8] = br#"{
      "mcpClientServers": [
        {"id":"fixture","name":"Offline fixture","transport":"stdio","command":"/no-such-transport-sentinel","args":["DO-NOT-RUN"],"env":{"NON_DISPLAY_VALUE":"secret-sentinel"}},
        {"id":"other","name":"Second fixture","transport":"http","url":"http://unused.invalid/hidden-sentinel"}
      ]
    }"#;

    for width in [960.0, 1440.0] {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("settings.json");
        fs::write(&path, FIXTURE).unwrap();
        let mut rt = runtime(root.path(), width);
        press(&mut rt, "rail-settings");
        press(&mut rt, "settings-nav-mcpClient");
        assert_eq!(rt.state.settings_section(), "mcpClient");
        let elements = rt.elements();
        for (key, label) in [("fixture", "Offline fixture"), ("other", "Second fixture")] {
            let key = format!("mcp-client-inventory-row-{key}");
            let row = elements
                .iter()
                .find(|node| !node.exiting && node.key.as_deref() == Some(key.as_str()))
                .unwrap();
            assert_eq!(row.text.as_deref(), Some(label));
            assert!(!row.focusable);
        }
        assert!(elements
            .iter()
            .any(|node| node.key.as_deref() == Some("mcp-client-readonly-status")));
        for key in [
            "mcp-add-server",
            "mcp-stdio-add",
            "mcp-stdio-edit-fixture",
            "mcp-save",
        ] {
            assert!(
                rt.find(key).is_none(),
                "cannot replace mixed inventory through {key}"
            );
        }
        assert!(!elements
            .iter()
            .filter_map(|node| node.text.as_deref())
            .any(|text| text.contains("sentinel") || text.contains("DO-NOT-RUN")));
        assert_eq!(fs::read(&path).unwrap(), FIXTURE);

        let duplicate = br#"{"mcpClientServers":[],"mcpClientServers":[{"id":"fixture","name":"Offline fixture"}]}"#;
        fs::write(&path, duplicate).unwrap();
        press(&mut rt, "settings-nav-general");
        press(&mut rt, "settings-nav-mcpClient");
        let current = rt.elements();
        assert!(current
            .iter()
            .any(|node| !node.exiting
                && node.key.as_deref() == Some("mcp-client-inventory-unavailable")));
        assert!(!current
            .iter()
            .any(|node| !node.exiting && node.text.as_deref() == Some("Offline fixture")));
        assert_eq!(fs::read(&path).unwrap(), duplicate);

        fs::write(&path, b"{}").unwrap();
        press(&mut rt, "settings-nav-general");
        press(&mut rt, "settings-nav-mcpClient");
        assert!(
            rt.elements()
                .iter()
                .any(|node| !node.exiting
                    && node.key.as_deref() == Some("mcp-client-inventory-empty"))
        );
        assert!(rt.find("mcp-add-server").is_some());
        assert!(rt.find("mcp-client-inventory-unavailable").is_none());
        assert_eq!(fs::read(&path).unwrap(), b"{}");

        // A deep link must use the same validation as a click in Settings.
        rt.state.leave_settings();
        fs::write(&path, FIXTURE).unwrap();
        rt.state.open_settings(Some("mcpClient"));
        rt.frame(0.0);
        rt.settle_all();
        assert!(rt.find("mcp-client-inventory-row-other").is_some());
        assert!(rt.find("mcp-stdio-add").is_none());
        assert!(rt.find("mcp-add-server").is_none());
        assert_eq!(fs::read(&path).unwrap(), FIXTURE);

        fs::write(&path, b"{}").unwrap();
        press(&mut rt, "mcp-client-inventory-refresh");
        assert!(rt.find("mcp-client-inventory-empty").is_some());
        assert!(rt.find("mcp-client-inventory-row-other").is_none());
        assert!(rt.find("mcp-add-server").is_some());
        assert_eq!(fs::read(&path).unwrap(), b"{}");
    }
}
