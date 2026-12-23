//! Saved tunnel probes over the shared tunnel use case. The worker alone reads credentials.
use super::*;
use crate::store::{open_delete_store_file, try_catalog_write_lock};
use datazen::shared::error::PortError;
use datazen::tunnel::domain::{KnownHostEntry, KnownHostsRepository};
use datazen_driver_api::{SavedTunnel, SshTunnelConfig};
use datazen_ui_api::NativeTunnelProbeError as ProbeError;
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

pub(crate) struct Selection {
    id: String,
    revision: [u8; 32],
}

impl NativeTunnelFile {
    pub(crate) fn select_probe(&self, ticket: &str) -> Option<Selection> {
        let (id, revision) = self.inspections.lock().ok()?.get(ticket).cloned()?;
        Some(Selection { id, revision })
    }

    fn probe_definition(&self, selection: &Selection) -> Result<SavedTunnel, ProbeError> {
        let rows = self
            .strict_document()
            .map_err(|_| ProbeError::Unavailable)?;
        let row = rows
            .iter()
            .find(|row| row.get("id").and_then(Value::as_str) == Some(&selection.id))
            .ok_or(ProbeError::Changed)?;
        if inspection_digest(row).map_err(|_| ProbeError::Unavailable)? != selection.revision {
            return Err(ProbeError::Changed);
        }
        match summary(row).map_err(|_| ProbeError::Unavailable)?.kind {
            SavedTunnelKind::Ssh => self.unlock_ssh_definition(row),
            SavedTunnelKind::HttpProxy => {
                let mut definition =
                    SavedTunnel::deserialize(row).map_err(|_| ProbeError::Unavailable)?;
                let proxy = self.unlock_http_proxy(row).map_err(|error| match error {
                    Error::Credential => ProbeError::Credential,
                    _ => ProbeError::Unavailable,
                })?;
                definition.http_proxy = Some(proxy);
                Ok(definition)
            }
            SavedTunnelKind::WebSocket => {
                let mut definition =
                    SavedTunnel::deserialize(row).map_err(|_| ProbeError::Unavailable)?;
                definition.websocket =
                    Some(self.unlock_websocket(row).map_err(|error| match error {
                        Error::Credential => ProbeError::Credential,
                        _ => ProbeError::Unavailable,
                    })?);
                Ok(definition)
            }
        }
    }

    pub(super) fn unlock_ssh_definition(&self, row: &Value) -> Result<SavedTunnel, ProbeError> {
        let mut definition = SavedTunnel::deserialize(row).map_err(|_| ProbeError::Unavailable)?;
        if definition.kind != datazen_driver_api::TunnelKind::Ssh {
            return Err(ProbeError::Unavailable);
        }
        let ssh = definition
            .ssh
            .as_mut()
            .filter(|ssh| ssh.enabled)
            .ok_or(ProbeError::Unavailable)?;
        let parent = self.path.parent().ok_or(ProbeError::Unavailable)?;
        let requires_key = needs_key(ssh)
            || ssh
                .jump
                .as_deref()
                .is_some_and(|jump| jump.enabled && needs_key(jump));
        let key = if requires_key {
            Some(
                crate::secrets::load_master_key(parent, self.keys, false)
                    .map_err(|_| ProbeError::Credential)?,
            )
        } else {
            None
        };
        unlock_leg(ssh, key.as_ref())?;
        if let Some(jump) = ssh.jump.as_mut().filter(|jump| jump.enabled) {
            if jump.jump.is_some() {
                return Err(ProbeError::Unavailable);
            }
            unlock_leg(jump, key.as_ref())?;
        }
        Ok(definition)
    }
}

fn needs_key(ssh: &SshTunnelConfig) -> bool {
    match ssh.auth_method.as_str() {
        "password" => ssh.password.is_some(),
        "private_key" => ssh.passphrase.is_some(),
        _ => false,
    }
}

fn unlock_leg(ssh: &mut SshTunnelConfig, key: Option<&[u8; 32]>) -> Result<(), ProbeError> {
    if !authority_host(&ssh.host) || ssh.port == 0 || ssh.username.trim().is_empty() {
        return Err(ProbeError::Unavailable);
    }
    let unlock = |value: Option<String>| {
        value
            .map(|cipher| {
                let key = key.ok_or(ProbeError::Credential)?;
                decrypt_field(&cipher, key).map_err(|_| ProbeError::Credential)
            })
            .transpose()
    };
    match ssh.auth_method.as_str() {
        "password" => {
            ssh.password = unlock(ssh.password.take())?;
            ssh.passphrase = None;
        }
        "private_key" => {
            ssh.passphrase = unlock(ssh.passphrase.take())?;
            ssh.password = None;
        }
        "agent" => {
            ssh.password = None;
            ssh.passphrase = None;
        }
        _ => return Err(ProbeError::Unavailable),
    }
    Ok(())
}

