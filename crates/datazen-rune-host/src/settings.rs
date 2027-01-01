//! The host's settings file (N8): the app-settings document as one JSON
//! file under the data directory, written atomically. The UI's three
//! settings live under its `"ui"` key.
//!
//! The shared half of the repository contract (the typed `SharedSettings`
//! document) is refused, not faked: nothing in the native host reads or
//! writes it yet, and an empty-but-plausible answer would lie about a
//! document that does not exist.

use async_trait::async_trait;
use datazen::settings::domain::{SettingsRepository, SettingsRepositoryError, SharedSettings};
use datazen_ui_api::types::LogLevel;
use std::path::{Path, PathBuf};

#[cfg(unix)]
pub(crate) mod mcp_stdio_edit;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) mod skill_inventory;

#[path = "settings/time_display.rs"]
pub(crate) mod time_display;

pub(crate) fn settings_path(data_dir: &Path) -> PathBuf {
    data_dir.join("settings.json")
}

fn limitations_key(
    tool: datazen_ui_api::native_transfer::MigrationOperation,
) -> Option<&'static str> {
    use datazen_ui_api::native_transfer::MigrationOperation;
    match tool {
        MigrationOperation::DataTransfer => {
            Some(datazen_ui_api::TRANSFER_LIMITATIONS_DISMISSED_KEY)
        }
        MigrationOperation::SchemaDiff => {
            Some(datazen_ui_api::SCHEMA_DIFF_LIMITATIONS_DISMISSED_KEY)
        }
        MigrationOperation::DataSync => None,
    }
}

pub(crate) fn migration_limitations_dismissed(
    data_dir: &Path,
    tool: datazen_ui_api::native_transfer::MigrationOperation,
) -> bool {
    let Some(key) = limitations_key(tool) else {
        return false;
    };
    FileSettingsRepository::open(&settings_path(data_dir))
        .strict_document()
        .is_ok_and(|document| document.get(key).and_then(serde_json::Value::as_str) == Some("1"))
}

pub(crate) fn dismiss_migration_limitations(
    data_dir: &Path,
    tool: datazen_ui_api::native_transfer::MigrationOperation,
) {
    let Some(key) = limitations_key(tool) else {
        return;
    };
    if FileSettingsRepository::open(&settings_path(data_dir))
        .update_strict(|document| {
            document.insert(key.into(), serde_json::Value::String("1".into()));
            Ok(())
        })
        .is_err()
    {
        tracing::warn!(
            tool = tool.as_str(),
            "Could not remember migration limitations dismissal"
        );
    }
}

/// A missing file is fresh; a present file must be a valid JSON object.
/// In particular, whitespace in a real file is not permission to overwrite it.
pub(crate) fn read_log_document(data_dir: &Path) -> Result<serde_json::Value, ()> {
    let bytes = match std::fs::read(settings_path(data_dir)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(serde_json::json!({}));
        }
        Err(_) => return Err(()),
    };
    let document: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| ())?;
    if document.is_object() {
        Ok(document)
    } else {
        Err(())
    }
}

/// Same spelling/default for the startup subscriber and the editable selector.
pub(crate) fn log_level(document: &serde_json::Value) -> LogLevel {
    document
        .get("logLevel")
        .and_then(|v| v.as_str())
        .and_then(LogLevel::from_wire)
        .unwrap_or(LogLevel::Info)
}

pub(crate) fn log_path(document: &serde_json::Value) -> &str {
    document
        .get("logPath")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
}

// Serialize Native settings writers in this process, including separately
// opened repository handles. This does not coordinate independent processes
// or make callers' existing whole-document snapshots a merge transaction.
static APP_SETTINGS_WRITES: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn decode_confirm_dangerous_execution(document: &str) -> Option<bool> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct ConfirmPreference {
        confirm_dangerous_execution: Option<bool>,
    }

    // Serde structs may also accept sequences; the saved app document must
    // be an object. Known duplicate fields and non-booleans fail parsing.
    if !document.trim_start().starts_with('{') {
        return None;
    }
    serde_json::from_str::<ConfirmPreference>(document)
        .ok()?
        .confirm_dangerous_execution
}

