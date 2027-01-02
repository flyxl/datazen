use super::*;
use crate::store::FileConnectionRepository;
use datazen_ui_api::ports::McpPort;
use datazen_ui_api::DesktopAdapter;
use std::path::PathBuf;
use std::sync::Arc;

fn adapter(data_dir: &Path) -> LiveAdapter {
    let repository = Arc::new(
        FileConnectionRepository::open(&data_dir.join("connections.json"))
            .unwrap_or_else(|error| panic!("open isolated connections: {error}")),
    );
    LiveAdapter::with_data_dir(repository, data_dir)
}

fn write_settings(data_dir: &Path, settings: serde_json::Value) -> PathBuf {
    let path = crate::settings::settings_path(data_dir);
    std::fs::write(
        &path,
        serde_json::to_vec_pretty(&settings)
            .unwrap_or_else(|error| panic!("encode isolated settings: {error}")),
    )
    .unwrap_or_else(|error| panic!("write isolated settings: {error}"));
    path
}

#[test]
fn server_settings_persist_as_a_merge_and_read_back() {
    let dir = tempfile::tempdir()
        .unwrap_or_else(|error| panic!("create isolated MCP settings: {error}"));
    let path = write_settings(
        dir.path(),
        serde_json::json!({
            "futureSetting": { "keep": [1, 2] },
            "safeMode": true
        }),
    );
    let mut host = adapter(dir.path());
    let settings = NativeMcpServerSettings {
        http_enabled: false,
        http_port: 43127,
        permission_mode: datazen_ui_api::McpPermissionMode::ReadOnly,
        disabled_tools: vec!["query".into()],
        allowed_connection_ids: vec!["conn-a".into()],
        allowed_databases: vec!["app".into(), "archive".into()],
        allowed_namespaces: vec!["public".into()],
    };

    let saved = host
        .write_native_mcp_server_settings(settings.clone())
        .unwrap_or_else(|error| panic!("save isolated MCP settings: {error}"));
    assert_eq!(saved.settings, settings);
    assert!(!saved.status.running);

    let stored: serde_json::Value = serde_json::from_slice(
        &std::fs::read(&path).unwrap_or_else(|error| panic!("read settings: {error}")),
    )
    .unwrap_or_else(|error| panic!("parse settings: {error}"));
    assert_eq!(stored["futureSetting"]["keep"], serde_json::json!([1, 2]));
    assert_eq!(stored["safeMode"], true);
    assert_eq!(stored["mcpPermissionMode"], "read_only");
    assert_eq!(
        stored["mcpAllowedDatabases"],
        serde_json::json!(["app", "archive"])
    );

    drop(host);
    let reopened = adapter(dir.path());
    assert_eq!(
        reopened
            .read_native_mcp_server_settings()
            .unwrap_or_else(|error| panic!("read back isolated MCP settings: {error}"))
            .settings,
        settings
    );
}

#[test]
fn server_enable_binds_loopback_and_returns_new_token_once() {
    let dir = tempfile::tempdir()
        .unwrap_or_else(|error| panic!("create isolated MCP listener: {error}"));
    write_settings(dir.path(), serde_json::json!({}));
    let mut host = adapter(dir.path());

    let enabled = host
        .set_native_mcp_server_http_enabled(true, 0)
        .unwrap_or_else(|error| panic!("enable isolated MCP listener: {error}"));
    assert!(enabled.status.running);
    assert!(enabled.status.enabled);
    assert_eq!(enabled.status.transport, McpHttpTransport::Http);
    assert!(enabled.status.port.is_some_and(|port| port > 0));
    let token = enabled
        .status
        .token
        .clone()
        .unwrap_or_else(|| panic!("first enable must return the newly generated token"));
    assert_eq!(
        enabled.status.token_last4.as_deref(),
        token.get(token.len() - 4..)
    );
    assert!(enabled.status.token_configured);

    let rotated = host
        .regenerate_native_mcp_server_token()
        .unwrap_or_else(|error| panic!("rotate isolated MCP token: {error}"));
    let replacement = rotated
        .status
        .token
        .as_deref()
        .unwrap_or_else(|| panic!("token rotation returns its new token once"));
    assert_ne!(replacement, token);
    assert_eq!(
        rotated.status.token_last4.as_deref(),
        replacement.get(replacement.len() - 4..)
    );
    assert!(rotated.status.running);

    let disabled = host
        .set_native_mcp_server_http_enabled(false, rotated.settings.http_port)
        .unwrap_or_else(|error| panic!("disable isolated MCP listener: {error}"));
    assert!(!disabled.status.running);
    assert!(!disabled.status.enabled);
}

