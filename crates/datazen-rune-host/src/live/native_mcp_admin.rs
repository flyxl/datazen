use std::path::Path;

use datazen_ui_api::{
    McpHttpStatus, McpHttpTransport, NativeMcpServerSettings, NativeMcpServerSnapshot,
};

use super::LiveAdapter;

const SETTINGS_ERROR: &str = "MCP settings could not be read or saved.";

fn repository(data_dir: &Path) -> crate::FileSettingsRepository {
    crate::FileSettingsRepository::open(&crate::settings::settings_path(data_dir))
}

fn string_list(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<Vec<String>, String> {
    let Some(value) = object.get(key) else {
        return Ok(Vec::new());
    };
    let values = value.as_array().ok_or(SETTINGS_ERROR)?;
    values
        .iter()
        .map(|value| {
            value
                .as_str()
                .map(str::to_owned)
                .ok_or(SETTINGS_ERROR.into())
        })
        .collect()
}

fn read_settings(data_dir: &Path) -> Result<NativeMcpServerSettings, String> {
    let document = repository(data_dir)
        .strict_document()
        .map_err(|_| SETTINGS_ERROR)?;
    let object = document.as_object().ok_or(SETTINGS_ERROR)?;
    let enabled = object
        .get("mcpHttpEnabled")
        .map(|value| value.as_bool().ok_or(SETTINGS_ERROR))
        .transpose()?
        .unwrap_or(false);
    let port = object
        .get("mcpHttpPort")
        .map(|value| {
            value
                .as_u64()
                .and_then(|port| u16::try_from(port).ok())
                .ok_or(SETTINGS_ERROR)
        })
        .transpose()?
        .unwrap_or(0);
    let permission_mode = object
        .get("mcpPermissionMode")
        .map(|value| serde_json::from_value(value.clone()).map_err(|_| SETTINGS_ERROR.to_owned()))
        .transpose()?
        .unwrap_or(datazen_ui_api::McpPermissionMode::SafeWrite);
    Ok(NativeMcpServerSettings {
        http_enabled: enabled,
        http_port: port,
        permission_mode,
        disabled_tools: string_list(object, "mcpDisabledTools")?,
        allowed_connection_ids: string_list(object, "mcpAllowedConnectionIds")?,
        allowed_databases: string_list(object, "mcpAllowedDatabases")?,
        allowed_namespaces: string_list(object, "mcpAllowedNamespaces")?,
    })
}

fn persist_settings(
    adapter: &LiveAdapter,
    settings: &NativeMcpServerSettings,
) -> Result<(), String> {
    let repository = repository(&adapter.data_dir);
    let mut cache = adapter
        .settings_document
        .lock()
        .map_err(|_| "The settings cache is unavailable.")?;
    let stored = repository
        .update_strict(|object| {
            object.insert("mcpHttpEnabled".into(), settings.http_enabled.into());
            object.insert("mcpHttpPort".into(), settings.http_port.into());
            object.insert(
                "mcpPermissionMode".into(),
                serde_json::to_value(settings.permission_mode).map_err(|_| SETTINGS_ERROR)?,
            );
            object.insert(
                "mcpDisabledTools".into(),
                serde_json::json!(settings.disabled_tools),
            );
            object.insert(
                "mcpAllowedConnectionIds".into(),
                serde_json::json!(settings.allowed_connection_ids),
            );
            object.insert(
                "mcpAllowedDatabases".into(),
                serde_json::json!(settings.allowed_databases),
            );
            object.insert(
                "mcpAllowedNamespaces".into(),
                serde_json::json!(settings.allowed_namespaces),
            );
            Ok(())
        })
        .map_err(|_| SETTINGS_ERROR)?;
    *cache = stored;
    Ok(())
}

fn status(adapter: &LiveAdapter, settings: &NativeMcpServerSettings) -> McpHttpStatus {
    let actual_port = adapter.mcp_listener.as_ref().map(|listener| listener.port);
    let running = actual_port.is_some();
    McpHttpStatus {
        running,
        enabled: settings.http_enabled,
        transport: if running {
            McpHttpTransport::Http
        } else {
            McpHttpTransport::None
        },
        url: actual_port.map(|port| format!("http://127.0.0.1:{port}/mcp")),
        port: actual_port,
        configured_port: settings.http_port,
        token_last4: crate::native_mcp::token_last4(&adapter.data_dir),
        token_configured: crate::native_mcp::token_configured(&adapter.data_dir),
        token: None,
    }
}

fn snapshot(adapter: &LiveAdapter) -> Result<NativeMcpServerSnapshot, String> {
    let settings = read_settings(&adapter.data_dir)?;
    Ok(NativeMcpServerSnapshot {
        status: status(adapter, &settings),
        settings,
    })
}

fn start_listener(adapter: &mut LiveAdapter) -> Result<(), String> {
    adapter.mcp_listener = crate::native_mcp::start(
        adapter.data_dir.clone(),
        adapter.service.clone(),
        adapter.registry.clone(),
        adapter.approvals.clone(),
    )
    .map_err(str::to_owned)?;
    Ok(())
}

fn restore_after_failed_reconfigure(
    adapter: &mut LiveAdapter,
    previous: &NativeMcpServerSettings,
    was_running: bool,
) {
    if persist_settings(adapter, previous).is_err() {
        tracing::error!(target: "datazen_native_host", "Could not restore MCP settings after a listener reconfiguration failed");
    }
    adapter.mcp_listener.take();
    if was_running {
        if let Err(message) = start_listener(adapter) {
            tracing::error!(target: "datazen_native_host", message, "Could not restore the MCP listener after reconfiguration failed");
        }
    }
}

fn restore_after_failed_token_rotation(adapter: &mut LiveAdapter, previous_token: &[u8]) {
    if let Err(message) = crate::native_mcp::restore_token_file(&adapter.data_dir, previous_token) {
        tracing::error!(target: "datazen_native_host", message, "Could not restore the MCP token after listener restart failed");
        return;
    }
    if let Err(message) = start_listener(adapter) {
        tracing::error!(target: "datazen_native_host", message, "Could not restore the MCP listener after token rotation failed");
    }
}

pub(super) fn read(adapter: &LiveAdapter) -> Result<NativeMcpServerSnapshot, String> {
    snapshot(adapter)
}

pub(super) fn write(
    adapter: &mut LiveAdapter,
    settings: NativeMcpServerSettings,
) -> Result<NativeMcpServerSnapshot, String> {
    let previous = read_settings(&adapter.data_dir)?;
    let was_running = adapter.mcp_listener.is_some();
    persist_settings(adapter, &settings)?;
    if was_running || (previous.http_enabled && settings.http_enabled) {
        adapter.mcp_listener.take();
        if let Err(error) = start_listener(adapter) {
            restore_after_failed_reconfigure(adapter, &previous, was_running);
            return Err(error);
        }
    } else if !settings.http_enabled {
        adapter.mcp_listener.take();
    }
    snapshot(adapter)
}

pub(super) fn set_enabled(
    adapter: &mut LiveAdapter,
    enabled: bool,
    port: u16,
) -> Result<NativeMcpServerSnapshot, String> {
    let previous = read_settings(&adapter.data_dir)?;
    let was_running = adapter.mcp_listener.is_some();
    let token = if enabled && !crate::native_mcp::token_configured(&adapter.data_dir) {
        Some(crate::native_mcp::generate_token(&adapter.data_dir).map_err(str::to_owned)?)
    } else {
        None
    };
    let next = NativeMcpServerSettings {
        http_enabled: enabled,
        http_port: port,
        ..previous.clone()
    };
    persist_settings(adapter, &next)?;
    adapter.mcp_listener.take();
    if enabled {
        if let Err(error) = start_listener(adapter) {
            restore_after_failed_reconfigure(adapter, &previous, was_running);
            return Err(error);
        }
    }
    let mut result = snapshot(adapter)?;
    result.status.token = token;
    Ok(result)
}

pub(super) fn regenerate_token(
    adapter: &mut LiveAdapter,
) -> Result<NativeMcpServerSnapshot, String> {
    read_settings(&adapter.data_dir)?;
    let was_running = adapter.mcp_listener.is_some();
    let previous_token = if was_running {
        Some(crate::native_mcp::token_file_snapshot(&adapter.data_dir).map_err(str::to_owned)?)
    } else {
        None
    };
    let token = crate::native_mcp::generate_token(&adapter.data_dir).map_err(str::to_owned)?;
    if was_running {
        adapter.mcp_listener.take();
        if let Err(error) = start_listener(adapter) {
            if let Some(previous_token) = previous_token.as_deref() {
                restore_after_failed_token_rotation(adapter, previous_token);
            }
            return Err(error);
        }
    }
    let mut result = snapshot(adapter)?;
    result.status.token = Some(token);
    Ok(result)
}

#[cfg(test)]
mod tests {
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
}