pub struct FileSettingsRepository {
    path: PathBuf,
}

impl FileSettingsRepository {
    pub fn open(path: &Path) -> Self {
        Self {
            path: path.to_owned(),
        }
    }

    fn io_error(error: std::io::Error) -> SettingsRepositoryError {
        SettingsRepositoryError::BackendUnavailable(error.to_string())
    }

    /// The document: `{}` when the file is missing (a fresh install has no
    /// settings), the parsed file otherwise. A file that exists but does not
    /// parse is an error — never silently replaced.
    fn document(&self) -> Result<serde_json::Value, SettingsRepositoryError> {
        self.startup_document().map(|(document, _)| document)
    }

    /// Read the authoritative flat app setting while the writer is idle.
    /// Neither the UI mirror nor the Native startup cache is used.
    pub(crate) fn read_confirm_dangerous_execution(&self) -> Option<bool> {
        let _writer = APP_SETTINGS_WRITES.try_lock().ok()?;
        let document = std::fs::read_to_string(&self.path).ok()?;
        decode_confirm_dangerous_execution(&document)
    }

    pub(crate) fn strict_document(&self) -> Result<serde_json::Value, SettingsRepositoryError> {
        self.read_document(false).map(|(document, _)| document)
    }

    /// One boot snapshot supplies both settings display and consumers that
    /// require the strict reader's acceptance. An existing blank file is
    /// still accepted only by the ordinary reader; missing defaults to an
    /// empty object for both routes.
    pub(crate) fn startup_document(
        &self,
    ) -> Result<(serde_json::Value, bool), SettingsRepositoryError> {
        self.read_document(true)
    }

    fn read_document(
        &self,
        allow_blank: bool,
    ) -> Result<(serde_json::Value, bool), SettingsRepositoryError> {
        match std::fs::read_to_string(&self.path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok((serde_json::json!({}), true)),
            Err(error) => Err(Self::io_error(error)),
            Ok(text) if allow_blank && text.trim().is_empty() => Ok((serde_json::json!({}), false)),
            Ok(text) => serde_json::from_str(&text)
                .map(|document| (document, true))
                .map_err(|error| {
                    SettingsRepositoryError::BackendUnavailable(format!(
                        "parse {}: {error}",
                        self.path.display()
                    ))
                }),
        }
    }

    fn lock_writes() -> Result<std::sync::MutexGuard<'static, ()>, SettingsRepositoryError> {
        APP_SETTINGS_WRITES.lock().map_err(|_| {
            SettingsRepositoryError::BackendUnavailable("Native settings writer unavailable".into())
        })
    }

    /// Update only owned fields on the latest valid document; no cached or
    /// malformed snapshot can be committed by this route.
    pub(crate) fn update_strict(
        &self,
        edit: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>) -> Result<(), &'static str>,
    ) -> Result<serde_json::Value, SettingsRepositoryError> {
        self.update_strict_if_changed(|object| edit(object).map(|()| true))
    }

    /// Like `update_strict`, but a validated no-op leaves the original file
    /// (including its identity and formatting) untouched.
    pub(crate) fn update_strict_if_changed(
        &self,
        edit: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>) -> Result<bool, &'static str>,
    ) -> Result<serde_json::Value, SettingsRepositoryError> {
        let _writer = Self::lock_writes()?;
        let mut next = self.strict_document()?;
        let object = next.as_object_mut().ok_or_else(|| {
            SettingsRepositoryError::BackendUnavailable("The settings file is not an object".into())
        })?;
        if edit(object)
            .map_err(|message| SettingsRepositoryError::BackendUnavailable(message.into()))?
        {
            self.persist(&next)?;
        }
        Ok(next)
    }

    /// Write atomically: a sibling temporary file, then rename.
    fn persist(&self, document: &serde_json::Value) -> Result<(), SettingsRepositoryError> {
        let text = serde_json::to_string_pretty(document).map_err(|error| {
            SettingsRepositoryError::BackendUnavailable(format!("serialize the settings: {error}"))
        })?;
        let temp = self.path.with_extension("json.tmp");
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(Self::io_error)?;
        }
        std::fs::write(&temp, text).map_err(Self::io_error)?;
        std::fs::rename(&temp, &self.path).map_err(Self::io_error)?;
        Ok(())
    }
}

