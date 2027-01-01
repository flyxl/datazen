use super::*;
use std::{fs, time::Duration};

fn install_wapp(root: &std::path::Path) -> Arc<WappManager> {
    let wapps_dir = root.join("wapps");
    let wapp_dir = wapps_dir.join("acme.test");
    fs::create_dir_all(&wapp_dir).expect("create isolated Wapp directory");
    fs::write(
        wapp_dir.join("manifest.json"),
        br#"{"id":"acme.test","name":"Test App","version":"1.0.0","apiVersion":2,"entry":"index.html","permissions":["context:connections","storage:local"],"contributes":{"pages":[{"id":"main","title":"Main"}],"themes":[]}}"#,
    )
    .expect("write isolated Wapp manifest");
    fs::write(
        wapp_dir.join("index.html"),
        b"<!doctype html><title>test</title>",
    )
    .expect("write isolated Wapp entry");
    fs::write(wapp_dir.join(".enabled"), b"1\n").expect("enable isolated Wapp");

    let manager = Arc::new(WappManager::new(wapps_dir));
    assert_eq!(manager.load_from_disk(), 1);
    manager
}

fn isolated_dependencies(root: &std::path::Path) -> NativeWappBridgeDependencies {
    let repository = Arc::new(crate::FileConnectionRepository::for_startup(
        &root.join("connections.json"),
    ));
    crate::LiveAdapter::with_data_dir(repository, root).wapp_bridge_dependencies()
}

fn page(reload_nonce: u32) -> WappPageIdentity {
    WappPageIdentity {
        tab_key: "acme.test:main".to_owned(),
        wapp_id: "acme.test".to_owned(),
        reload_nonce,
    }
}

fn envelope(kind: &str, req_id: Option<&str>, payload: Option<Value>) -> Value {
    let mut value = serde_json::json!({
        "ch": datazen_ui_api::BRIDGE_CHANNEL,
        "type": kind,
        "target": "host",
    });
    if let Some(req_id) = req_id {
        value["reqId"] = Value::String(req_id.to_owned());
    }
    if let Some(payload) = payload {
        value["payload"] = payload;
    }
    value
}

fn receive_post(runtime: &NativeWappBridgeRuntime, expected_type: &str) -> Value {
    loop {
        match runtime
            .output
            .recv_timeout(Duration::from_secs(2))
            .expect("bridge worker should answer within two seconds")
        {
            NativeWappBridgeOutput::PostMessage { message, .. }
                if message["type"] == expected_type =>
            {
                return message;
            }
            NativeWappBridgeOutput::PostMessage { .. }
            | NativeWappBridgeOutput::Notification { .. }
            | NativeWappBridgeOutput::SessionApprovalRequired { .. } => {}
        }
    }
}

#[test]
fn worker_routes_storage_and_pushes_live_theme_updates() {
    let root = tempfile::tempdir().expect("isolated bridge data directory");
    let manager = install_wapp(root.path());
    let dependencies = isolated_dependencies(root.path());
    let runtime = NativeWappBridgeRuntime::start(manager, dependencies)
        .expect("start isolated bridge worker");
    let first_page = page(1);
    assert!(runtime.update_context(NativeWappBridgeContext {
        active_connection_id: None,
        locale: "en".to_owned(),
        dark: false,
    }));
    runtime.frame_loaded(first_page.clone());
    runtime.message(first_page.clone(), envelope("wapp.ready", None, None));
    let ready = receive_post(&runtime, "host.ready");
    assert_eq!(ready["payload"]["locale"], "en");
    assert_eq!(ready["payload"]["dark"], false);
    assert!(!ready["payload"]["tokens"]
        .as_object()
        .is_none_or(|tokens| tokens.is_empty()));

    runtime.message(
        first_page.clone(),
        envelope(
            "storage.set",
            Some("set-1"),
            Some(serde_json::json!({"key":"probe","value":{"count":7}})),
        ),
    );
    let stored = receive_post(&runtime, "storage.set.ok");
    assert_eq!(stored["reqId"], "set-1");
    assert_eq!(
        fs::read_to_string(root.path().join("wapps/acme.test/.storage.json"))
            .expect("read isolated Wapp storage"),
        "{\n  \"probe\": {\n    \"count\": 7\n  }\n}"
    );

    assert!(runtime.update_context(NativeWappBridgeContext {
        active_connection_id: None,
        locale: "en".to_owned(),
        dark: true,
    }));
    let theme = receive_post(&runtime, "theme.apply");
    assert_eq!(theme["payload"]["dark"], true);
}

#[test]
fn worker_ignores_messages_from_a_previous_page_generation() {
    let root = tempfile::tempdir().expect("isolated bridge data directory");
    let manager = install_wapp(root.path());
    let dependencies = isolated_dependencies(root.path());
    let runtime = NativeWappBridgeRuntime::start(manager, dependencies)
        .expect("start isolated bridge worker");
    assert!(runtime.update_context(NativeWappBridgeContext {
        active_connection_id: None,
        locale: "en".to_owned(),
        dark: false,
    }));
    let old_page = page(1);
    let new_page = page(2);
    runtime.frame_loaded(old_page.clone());
    runtime.frame_loaded(new_page.clone());
    runtime.message(old_page, envelope("wapp.ready", None, None));
    runtime.message(new_page.clone(), envelope("wapp.ready", None, None));

    let ready = receive_post(&runtime, "host.ready");
    assert_eq!(ready["payload"]["apiVersion"], 2);
    assert!(runtime.take_outputs().is_empty());

    runtime.detach(new_page.clone());
    runtime.message(new_page, envelope("wapp.ready", None, None));
    std::thread::sleep(Duration::from_millis(25));
    assert!(runtime.take_outputs().is_empty());
}
