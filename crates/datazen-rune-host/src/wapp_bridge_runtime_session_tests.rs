use super::{
    NativeWappBridgeContext, NativeWappBridgeOutput, NativeWappBridgeRuntime, WappPageIdentity,
};
use crate::{FileConnectionRepository, LiveAdapter};
use datazen::connection::application::ConnectionService;
use datazen::workspace_apps::manager::WappManager;
use datazen_driver_api::{ConnectionConfig, SslMode};
use serde_json::{json, Value};
use std::{fs, sync::Arc, time::Duration};

fn install_session_wapp(root: &std::path::Path) -> Arc<WappManager> {
    let wapps = root.join("wapps");
    let dir = wapps.join("acme.session-test");
    fs::create_dir_all(&dir).expect("create isolated Wapp directory");
    fs::write(
        dir.join("manifest.json"),
        br#"{"id":"acme.session-test","name":"Session Test","version":"1.0.0","apiVersion":2,"entry":"index.html","permissions":["command:invoke","session:stateful"],"contributes":{"pages":[{"id":"main","title":"Main"}],"themes":[]}}"#,
    )
    .expect("write isolated Wapp manifest");
    fs::write(
        dir.join("index.html"),
        b"<!doctype html><title>test</title>",
    )
    .expect("write isolated Wapp entry");
    fs::write(dir.join(".enabled"), b"1\n").expect("enable isolated Wapp");
    let manager = Arc::new(WappManager::new(wapps));
    assert_eq!(manager.load_from_disk(), 1);
    manager
}

fn page() -> WappPageIdentity {
    WappPageIdentity {
        tab_key: "acme.session-test:main".to_owned(),
        wapp_id: "acme.session-test".to_owned(),
        reload_nonce: 1,
    }
}

fn envelope(kind: &str, req_id: &str, payload: Value) -> Value {
    json!({
        "ch": datazen_ui_api::BRIDGE_CHANNEL,
        "type": kind,
        "reqId": req_id,
        "target": "host",
        "payload": payload,
    })
}

fn session_envelope(kind: &str, req_id: &str, payload: Value, nonce: &str) -> Value {
    let mut message = envelope(kind, req_id, payload);
    message["instanceNonce"] = json!(nonce);
    message
}

fn response(runtime: &NativeWappBridgeRuntime, expected_type: &str) -> Value {
    let mut received = Vec::new();
    loop {
        let output = runtime
            .output
            .recv_timeout(Duration::from_secs(5))
            .unwrap_or_else(|_| {
                panic!("bridge response {expected_type} should arrive; received {received:?}")
            });
        match output {
            NativeWappBridgeOutput::PostMessage { message, .. }
                if message["type"] == expected_type =>
            {
                return message;
            }
            NativeWappBridgeOutput::PostMessage { message, .. } => {
                received.push(message["type"].as_str().unwrap_or("unknown").to_owned());
            }
            NativeWappBridgeOutput::Notification { .. }
            | NativeWappBridgeOutput::SessionApprovalRequired { .. } => {}
        }
    }
}

fn response_or_error(
    runtime: &NativeWappBridgeRuntime,
    expected_type: &str,
    error_type: &str,
) -> Value {
    let mut received = Vec::new();
    loop {
        let output = runtime.output.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| {
            panic!(
                "bridge response {expected_type} or {error_type} should arrive; received {received:?}"
            )
        });
        match output {
            NativeWappBridgeOutput::PostMessage { message, .. }
                if message["type"] == expected_type || message["type"] == error_type =>
            {
                return message;
            }
            NativeWappBridgeOutput::PostMessage { message, .. } => {
                received.push(message["type"].as_str().unwrap_or("unknown").to_owned());
            }
            NativeWappBridgeOutput::Notification { .. }
            | NativeWappBridgeOutput::SessionApprovalRequired { .. } => {}
        }
    }
}