#[async_trait]
impl SettingsRepository for FileSettingsRepository {
    async fn read_settings(&self) -> Result<SharedSettings, SettingsRepositoryError> {
        // The native host has no shared-settings document yet; refusing is
        // the honest answer (the UI's settings live in the app half).
        Err(SettingsRepositoryError::BackendUnavailable(
            "the native host stores no shared settings document".into(),
        ))
    }

    async fn write_settings(
        &self,
        _settings: SharedSettings,
    ) -> Result<SharedSettings, SettingsRepositoryError> {
        Err(SettingsRepositoryError::BackendUnavailable(
            "the native host stores no shared settings document".into(),
        ))
    }

    async fn read_app_settings(&self) -> Result<serde_json::Value, SettingsRepositoryError> {
        self.document()
    }

    async fn write_app_settings(
        &self,
        settings: serde_json::Value,
    ) -> Result<serde_json::Value, SettingsRepositoryError> {
        let _writer = Self::lock_writes()?;
        self.persist(&settings)?;
        Ok(settings)
    }
}

#[cfg(test)]
mod tests;

/// Load only the metadata native can safely describe. This path never starts a client
/// or reads from the startup fallback when the actual document is unreadable.
pub(crate) fn read_mcp_client_inventory(
    data_dir: &Path,
) -> Result<datazen_ui_api::NativeMcpClientInventory, datazen_ui_api::NativeMcpClientInventoryError>
{
    use datazen_ui_api::NativeMcpClientInventoryError as Error;
    let bytes = match std::fs::read(settings_path(data_dir)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => b"{}".to_vec(),
        Err(_) => return Err(Error::UnreadableSettings),
    };
    // Validate the syntax separately from the inventory shape. Decoding the
    // inventory via a Map would discard duplicates before validation.
    let shape: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|_| Error::UnreadableSettings)?;
    if !shape.is_object() {
        return Err(Error::InvalidInventory);
    }

    #[derive(serde::Deserialize)]
    struct Server {
        id: String,
        name: String,
    }

    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct SettingsInventory {
        #[serde(default)]
        mcp_client_servers: Vec<Server>,
    }

    use datazen_ui_api::{
        NativeMcpClientInventory, NativeMcpRuntimeSupport, SavedMcpClientSummary,
    };
    if shape
        .get("mcpClientServers")
        .and_then(|value| value.as_array())
        .is_some_and(|rows| rows.iter().any(|row| !row.is_object()))
    {
        return Err(Error::InvalidInventory);
    }
    let inventory =
        serde_json::from_slice::<SettingsInventory>(&bytes).map_err(|_| Error::InvalidInventory)?;
    if inventory.mcp_client_servers.len() > 1024 {
        return Err(Error::InvalidInventory);
    }
    let mut saved = Vec::new();
    let mut ids = std::collections::HashSet::new();
    for Server { id, name } in inventory.mcp_client_servers {
        if id.is_empty()
            || id.len() > 128
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            || name.trim().is_empty()
            || name.len() > 512
            || name.contains("://")
            || name.chars().any(char::is_control)
            || !ids.insert(id.clone())
        {
            return Err(Error::InvalidInventory);
        }
        saved.push(SavedMcpClientSummary {
            id,
            display_name: name,
        });
    }
    Ok(NativeMcpClientInventory {
        saved,
        runtime: NativeMcpRuntimeSupport::Unsupported,
    })
}

