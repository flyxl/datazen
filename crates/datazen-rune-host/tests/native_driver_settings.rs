//! Mounted Settings → Extensions uses the admitted Redis setting and the
//! Native settings repository without disturbing unrelated preferences.

use std::{fs, path::Path, sync::Arc};

use datazen_rune_host::{FileConnectionRepository, LiveAdapter};
use datazen_ui::{app_poll, start_shared_app_state, view, AppState};
use rune::{Env, Runtime};
use serde_json::{json, Value};

const FLUSH: &str = "driver-settings-capability-redis-0-toggle";

fn mount(data: &Path, width: f32) -> Runtime<AppState> {
    let repository =
        Arc::new(FileConnectionRepository::open(&data.join("connections.json")).unwrap());
    let adapter = LiveAdapter::with_data_dir(repository, data);
    let mut runtime = Runtime::new(
        start_shared_app_state(Some(Box::new(adapter))),
        view,
        (width, 900.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    runtime.poll = Some(app_poll);
    runtime.frame(0.0);
    press(&mut runtime, "rail-settings");
    press(&mut runtime, "settings-nav-extensions");
    assert_eq!(runtime.state.settings_section(), "extensions");
    runtime
}

fn press(runtime: &mut Runtime<AppState>, key: &str) {
    runtime.settle_all();
    let (x, y) = runtime
        .find(key)
        .unwrap_or_else(|| panic!("{key}: no mounted control"));
    runtime.pointer_down(x, y);
    runtime.frame(1.0 / 60.0);
    runtime.pointer_up(x, y);
    runtime.frame(1.0 / 60.0);
    runtime.settle_all();
}

#[test]
fn admitted_redis_boolean_persists_and_reloads_without_other_writes() {
    let profile = tempfile::tempdir().unwrap();
    let settings_path = profile.path().join("settings.json");
    let original = json!({
        "ui": {"language": "en", "themeMode": "light"},
        "driverSettings": {
            "redis": {"allowFlush": false, "clusterRouting": "auto", "sentinel": "keep"},
            "other": {"keep": true}
        },
        "keep": 9
    });
    fs::write(&settings_path, serde_json::to_vec(&original).unwrap()).unwrap();

    let mut runtime = mount(profile.path(), 960.0);
    let before = fs::read(&settings_path).unwrap();
    let toggle = runtime
        .elements()
        .into_iter()
        .find(|element| !element.exiting && element.key.as_deref() == Some(FLUSH))
        .expect("the real Redis contribution renders its FLUSH safety setting");
    assert_eq!(toggle.role, "checkbox");
    assert!(runtime.elements().iter().any(|element| {
        !element.exiting && element.text.as_deref() == Some("Allow FLUSHDB / FLUSHALL")
    }));
    assert_eq!(
        fs::read(&settings_path).unwrap(),
        before,
        "opening the page is read-only"
    );

    press(&mut runtime, FLUSH);
    assert_eq!(
        runtime
            .state
            .desktop
            .read_native_driver_setting("redis", "allowFlush")
            .unwrap(),
        Some(Value::Bool(true))
    );
    let saved = fs::read(&settings_path).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&saved).unwrap(),
        json!({
            "ui": {"language": "en", "themeMode": "light"},
            "driverSettings": {
                "redis": {"allowFlush": true, "clusterRouting": "auto", "sentinel": "keep"},
                "other": {"keep": true}
            },
            "keep": 9
        })
    );
    drop(runtime);

    let mut runtime = mount(profile.path(), 1440.0);
    assert_eq!(
        runtime
            .state
            .desktop
            .read_native_driver_setting("redis", "allowFlush")
            .unwrap(),
        Some(Value::Bool(true))
    );
    assert!(runtime
        .elements()
        .iter()
        .any(|element| !element.exiting && element.key.as_deref() == Some(FLUSH)));
    assert_eq!(fs::read(&settings_path).unwrap(), saved);
}
