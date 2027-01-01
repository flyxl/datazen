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
#[path = "native_mcp_admin/tests.rs"]
mod tests;