pub(crate) fn read_native_mcp_client_configs(
    data_dir: &Path,
) -> Result<Vec<datazen_ui_api::McpServerConfig>, datazen_ui_api::NativeMcpClientInventoryError> {
    use datazen_ui_api::NativeMcpClientInventoryError as Error;
    let document = FileSettingsRepository::open(&settings_path(data_dir))
        .strict_document()
        .map_err(|_| Error::UnreadableSettings)?;
    if !document.is_object() {
        return Err(Error::InvalidInventory);
    }
    let configs: Vec<datazen_ui_api::McpServerConfig> = match document.get("mcpClientServers") {
        Some(value) => {
            serde_json::from_value(value.clone()).map_err(|_| Error::InvalidInventory)?
        }
        None => Vec::new(),
    };
    validate_native_mcp_client_configs(&configs)?;
    Ok(configs)
}

pub(crate) fn save_native_mcp_client_configs(
    data_dir: &Path,
    configs: Vec<datazen_ui_api::McpServerConfig>,
) -> Result<(), datazen_ui_api::NativeMcpClientInventoryError> {
    use datazen_ui_api::NativeMcpClientInventoryError as Error;
    validate_native_mcp_client_configs(&configs)?;
    FileSettingsRepository::open(&settings_path(data_dir))
        .update_strict(|document| {
            let value = serde_json::to_value(configs).map_err(|_| "Invalid MCP client settings")?;
            document.insert("mcpClientServers".into(), value);
            Ok(())
        })
        .map(|_| ())
        .map_err(|_| Error::UnreadableSettings)
}

pub(crate) fn read_native_mcp_client_config(
    data_dir: &Path,
    id: &str,
) -> Result<datazen_ui_api::McpServerConfig, String> {
    read_native_mcp_client_configs(data_dir)
        .map_err(|_| "Could not read saved MCP client settings.".to_owned())?
        .into_iter()
        .find(|config| config.id == id)
        .ok_or_else(|| "The saved MCP server no longer exists.".to_owned())
}

fn validate_native_mcp_client_configs(
    configs: &[datazen_ui_api::McpServerConfig],
) -> Result<(), datazen_ui_api::NativeMcpClientInventoryError> {
    use datazen::mcp::domain::client_config::{is_valid_mcp_server_id, validate_mcp_spawn_command};
    use datazen_ui_api::{McpServerTransport, NativeMcpClientInventoryError as Error};
    let valid_name = |name: &str| {
        !name.trim().is_empty()
            && name.len() <= 512
            && !name.contains("://")
            && !name.chars().any(char::is_control)
    };
    if configs.len() > 1024 {
        return Err(Error::InvalidInventory);
    }
    let mut ids = std::collections::HashSet::new();
    for config in configs {
        let command = config.command.as_deref().ok_or(Error::InvalidInventory)?;
        if !is_valid_mcp_server_id(&config.id)
            || config.id.len() > 128
            || !ids.insert(config.id.as_str())
            || !valid_name(&config.name)
            || config.transport != McpServerTransport::Stdio
            || command.is_empty()
            || command.len() > 4096
            || command.chars().any(char::is_control)
            || validate_mcp_spawn_command(command).is_err()
            || config.args.as_ref().is_some_and(|args| {
                args.len() > 256
                    || args
                        .iter()
                        .any(|arg| arg.len() > 8192 || arg.contains('\0'))
            })
            || config.env.as_ref().is_some_and(|env| {
                env.len() > 256
                    || env.iter().any(|(key, value)| {
                        key.is_empty()
                            || key.contains('=')
                            || key.chars().any(char::is_control)
                            || key.len() > 256
                            || value.len() > 8192
                            || value.contains('\0')
                    })
            })
        {
            return Err(Error::InvalidInventory);
        }
    }
    Ok(())
}

#[cfg(test)]
mod native_mcp_client_settings_tests;

#[cfg(test)]
mod mcp_inventory_tests;