#[test]
fn applying_port_and_policy_while_running_uses_host_reconfigure_and_readback() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_settings(dir.path(), serde_json::json!({"futureSetting": {"keep": 17}}));
    let mut host = adapter(dir.path());
    let initial = host.set_native_mcp_server_http_enabled(true, 0).unwrap();
    assert!(initial.status.running);
    assert!(initial.status.token.is_some());
    let old_port = initial.status.port.unwrap();

    let occupied = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
    let requested = occupied.local_addr().unwrap().port();
    assert_ne!(old_port, requested);
    let mut changed = initial.settings.clone();
    changed.http_port = requested;
    changed.permission_mode = datazen_ui_api::McpPermissionMode::ReadOnly;
    assert!(host.write_native_mcp_server_settings(changed.clone()).is_err());
    let restored = host.read_native_mcp_server_settings().unwrap();
    assert_eq!(restored.settings, initial.settings);
    assert!(restored.status.running);
    assert!(restored.status.token.is_none());

    drop(occupied);
    let saved = host.write_native_mcp_server_settings(changed.clone()).unwrap();
    assert_eq!(saved.settings, changed);
    assert_eq!(saved.status.configured_port, requested);
    assert_eq!(saved.status.port, Some(requested));
    assert!(saved.status.running);
    assert!(saved.status.token.is_none());
    let document: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(document["futureSetting"]["keep"], 17);
    assert_eq!(document["mcpPermissionMode"], "read_only");
    assert_eq!(document["mcpHttpPort"], requested);
    let disabled = host.set_native_mcp_server_http_enabled(false, requested).unwrap();
    assert!(!disabled.status.running);
    assert!(!disabled.settings.http_enabled);
    assert!(disabled.status.token.is_none());
}

#[test]
fn token_file_snapshot_restores_previous_credential_after_failed_rotation() {
    let dir = tempfile::tempdir()
        .unwrap_or_else(|error| panic!("create isolated MCP token: {error}"));
    let previous = crate::native_mcp::generate_token(dir.path())
        .unwrap_or_else(|error| panic!("generate original isolated token: {error}"));
    let previous_last4 = previous
        .get(previous.len().saturating_sub(4)..)
        .unwrap_or_else(|| panic!("original token has valid ASCII suffix"))
        .to_owned();
    let previous_file = crate::native_mcp::token_file_snapshot(dir.path())
        .unwrap_or_else(|error| panic!("snapshot original isolated token: {error}"));

    let replacement = crate::native_mcp::generate_token(dir.path())
        .unwrap_or_else(|error| panic!("generate replacement isolated token: {error}"));
    assert_ne!(replacement, previous);
    crate::native_mcp::restore_token_file(dir.path(), &previous_file)
        .unwrap_or_else(|error| panic!("restore original isolated token: {error}"));

    assert!(crate::native_mcp::token_configured(dir.path()));
    assert_eq!(
        crate::native_mcp::token_last4(dir.path()).as_deref(),
        Some(previous_last4.as_str())
    );
}

#[test]
fn bind_failure_restores_the_previous_disabled_configuration() {
    let dir = tempfile::tempdir()
        .unwrap_or_else(|error| panic!("create isolated MCP rollback: {error}"));
    write_settings(dir.path(), serde_json::json!({ "mcpHttpPort": 0 }));
    let mut host = adapter(dir.path());
    let occupied = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .unwrap_or_else(|error| panic!("reserve an isolated loopback port: {error}"));
    let port = occupied
        .local_addr()
        .unwrap_or_else(|error| panic!("read reserved loopback port: {error}"))
        .port();

    assert!(host.set_native_mcp_server_http_enabled(true, port).is_err());
    let snapshot = host
        .read_native_mcp_server_settings()
        .unwrap_or_else(|error| panic!("read rolled back MCP settings: {error}"));
    assert!(!snapshot.settings.http_enabled);
    assert_eq!(snapshot.settings.http_port, 0);
    assert!(!snapshot.status.running);
}