pub(super) struct KnownHosts {
    path: PathBuf,
    snapshot: Mutex<HashMap<String, KnownHostEntry>>,
    write_failed: AtomicBool,
}

impl KnownHosts {
    pub(super) fn write_failed(&self) -> bool {
        self.write_failed.load(Ordering::Relaxed)
    }
}

fn read_known_hosts(path: &Path) -> Result<HashMap<String, KnownHostEntry>, ProbeError> {
    use crate::store::tunnel_dependencies::read_unique_inspection_json;
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(HashMap::new()),
        Err(_) => return Err(ProbeError::TrustStore),
        Ok(_) => (),
    }
    let file = open_delete_store_file(path)
        .map_err(|_| ProbeError::TrustStore)?
        .ok_or(ProbeError::TrustStore)?;
    let raw = read_unique_inspection_json(file).ok_or(ProbeError::TrustStore)?;
    serde_json::from_value(raw).map_err(|_| ProbeError::TrustStore)
}

impl KnownHostsRepository for KnownHosts {
    fn load(&self) -> HashMap<String, KnownHostEntry> {
        self.snapshot
            .lock()
            .map(|entries| entries.clone())
            .unwrap_or_default()
    }

    fn save(&self, entries: &HashMap<String, KnownHostEntry>) -> Result<(), PortError> {
        let persist = || {
            let mut expected = self.snapshot.lock().ok()?;
            // Detect a writer that doesn't use this host's sidecar.
            if read_known_hosts(&self.path).ok()? != *expected {
                return None;
            }
            let mut stage = tempfile::NamedTempFile::new_in(self.path.parent()?).ok()?;
            serde_json::to_writer_pretty(stage.as_file_mut(), entries).ok()?;
            stage.as_file().sync_all().ok()?;
            if read_known_hosts(&self.path).ok()? != *expected {
                return None;
            }
            stage.persist(&self.path).ok()?;
            expected.clone_from(entries);
            Some(())
        };
        persist().ok_or_else(|| {
            self.write_failed.store(true, Ordering::Relaxed);
            PortError::BackendUnavailable("Could not persist the SSH host key.".into())
        })
    }
}

pub(crate) async fn run(
    data_dir: &Path,
    selection: Selection,
    host: String,
    port: u16,
) -> Result<u64, ProbeError> {
    if port == 0 || !authority_host(&host) {
        return Err(ProbeError::InvalidTarget);
    }
    let saved = NativeTunnelFile::new(data_dir).probe_definition(&selection)?;
    async fn probe_transport(
        saved: &SavedTunnel,
        host: &str,
        port: u16,
    ) -> Result<u64, ProbeError> {
        use datazen_driver_api::TunnelKind;
        let started = std::time::Instant::now();
        match saved.kind {
            TunnelKind::HttpProxy => {
                datazen::tunnel::verify_http_proxy_upstream(
                    saved.http_proxy.as_ref().ok_or(ProbeError::Unavailable)?,
                    host,
                    port,
                )
                .await
            }
            TunnelKind::WebSocket => {
                datazen::tunnel::verify_websocket_upstream(
                    saved.websocket.as_ref().ok_or(ProbeError::Unavailable)?,
                    host,
                    port,
                )
                .await
            }
            _ => return Err(ProbeError::Unavailable),
        }
        .map_err(|_| ProbeError::Connection)?;
        Ok(started.elapsed().as_millis() as u64)
    }

    if saved.kind != datazen_driver_api::TunnelKind::Ssh {
        return tokio::time::timeout(
            Duration::from_secs(15),
            probe_transport(&saved, &host, port),
        )
        .await
        .map_err(|_| ProbeError::Timeout)?;
    }
    let (_lock, known_hosts) = known_hosts(data_dir)?;
    let store: Arc<dyn KnownHostsRepository> = known_hosts.clone();
    let elapsed = tokio::time::timeout(
        Duration::from_secs(15),
        datazen::tunnel::application::test_tunnel_definition(saved, &store, &host, port),
    )
    .await
    .map_err(|_| ProbeError::Timeout)?;
    if known_hosts.write_failed() {
        return Err(ProbeError::TrustStore);
    }
    elapsed
        .map(|elapsed| elapsed.as_millis() as u64)
        .map_err(|_| ProbeError::Connection)
}

pub(super) fn known_hosts(data_dir: &Path) -> Result<(std::fs::File, Arc<KnownHosts>), ProbeError> {
    let path = data_dir.join("ssh_known_hosts.json");
    let lock = try_catalog_write_lock(&path).map_err(|_| ProbeError::TrustStore)?;
    let snapshot = read_known_hosts(&path)?;
    let known_hosts = Arc::new(KnownHosts {
        path,
        snapshot: Mutex::new(snapshot),
        write_failed: AtomicBool::new(false),
    });
    Ok((lock, known_hosts))
}
