use super::*;
use crate::{FileConnectionRepository, LiveAdapter};
use std::fs;

fn page(reload_nonce: u32) -> WappPageIdentity {
    WappPageIdentity {
        tab_key: "acme.test:main".into(),
        wapp_id: "acme.test".into(),
        reload_nonce,
    }
}

fn manager_with_wapp(
    root: &std::path::Path,
    permissions: &[&str],
    enabled: bool,
) -> Arc<WappManager> {
    let wapps = root.join("wapps");
    let app = wapps.join("acme.test");
    fs::create_dir_all(&app).expect("create Wapp fixture directory");
    let manifest = serde_json::json!({
        "id": "acme.test",
        "name": "Session Test",
        "version": "1.0.0",
        "apiVersion": 2,
        "entry": "index.html",
        "permissions": permissions,
        "contributes": {"pages": [{"id": "main", "title": "Main"}], "themes": []}
    });
    fs::write(
        app.join("manifest.json"),
        serde_json::to_vec(&manifest).expect("encode fixture manifest"),
    )
    .expect("write fixture manifest");
    fs::write(
        app.join("index.html"),
        b"<!doctype html><title>test</title>",
    )
    .expect("write fixture page");
    if enabled {
        fs::write(app.join(".enabled"), b"1\n").expect("enable fixture Wapp");
    }
    let manager = Arc::new(WappManager::new(wapps));
    assert_eq!(manager.load_from_disk(), 1);
    manager
}

#[test]
fn registering_a_stateful_session_requires_an_enabled_wapp_with_both_permissions() {
    let root = tempfile::tempdir().expect("isolated Wapp data directory");
    let repository = Arc::new(FileConnectionRepository::for_startup(
        &root.path().join("connections.json"),
    ));
    let dependencies =
        LiveAdapter::with_data_dir(repository, root.path()).wapp_bridge_dependencies();
    let (output, _receiver) = mpsc::channel();
    let approvals = Arc::new(Mutex::new(HashMap::new()));
    let missing_permission_root = root.path().join("missing-permission");
    let disabled_root = root.path().join("disabled");
    fs::create_dir_all(&missing_permission_root).expect("create missing-permission root");
    fs::create_dir_all(&disabled_root).expect("create disabled-Wapp root");

    let missing_permission = NativeWappSessions::new(
        manager_with_wapp(&missing_permission_root, &["command:invoke"], true),
        dependencies.clone(),
        output.clone(),
        Arc::clone(&approvals),
    );
    assert!(missing_permission.register("acme.test").is_err());

    let disabled = NativeWappSessions::new(
        manager_with_wapp(
            &disabled_root,
            &["command:invoke", "session:stateful"],
            false,
        ),
        dependencies,
        output,
        approvals,
    );
    assert!(disabled.register("acme.test").is_err());
}

#[test]
fn approval_is_bound_to_wapp_tab_and_reload_generation() {
    let approvals = Arc::new(Mutex::new(HashMap::new()));
    let (output_tx, output_rx) = mpsc::channel();
    let requested_page = page(4);
    let worker_approvals = Arc::clone(&approvals);
    let worker_page = requested_page.clone();
    let worker = std::thread::spawn(move || {
        request_session_approval(
            &worker_approvals,
            &output_tx,
            &worker_page,
            "connection-test",
            "isolated_db",
            Some("public"),
        )
    });
    let output = output_rx
        .recv_timeout(Duration::from_secs(1))
        .expect("approval prompt should reach the UI event channel");
    let NativeWappBridgeOutput::SessionApprovalRequired {
        request_id,
        page,
        schema,
        ..
    } = output
    else {
        panic!("expected approval request output");
    };
    assert_eq!(page, requested_page);
    assert_eq!(schema.as_deref(), Some("public"));
    assert!(!respond_session_approval(
        &approvals,
        &request_id,
        &requested_page.tab_key,
        "acme.other",
        requested_page.reload_nonce,
        true,
    ));
    assert!(!respond_session_approval(
        &approvals,
        &request_id,
        &requested_page.tab_key,
        &requested_page.wapp_id,
        requested_page.reload_nonce + 1,
        true,
    ));
    assert!(respond_session_approval(
        &approvals,
        &request_id,
        &requested_page.tab_key,
        &requested_page.wapp_id,
        requested_page.reload_nonce,
        true,
    ));
    assert!(worker
        .join()
        .expect("approval worker should finish")
        .is_ok());
}

#[test]
fn reloading_page_denies_pending_approval() {
    let approvals = Arc::new(Mutex::new(HashMap::new()));
    let (output_tx, output_rx) = mpsc::channel();
    let requested_page = page(9);
    let worker_approvals = Arc::clone(&approvals);
    let worker_page = requested_page.clone();
    let worker = std::thread::spawn(move || {
        request_session_approval(
            &worker_approvals,
            &output_tx,
            &worker_page,
            "connection-test",
            "isolated_db",
            Some("public"),
        )
    });
    let output = output_rx
        .recv_timeout(Duration::from_secs(1))
        .expect("approval prompt should reach the UI event channel");
    let NativeWappBridgeOutput::SessionApprovalRequired { request_id, .. } = output else {
        panic!("expected approval request output");
    };
    cancel_session_approvals_for_tab(&approvals, &requested_page.tab_key);
    assert!(worker
        .join()
        .expect("approval worker should finish")
        .is_err());
    assert!(!respond_session_approval(
        &approvals,
        &request_id,
        &requested_page.tab_key,
        &requested_page.wapp_id,
        requested_page.reload_nonce,
        true,
    ));
}