#[test]
#[ignore = "requires the isolated PostgreSQL cluster configured by DATAZEN_WAPP_TEST_POSTGRES_PORT"]
fn approved_session_runs_query_reports_receipt_and_closes() {
    let port = std::env::var("DATAZEN_WAPP_TEST_POSTGRES_PORT")
        .expect("isolated PostgreSQL port is required")
        .parse::<u16>()
        .expect("isolated PostgreSQL port must be numeric");
    let root = tempfile::tempdir().expect("isolated Wapp data directory");
    let repository = Arc::new(FileConnectionRepository::for_startup(
        &root.path().join("connections.json"),
    ));
    let service = ConnectionService::new(
        Arc::clone(&repository) as Arc<dyn datazen::connection::domain::ConnectionRepository>
    );
    let connection = ConnectionConfig {
        id: "wapp-isolated-postgres".to_owned(),
        name: "Isolated Wapp PostgreSQL".to_owned(),
        database_type: "postgresql".into(),
        host: Some("127.0.0.1".to_owned()),
        port: Some(port),
        database: Some("postgres".to_owned()),
        schema: Some("public".to_owned()),
        username: Some("postgres".to_owned()),
        password: None,
        ssl_mode: SslMode::default(),
        connection_timeout: 5,
        max_pool_size: 1,
        ssh_tunnel: None,
        tunnel_kind: None,
        tunnel_id: None,
        http_proxy_tunnel: None,
        websocket_tunnel: None,
        color_tag: None,
        group: None,
        last_connected_at: None,
        server_version: None,
        options: None,
        read_only: false,
        pinned: false,
    };
    let setup = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("create setup runtime");
    setup
        .block_on(service.insert_new(&crate::host_connection_scope(), connection))
        .expect("save isolated PostgreSQL profile");
    let manager = install_session_wapp(root.path());
    let dependencies =
        LiveAdapter::with_data_dir(repository, root.path()).wapp_bridge_dependencies();
    let runtime = NativeWappBridgeRuntime::start(manager, dependencies)
        .expect("start isolated Wapp bridge worker");
    let page = page();
    assert!(runtime.update_context(NativeWappBridgeContext {
        active_connection_id: Some("wapp-isolated-postgres".to_owned()),
        locale: "en".to_owned(),
        dark: false,
    }));
    runtime.frame_loaded(page.clone());
    runtime.message(page.clone(), envelope("wapp.ready", "ready", json!({})));
    let ready = response(&runtime, "host.ready");
    let nonce = ready["payload"]["instanceNonce"]
        .as_str()
        .expect("handshake should return a per-document nonce")
        .to_owned();

    runtime.message(
        page.clone(),
        session_envelope(
            "session.open",
            "open-denied",
            json!({
                "connectionId":"wapp-isolated-postgres",
                "database":"datazen_wapp_test",
                "schema":"public"
            }),
            &nonce,
        ),
    );
    let denied = loop {
        match runtime
            .output
            .recv_timeout(Duration::from_secs(5))
            .expect("session approval prompt should arrive")
        {
            NativeWappBridgeOutput::SessionApprovalRequired {
                request_id,
                page: requested_page,
                ..
            } => break (request_id, requested_page),
            NativeWappBridgeOutput::PostMessage { .. }
            | NativeWappBridgeOutput::Notification { .. } => {}
        }
    };
    assert_eq!(denied.1, page);
    assert!(runtime.respond_session_approval(
        &denied.0,
        &page.tab_key,
        &page.wapp_id,
        page.reload_nonce,
        false,
    ));
    response(&runtime, "session.open.err");

    runtime.message(
        page.clone(),
        session_envelope(
            "session.open",
            "open-approved",
            json!({
                "connectionId":"wapp-isolated-postgres",
                "database":"datazen_wapp_test",
                "schema":"public"
            }),
            &nonce,
        ),
    );
    let approved = loop {
        match runtime
            .output
            .recv_timeout(Duration::from_secs(5))
            .expect("session approval prompt should arrive")
        {
            NativeWappBridgeOutput::SessionApprovalRequired {
                request_id,
                page: requested_page,
                ..
            } => break (request_id, requested_page),
            NativeWappBridgeOutput::PostMessage { .. }
            | NativeWappBridgeOutput::Notification { .. } => {}
        }
    };
    assert_eq!(approved.1, page);
    assert!(runtime.respond_session_approval(
        &approved.0,
        &page.tab_key,
        &page.wapp_id,
        page.reload_nonce,
        true,
    ));
    let opened = response(&runtime, "session.open.ok");
    let reference = opened["payload"]["reference"]
        .as_str()
        .expect("open receipt should contain a session reference")
        .to_owned();

    runtime.message(
        page.clone(),
        session_envelope(
            "session.use",
            "query",
            json!({
                "reference": reference,
                "command":"query",
                "input":{"sql":"SELECT 41 + 1 AS answer"}
            }),
            &nonce,
        ),
    );
    let used = response(&runtime, "session.use.ok");
    assert!(
        used["payload"].to_string().contains("42"),
        "query response did not contain the expected result: {}",
        used["payload"]
    );
    let execution_id = used["payload"]["executionId"]
        .as_str()
        .expect("execution result should contain its receipt id")
        .to_owned();

    runtime.message(
        page.clone(),
        session_envelope(
            "session.receipt",
            "receipt",
            json!({"executionId": execution_id}),
            &nonce,
        ),
    );
    let receipt = response(&runtime, "session.receipt.ok");
    assert!(receipt["payload"].to_string().contains("42"));

    runtime.message(
        page.clone(),
        session_envelope(
            "session.use",
            "failed-query",
            json!({
                "reference": reference,
                "command":"query",
                "input":{"sql":"SELECT 1 / 0 AS answer"}
            }),
            &nonce,
        ),
    );
    let failed = response_or_error(&runtime, "session.use.ok", "session.use.err");
    assert_eq!(
        failed["type"], "session.use.ok",
        "driver failure should return a receipt: {failed}"
    );
    assert_eq!(failed["payload"]["state"], "failed");
    assert!(!failed["payload"]["errorCode"].is_null());
    assert!(failed["payload"]["rows"]
        .as_array()
        .is_some_and(Vec::is_empty));

    runtime.message(
        page.clone(),
        session_envelope(
            "session.close",
            "close",
            json!({"reference": reference}),
            &nonce,
        ),
    );
    response(&runtime, "session.close.ok");
    runtime.message(
        page.clone(),
        session_envelope(
            "session.use",
            "use-after-close",
            json!({
                "reference": reference,
                "command":"query",
                "input":{"sql":"SELECT 1"}
            }),
            &nonce,
        ),
    );
    response(&runtime, "session.use.err");
    runtime.detach(page);
}
