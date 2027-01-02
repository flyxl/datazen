
pub(crate) mod connection_edit;
pub(crate) mod connection_rename;
#[cfg(test)]
mod credential_tests;
mod credentials;
mod disk;
mod driver_metadata;
pub mod folders;
mod inline_tunnel_credentials;
#[cfg(unix)]
pub(crate) mod kv_recent;
mod record;
pub(crate) mod saved_delete;
#[cfg(unix)]
pub(crate) mod tunnel_dependencies;
#[cfg(unix)]
pub(crate) mod tunnel_unbind;
#[cfg(unix)]
pub(crate) use disk::{open_delete_store_file, try_catalog_write_lock};
use record::StoredConnection;

use async_trait::async_trait;
use datazen::connection::domain::{
    ConnectionRepository, ConnectionRepositoryError, ConnectionScope,
};
use datazen_driver_api::ConnectionConfig;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct StoreFile {
    #[serde(default)]
    connections: Vec<StoredConnection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    groups: Option<Vec<String>>,
    #[serde(flatten)]
    extra: serde_json::Map<String, serde_json::Value>,
}

#[cfg(test)]
use crate::host_connection_scope as desktop_scope;

pub struct FileConnectionRepository {
    path: PathBuf,
    key: Mutex<Option<[u8; 32]>>,
    load_key: fn(&Path, bool) -> Result<[u8; 32], String>,
}

impl std::fmt::Debug for FileConnectionRepository {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileConnectionRepository")
            .finish_non_exhaustive()
    }
}

impl FileConnectionRepository {
    pub fn open(path: &Path) -> Result<Self, String> {
        StoreFile::read(path).map_err(|error| error.to_string())?;
        Ok(Self::for_startup(path))
    }

    pub fn for_startup(path: &Path) -> Self {
        Self {
            path: path.to_owned(),
            key: Mutex::new(None),
            load_key: |dir, allow_create| {
                crate::secrets::load_master_key(
                    dir,
                    crate::secrets::resolve_key_backend(),
                    allow_create,
                )
            },
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn uses_connection_store(&self, expected: &Path) -> bool {
        self.path.as_os_str() == expected.as_os_str()
    }

    fn update(
        &self,
        change: impl FnOnce(&mut StoreFile) -> Result<bool, ConnectionRepositoryError>,
    ) -> Result<(), ConnectionRepositoryError> {
        self.transaction(|store| Ok(((), change(store)?)))
    }
}

fn check_scope(scope: &ConnectionScope) -> Result<(), ConnectionRepositoryError> {
    if scope.organization_id() == crate::host_request_context().organization_id.as_str() {
        Ok(())
    } else {
        Err(ConnectionRepositoryError::BackendUnavailable(
            "out of the desktop scope".into(),
        ))
    }
}

#[async_trait]
impl ConnectionRepository for FileConnectionRepository {
    async fn list(
        &self,
        scope: &ConnectionScope,
    ) -> Result<Vec<ConnectionConfig>, ConnectionRepositoryError> {
        check_scope(scope)?;
        self.read_connections(None)
    }

    async fn get(
        &self,
        scope: &ConnectionScope,
        connection_id: &str,
    ) -> Result<Option<ConnectionConfig>, ConnectionRepositoryError> {
        check_scope(scope)?;
        Ok(self
            .read_connections(Some(connection_id))?
            .into_iter()
            .next())
    }

    async fn save(
        &self,
        scope: &ConnectionScope,
        config: ConnectionConfig,
    ) -> Result<(), ConnectionRepositoryError> {
        check_scope(scope)?;
        self.save_config(config)
    }

    async fn insert_new(
        &self,
        scope: &ConnectionScope,
        config: ConnectionConfig,
    ) -> Result<(), ConnectionRepositoryError> {
        check_scope(scope)?;
        self.transaction(|state| {
            if config.id.is_empty()
                || state
                    .connections
                    .iter()
                    .any(|row| row.config().id == config.id)
            {
                return Err(ConnectionRepositoryError::BackendUnavailable(
                    "fresh connection identity is unavailable".into(),
                ));
            }
            self.save_config_into(state, config)?;
            Ok(((), true))
        })
    }

    async fn delete(
        &self,
        scope: &ConnectionScope,
        connection_id: &str,
    ) -> Result<(), ConnectionRepositoryError> {
        check_scope(scope)?;
        self.update(|state| {
            let before = state.connections.len();
            state
                .connections
                .retain(|row| row.config().id != connection_id);
            Ok(state.connections.len() != before)
        })
    }

    async fn reorder(
        &self,
        scope: &ConnectionScope,
        ordered_ids: Vec<String>,
    ) -> Result<(), ConnectionRepositoryError> {
        check_scope(scope)?;
        self.update(|state| {
            let mut ordered = Vec::with_capacity(state.connections.len());
            for id in &ordered_ids {
                if let Some(index) = state
                    .connections
                    .iter()
                    .position(|row| &row.config().id == id)
                {
                    ordered.push(state.connections.remove(index));
                }
            }
            ordered.append(&mut state.connections);
            state.connections = ordered;
            Ok(true)
        })
    }

    async fn touch_last_connected_at(
        &self,
        scope: &ConnectionScope,
        connection_id: &str,
    ) -> Result<(), ConnectionRepositoryError> {
        check_scope(scope)?;
        self.update(|state| {
            let Some(row) = state
                .connections
                .iter_mut()
                .find(|row| row.config().id == connection_id)
            else {
                return Ok(false);
            };
            row.set_last_connected_at(chrono::Utc::now().to_rfc3339());
            Ok(true)
        })
    }

    async fn groups(
        &self,
        scope: &ConnectionScope,
    ) -> Result<Vec<String>, ConnectionRepositoryError> {
        check_scope(scope)?;
        let state = StoreFile::read(&self.path)?;
        let mut groups = state.groups.unwrap_or_default();
        for row in &state.connections {
            if let Some(group) = &row.config().group {
                if !groups.contains(group) {
                    groups.push(group.clone());
                }
            }
        }
        Ok(groups)
    }

    async fn save_groups(
        &self,
        scope: &ConnectionScope,
        groups: Vec<String>,
    ) -> Result<(), ConnectionRepositoryError> {
        check_scope(scope)?;
        self.update(|state| {
            state.groups = Some(groups);
            Ok(true)
        })
    }
}

#[cfg(test)]
pub(crate) mod test_support;

#[cfg(test)]
mod tests;
