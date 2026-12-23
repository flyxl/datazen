//! Native file adapter for saved tunnel definitions. Its JSON records use
//! the existing saved-tunnel contract; other records and untouched fields
//! survive edits verbatim at the value level. No transport is opened here.
use std::{
    collections::HashSet,
    fs::{self, OpenOptions},
    io::ErrorKind,
    path::{Path, PathBuf},
};

use datazen::connection_import::{decrypt_field, encrypt_field};
use datazen_ui_api::{
    types::SavedTunnelSummary, HttpProxyTunnelConfig, NativeHttpProxyDefinition,
    NativeTunnelPassword, NativeTunnelStoreError as Error, SavedTunnelKind,
};
use serde::Deserialize;
use serde_json::{Map, Value};

#[path = "live_tunnels_route.rs"]
pub(crate) mod route;

/// Operations that do not own a tunnel lease must fail before opening a driver.
pub(crate) fn require_direct_native_connection(
    config: &datazen_driver_api::ConnectionConfig,
) -> Result<(), &'static str> {
    if route::requires_forwarding(config) {
        return Err("This operation cannot open the configured tunnel.");
    }
    Ok(())
}

/// A preflight bound to the exact persisted profile and proxy catalog row.
/// It carries the original upstream verification authority, never secrets.
/// Not a lease: it must not authorize connecting or rewriting a host.
#[allow(dead_code)] // consumed by the future continuously driven opener
pub(crate) struct SavedHttpProxyOpenPlan {
    pub(crate) profile_id: String,
    pub(crate) tunnel_id: String,
    pub(crate) upstream_host: String,
    pub(crate) upstream_port: u16,
    pub(crate) database_tls: datazen_driver_api::SslMode,
    pub(crate) proxy_host: String,
    pub(crate) proxy_port: u16,
    pub(crate) proxy_scheme: datazen_ui_api::HttpProxyScheme,
}

#[cfg(unix)]
#[path = "live_tunnels_ssh_agent.rs"]
mod ssh_agent;

#[cfg(unix)]
#[path = "live_tunnels_websocket.rs"]
mod websocket;

#[cfg(unix)]
#[path = "live_tunnels_delete.rs"]
mod deletion;

#[cfg(unix)]
#[path = "live_tunnels_probe.rs"]
pub(crate) mod probe;

fn authority_host(host: &str) -> bool {
    if host.parse::<std::net::IpAddr>().is_ok() {
        return true;
    }
    let dns = host.strip_suffix('.').unwrap_or(host);
    !dns.is_empty()
        && dns.len() <= 253
        && dns.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label.as_bytes()[0].is_ascii_alphanumeric()
                && label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

pub(crate) struct NativeTunnelFile {
    path: PathBuf,
    keys: crate::secrets::KeyBackend,
    #[cfg(unix)]
    inspections: std::sync::Mutex<std::collections::HashMap<String, (String, [u8; 32])>>,
}

impl NativeTunnelFile {
    pub(crate) fn new(data: &Path) -> Self {
        Self {
            path: data.join("tunnels.json"),
            keys: crate::secrets::resolve_key_backend(),
            #[cfg(unix)]
            inspections: Default::default(),
        }
    }

    pub(crate) fn lock_preset(
        &self,
        id: &str,
        config: &datazen_driver_api::ConnectionConfig,
    ) -> Result<(std::fs::File, datazen_driver_api::TunnelKind), String> {
        if config
            .host
            .as_deref()
            .is_none_or(|host| !authority_host(host))
            || config.port == Some(0)
        {
            return Err("A saved tunnel needs a network database host and port.".into());
        }
        #[cfg(unix)]
        {
            use datazen_driver_api::TunnelKind;
            let lock = crate::store::try_catalog_write_lock(&self.path)
                .map_err(|_| "The saved tunnel catalog is busy or unavailable.")?;
            let rows = self
                .strict_document()
                .map_err(|_| "The saved tunnel catalog is unavailable.")?;
            let saved = rows
                .iter()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
                .and_then(|row| summary(row).ok());
            match saved.map(|summary| summary.kind) {
                Some(SavedTunnelKind::Ssh) if self.saved_ssh(id).is_ok() => {
                    return Ok((lock, TunnelKind::Ssh));
                }
                Some(SavedTunnelKind::HttpProxy) if self.proxy(id).is_ok() => {
                    return Ok((lock, TunnelKind::HttpProxy));
                }
                Some(SavedTunnelKind::WebSocket) if self.websocket(id).is_ok() => {
                    return Ok((lock, TunnelKind::WebSocket));
                }
                _ => {}
            }
        }
        #[cfg(not(unix))]
        let _ = id;
        Err("The selected tunnel preset is unavailable.".into())
    }

    fn document(&self) -> Result<Vec<Value>, Error> {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err(Error::Unreadable),
        };
        validated_document(serde_json::from_slice(&bytes).map_err(|_| Error::Unreadable)?)
    }

    pub(crate) fn summaries(&self) -> Result<Vec<SavedTunnelSummary>, Error> {
        // This path does not unlock the keyring or read any decrypted row.
        self.document()?.iter().map(summary).collect()
    }

    #[cfg(unix)]
    pub(crate) fn inspection_rows(
        &self,
    ) -> Result<Vec<datazen_ui_api::NativeTunnelInspectionRow>, Error> {
        let mut tickets = self.inspections.lock().map_err(|_| Error::Unreadable)?;
        tickets.clear();
        self.document()?
            .iter()
            .map(|row| {
                let summary = summary(row)?;
                let ticket = uuid::Uuid::new_v4().to_string();
                tickets.insert(
                    ticket.clone(),
                    (summary.id.clone(), inspection_digest(row)?),
                );
                Ok(datazen_ui_api::NativeTunnelInspectionRow {
                    summary,
                    ticket: Some(ticket),
                })
            })
            .collect()
    }

    #[cfg(unix)]
    pub(crate) fn copy_saved(
        &self,
        ticket: &str,
        suffix: &str,
    ) -> Result<SavedTunnelSummary, Error> {
        let (id, revision) = self
            .inspections
            .lock()
            .map_err(|_| Error::Unreadable)?
            .get(ticket)
            .cloned()
            .ok_or(Error::MissingOrUnsupported)?;
        let parent = self.path.parent().ok_or(Error::Unwritable)?;
        let _lock =
            crate::store::try_catalog_write_lock(&self.path).map_err(|_| Error::Unwritable)?;
        let mut rows = self.strict_document()?;
        let mut copy = rows
            .iter()
            .find(|row| row.get("id").and_then(Value::as_str) == Some(&id))
            .cloned()
            .ok_or(Error::MissingOrUnsupported)?;
        if inspection_digest(&copy)? != revision || suffix.chars().any(char::is_control) {
            return Err(Error::InvalidDefinition);
        }
        let source = summary(&copy)?;
        let parsed =
            datazen_driver_api::SavedTunnel::deserialize(&copy).map_err(|_| Error::Unreadable)?;
        let configured = match source.kind {
            SavedTunnelKind::Ssh => parsed.ssh.is_some(),
            SavedTunnelKind::HttpProxy => parsed.http_proxy.is_some(),
            SavedTunnelKind::WebSocket => parsed.websocket.is_some(),
        };
        if !configured {
            return Err(Error::InvalidDefinition);
        }
        let mut sealed = Vec::new();
        collect_ciphertexts(&copy, &mut sealed)?;
        if !sealed.is_empty() {
            let key = crate::secrets::load_master_key(parent, self.keys, false)
                .map_err(|_| Error::Credential)?;
            for value in sealed {
                decrypt_field(value, &key).map_err(|_| Error::Credential)?;
            }
        }
        // The encrypted fields belong to this catalog's key. Cloning them
        // keeps unknown fields intact without exposing plaintext to the view.
        copy["id"] = Value::String(uuid::Uuid::new_v4().to_string());
        copy["name"] = Value::String(format!("{}{suffix}", source.name));
        let copied = summary(&copy)?;
        rows.push(copy);
        self.persist(parent, &validated_document(rows)?)?;
        Ok(copied)
    }

    #[cfg(unix)]
    pub(crate) fn inspect_references(
        &self,
        ticket: &str,
        profiles: &crate::FileConnectionRepository,
    ) -> datazen_ui_api::NativeTunnelReferenceStatus {
        use crate::store::tunnel_dependencies::{
            existing_reference_read_lock, read_unique_inspection_json, TunnelDependencies,
        };
        use datazen_ui_api::NativeTunnelReferenceStatus as Status;
        let Ok(tickets) = self.inspections.lock() else {
            return Status::Unverified;
        };
        let Some((id, expected)) = tickets.get(ticket) else {
            return Status::Unverified;
        };
        let Some(_lock) = existing_reference_read_lock(&self.path) else {
            return Status::Unverified;
        };
        let current = || -> Option<[u8; 32]> {
            // Open only an existing regular, singly-linked file. The raw row
            // is never sent outside the host; parsing does not unlock secrets.
            let file = crate::store::open_delete_store_file(&self.path).ok()??;
            let raw = read_unique_inspection_json(file)?;
            let rows = validated_document(serde_json::from_value(raw).ok()?).ok()?;
            let row = rows
                .iter()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(id.as_str()))?;
            inspection_digest(row).ok()
        };
        if current().as_ref() != Some(expected) {
            return Status::Unverified;
        }
        let evidence = profiles.native_tunnel_dependencies(id);
        if current().as_ref() != Some(expected) {
            return Status::Unverified;
        }
        match evidence {
            TunnelDependencies::Referenced => Status::Referenced,
            TunnelDependencies::NoReferencesInNativeStore => Status::NoneFound,
            TunnelDependencies::Unverified => Status::Unverified,
        }
    }

    pub(crate) fn proxy(&self, id: &str) -> Result<NativeHttpProxyDefinition, Error> {
        let rows = self.document()?;
        let row = rows
            .iter()
            .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
            .ok_or(Error::MissingOrUnsupported)?;
        let s = summary(row)?;
        let raw = proxy_fields(row, s.kind)?;
        let mut public = Map::new();
        for name in [
            "enabled",
            "host",
            "port",
            "scheme",
            "username",
            "connectTimeoutSecs",
        ] {
            if let Some(value) = raw.get(name) {
                public.insert(name.to_owned(), value.clone());
            }
        }
        public
            .entry("enabled".to_owned())
            .or_insert(Value::Bool(true));
        let proxy = HttpProxyTunnelConfig::deserialize(Value::Object(public))
            .map_err(|_| Error::Unreadable)?;
        Ok(NativeHttpProxyDefinition {
            id: s.id,
            name: s.name,
            proxy,
            password_configured: field_password(raw)?.is_some(),
        })
    }

    #[cfg(unix)]
    fn unlock_http_proxy(
        &self,
        row: &Value,
    ) -> Result<datazen_driver_api::HttpProxyTunnelConfig, Error> {
        let fields = proxy_fields(row, summary(row)?.kind)?;
        let mut proxy =
            datazen_driver_api::HttpProxyTunnelConfig::deserialize(Value::Object(fields.clone()))
                .map_err(|_| Error::Unreadable)?;
        route::validate_proxy(&proxy).map_err(|_| Error::InvalidDefinition)?;
        proxy.password = field_password(fields)?
            .map(|cipher| {
                let parent = self.path.parent().ok_or(Error::Credential)?;
                let key = crate::secrets::load_master_key(parent, self.keys, false)
                    .map_err(|_| Error::Credential)?;
                decrypt_field(cipher, &key).map_err(|_| Error::Credential)
            })
            .transpose()?;
        Ok(proxy)
    }

    #[cfg(unix)]
    fn unlock_websocket(
        &self,
        row: &Value,
    ) -> Result<datazen_driver_api::WebSocketTunnelConfig, Error> {
        let mut relay = read_websocket(row)?;
        if !relay.enabled || relay.connect_timeout_secs == 0 {
            return Err(Error::InvalidDefinition);
        }
        relay.auth_token = relay
            .auth_token
            .filter(|value| !value.is_empty())
            .map(|cipher| {
                let parent = self.path.parent().ok_or(Error::Credential)?;
                let key = crate::secrets::load_master_key(parent, self.keys, false)
                    .map_err(|_| Error::Credential)?;
                decrypt_field(&cipher, &key).map_err(|_| Error::Credential)
            })
            .transpose()?;
        Ok(relay)
    }

    #[allow(dead_code)] // the preflight cannot stand in for a transport lease
    pub(crate) fn plan_saved_http_proxy(
        &self,
        config: &datazen_driver_api::ConnectionConfig,
    ) -> Result<SavedHttpProxyOpenPlan, Error> {
        use datazen_driver_api::TunnelKind;
        let tunnel_id = config
            .tunnel_id
            .as_deref()
            .filter(|id| !id.is_empty())
            .ok_or(Error::MissingOrUnsupported)?;
        if config.id.is_empty()
            || config
                .tunnel_kind
                .is_some_and(|kind| kind != TunnelKind::HttpProxy)
            || config.http_proxy_tunnel.is_some()
            || config.ssh_tunnel.is_some()
            || config.websocket_tunnel.is_some()
        {
            return Err(Error::InvalidDefinition);
        }
        let upstream_host = config
            .host
            .as_deref()
            .filter(|host| authority_host(host))
            .ok_or(Error::InvalidDefinition)?;
        let upstream_port = config
            .port
            .filter(|port| *port != 0)
            .ok_or(Error::InvalidDefinition)?;
        let definition = self.proxy(tunnel_id)?;
        let proxy = definition.proxy;
        if !proxy.enabled
            || !authority_host(&proxy.host)
            || proxy.port == 0
            || proxy.connect_timeout_secs == Some(0)
        {
            return Err(Error::InvalidDefinition);
        }
        Ok(SavedHttpProxyOpenPlan {
            profile_id: config.id.clone(),
            tunnel_id: definition.id,
            upstream_host: upstream_host.to_owned(),
            upstream_port,
            database_tls: config.ssl_mode.clone(),
            proxy_host: proxy.host,
            proxy_port: proxy.port,
            proxy_scheme: proxy.scheme,
        })
    }

    pub(crate) fn save_proxy(
        &self,
        id: Option<&str>,
        name: &str,
        proxy: HttpProxyTunnelConfig,
        password: NativeTunnelPassword,
        no_protected_connections: impl FnOnce() -> bool,
    ) -> Result<SavedTunnelSummary, Error> {
        let name = name.trim();
        if name.is_empty()
            || proxy.host.trim().is_empty()
            || proxy.port == 0
            || proxy.connect_timeout_secs == Some(0)
            || proxy.password.is_some()
            || proxy.headers.is_some()
        {
            return Err(Error::InvalidDefinition);
        }
        if matches!(&password, NativeTunnelPassword::Replace(value) if value.is_empty()) {
            return Err(Error::InvalidDefinition);
        }
        let parent = self.path.parent().ok_or(Error::Unwritable)?;
        fs::create_dir_all(parent).map_err(|_| Error::Unwritable)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.path.with_added_extension("lock"))
            .map_err(|_| Error::Unwritable)?;
        lock.try_lock().map_err(|_| Error::Unwritable)?;
        let mut rows = self.document()?;
        let index = id
            .map(|id| {
                rows.iter()
                    .position(|row| row.get("id").and_then(Value::as_str) == Some(id))
                    .ok_or(Error::MissingOrUnsupported)
            })
            .transpose()?;
        if let Some(i) = index {
            field_password(proxy_fields(&rows[i], summary(&rows[i])?.kind)?)?;
        }
        let encrypted = match password {
            NativeTunnelPassword::Keep => None,
            NativeTunnelPassword::Clear => Some(None),
            NativeTunnelPassword::Replace(value) => {
                let key = self.credential_write_key(parent, &rows, no_protected_connections)?;
                Some(Some(
                    encrypt_field(&value, &key).map_err(|_| Error::Credential)?,
                ))
            }
        };

        let mut created = serde_json::json!({
            "kind": "httpProxy", "id": uuid::Uuid::new_v4().to_string(), "httpProxy": {"enabled": true},
        });
        let row = match index {
            Some(i) => &mut rows[i],
            None => &mut created,
        };
        let record = row.as_object_mut().ok_or(Error::Unreadable)?;
        record.insert("name".into(), Value::String(name.to_owned()));
        let fields = record
            .get_mut("httpProxy")
            .and_then(Value::as_object_mut)
            .ok_or(Error::Unreadable)?;
        fields.insert("host".into(), Value::String(proxy.host.trim().to_owned()));
        fields.insert("port".into(), proxy.port.into());
        fields.insert(
            "scheme".into(),
            serde_json::to_value(proxy.scheme).map_err(|_| Error::InvalidDefinition)?,
        );
        replace_optional(fields, "username", proxy.username.map(Value::String));
        replace_optional(
            fields,
            "connectTimeoutSecs",
            proxy.connect_timeout_secs.map(Value::from),
        );
        if let Some(password) = encrypted {
            replace_optional(fields, "password", password.map(Value::String));
        }
        // Build the response from the exact row being committed while the
        // catalog lock is held. No post-save name lookup can pick a decoy.
        let saved = summary(row)?;
        if index.is_none() {
            if rows
                .iter()
                .any(|row| row.get("id").and_then(Value::as_str) == Some(saved.id.as_str()))
            {
                return Err(Error::Unwritable);
            }
            rows.push(created);
        }
        self.persist(parent, &rows)?;
        Ok(saved)
    }

    fn credential_write_key(
        &self,
        parent: &Path,
        rows: &[Value],
        no_protected_connections: impl FnOnce() -> bool,
    ) -> Result<[u8; 32], Error> {
        let mut ciphertexts = Vec::new();
        for row in rows {
            collect_ciphertexts(row, &mut ciphertexts)?;
        }
        let key = match crate::secrets::load_master_key(parent, self.keys, false) {
            Ok(key) => key,
            Err(_) if ciphertexts.is_empty() && no_protected_connections() => {
                crate::secrets::load_master_key(parent, self.keys, true)
                    .map_err(|_| Error::Credential)?
            }
            Err(_) => return Err(Error::Credential),
        };
        // A mismatched key may read but must not split the store into
        // records requiring different keys. Plaintext stays in-memory.
        if ciphertexts
            .iter()
            .any(|cipher| decrypt_field(cipher, &key).is_err())
        {
            return Err(Error::Credential);
        }
        Ok(key)
    }

    fn persist(&self, parent: &Path, rows: &[Value]) -> Result<(), Error> {
        let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|_| Error::Unwritable)?;
        serde_json::to_writer_pretty(temp.as_file_mut(), &rows).map_err(|_| Error::Unwritable)?;
        temp.as_file().sync_all().map_err(|_| Error::Unwritable)?;
        temp.persist(&self.path).map_err(|_| Error::Unwritable)?;
        Ok(())
    }
}

fn validated_document(rows: Vec<Value>) -> Result<Vec<Value>, Error> {
    let mut ids = HashSet::new();
    for row in &rows {
        if !ids.insert(summary(row)?.id) {
            return Err(Error::Unreadable);
        }
    }
    Ok(rows)
}

#[cfg(unix)]
fn inspection_digest(row: &Value) -> Result<[u8; 32], Error> {
    use sha2::{Digest, Sha256};
    let mut digest = Sha256::new();
    serde_json::to_writer(&mut digest, row).map_err(|_| Error::Unreadable)?;
    Ok(digest.finalize().into())
}

fn summary(row: &Value) -> Result<SavedTunnelSummary, Error> {
    let s = SavedTunnelSummary::deserialize(row).map_err(|_| Error::Unreadable)?;
    if s.id.trim().is_empty() || s.name.trim().is_empty() {
        return Err(Error::Unreadable);
    }
    Ok(s)
}

fn proxy_fields(row: &Value, kind: SavedTunnelKind) -> Result<&Map<String, Value>, Error> {
    if kind != SavedTunnelKind::HttpProxy {
        return Err(Error::MissingOrUnsupported);
    }
    row.get("httpProxy")
        .and_then(Value::as_object)
        .ok_or(Error::Unreadable)
}

#[cfg(unix)]
fn read_websocket(row: &Value) -> Result<datazen_driver_api::WebSocketTunnelConfig, Error> {
    if summary(row)?.kind != SavedTunnelKind::WebSocket {
        return Err(Error::MissingOrUnsupported);
    }
    let relay: datazen_driver_api::WebSocketTunnelConfig = row
        .get("websocket")
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .ok_or(Error::Unreadable)?;
    datazen::tunnel::validate_websocket_config(&relay).map_err(|_| Error::InvalidDefinition)?;
    Ok(relay)
}

fn field_password(fields: &Map<String, Value>) -> Result<Option<&str>, Error> {
    match fields.get("password") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.is_empty() => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        _ => Err(Error::Unreadable),
    }
}

fn collect_ciphertexts<'a>(v: &'a Value, out: &mut Vec<&'a str>) -> Result<(), Error> {
    if let Some(object) = v.as_object() {
        for (key, value) in object {
            match key.as_str() {
                "password" | "authToken" | "passphrase" => {
                    if value.is_null() {
                        continue;
                    }
                    let data = value.as_str().ok_or(Error::Unreadable)?;
                    if !data.is_empty() {
                        out.push(data);
                    }
                }
                _ if key != "headers" => collect_ciphertexts(value, out)?,
                _ => (),
            }
        }
    }
    Ok(())
}

fn replace_optional(fields: &mut Map<String, Value>, name: &str, value: Option<Value>) {
    match value {
        Some(value) => {
            fields.insert(name.to_owned(), value);
        }
        None => {
            fields.remove(name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::HttpProxyScheme;

    #[cfg(unix)]
    #[test]
    fn reference_inspection_requires_current_selected_row_and_uncontended_stores() {
        use datazen_ui_api::NativeTunnelReferenceStatus as Status;
        let dir = tempfile::tempdir().unwrap();
        let tunnels = store(dir.path());
        let catalog = serde_json::json!([{"id":"one","name":"Fixture","kind":"httpProxy",
            "httpProxy":{"host":"fixture.invalid","password":"not-a-real-secret"}}]);
        let bytes = serde_json::to_vec(&catalog).unwrap();
        std::fs::write(&tunnels.path, &bytes).unwrap();
        let profile_path = dir.path().join("connections.json");
        std::fs::write(&profile_path, br#"{"connections":[]}"#).unwrap();
        let profiles = crate::FileConnectionRepository::open(&profile_path).unwrap();
        let token = tunnels.inspection_rows().unwrap().remove(0).ticket.unwrap();
        assert!(matches!(
            tunnels.inspect_references(&token, &profiles),
            Status::Unverified
        ));
        assert!(!tunnels.path.with_added_extension("lock").exists());
        assert!(!profile_path.with_added_extension("lock").exists());
        let lock = std::fs::File::create(tunnels.path.with_added_extension("lock")).unwrap();
        let _ = std::fs::File::create(profile_path.with_added_extension("lock")).unwrap();
        assert!(matches!(
            tunnels.inspect_references(&token, &profiles),
            Status::NoneFound
        ));
        lock.lock().unwrap();
        assert!(matches!(
            tunnels.inspect_references(&token, &profiles),
            Status::Unverified
        ));
        lock.unlock().unwrap();

        let linked = br#"{"connections":[{"id":"fixture","name":"Synthetic","databaseType":"sqlite","tunnelId":"one"}]}"#;
        std::fs::write(&profile_path, linked).unwrap();
        assert!(matches!(
            tunnels.inspect_references(&token, &profiles),
            Status::Referenced
        ));
        assert_eq!(std::fs::read(&profile_path).unwrap().as_slice(), linked);
        assert_eq!(std::fs::read(&tunnels.path).unwrap(), bytes);
        let current = tunnels.inspection_rows().unwrap().remove(0).ticket.unwrap();
        assert!(matches!(
            tunnels.inspect_references(&token, &profiles),
            Status::Unverified
        ));
        let mut changed = catalog;
        changed[0]["name"] = "Different".into();
        let bytes = serde_json::to_vec(&changed).unwrap();
        std::fs::write(&tunnels.path, &bytes).unwrap();
        assert!(matches!(
            tunnels.inspect_references(&current, &profiles),
            Status::Unverified
        ));
        assert_eq!(std::fs::read(&tunnels.path).unwrap(), bytes);
    }

    #[cfg(unix)]
    #[test]
    fn copy_preserves_encrypted_fields_and_refuses_a_stale_selection() {
        let root = tempfile::tempdir().unwrap();
        let backend = store(root.path());
        let key = crate::secrets::load_master_key(root.path(), backend.keys, true).unwrap();
        let token = encrypt_field("synthetic credential", &key).unwrap();
        let seed = serde_json::json!([
            {"id":"ssh","name":"Example","kind":"ssh","ssh":{"host":"example.invalid","port":22,"username":"fixture","jump":{"host":"jump.invalid","port":22,"username":"fixture","passphrase":token}},"future":true},
            {"id":"http","name":"Example","kind":"httpProxy","httpProxy":{"host":"example.invalid","port":8080,"scheme":"http","password":token}},
            {"id":"ws","name":"Example","kind":"websocket","websocket":{"url":"ws://example.invalid","authToken":token}}
        ]);
        fs::write(&backend.path, serde_json::to_vec(&seed).unwrap()).unwrap();
        let selection = backend.inspection_rows().unwrap();
        for (index, row) in selection.iter().enumerate() {
            let ticket = row.ticket.as_deref().unwrap();
            let copy = backend.copy_saved(ticket, " (copy)").unwrap();
            assert_ne!(copy.id, row.summary.id);
            assert_eq!(copy.name, "Example (copy)");
            let current = backend.strict_document().unwrap();
            assert_eq!(current[index], seed[index]);
            let mut expected = seed[index].clone();
            expected["id"] = copy.id.into();
            expected["name"] = copy.name.into();
            assert_eq!(*current.last().unwrap(), expected);
        }
        let mut changed = backend.strict_document().unwrap();
        changed[0]["future"] = false.into();
        let bytes = serde_json::to_vec(&changed).unwrap();
        fs::write(&backend.path, &bytes).unwrap();
        assert!(matches!(
            backend.copy_saved(selection[0].ticket.as_deref().unwrap(), " (copy)"),
            Err(Error::InvalidDefinition)
        ));
        assert_eq!(fs::read(&backend.path).unwrap(), bytes);
    }

    pub(super) fn store(root: &Path) -> NativeTunnelFile {
        NativeTunnelFile {
            path: root.join("tunnels.json"),
            keys: crate::secrets::KeyBackend::File,
            #[cfg(unix)]
            inspections: Default::default(),
        }
    }

    fn proxy(port: u16) -> HttpProxyTunnelConfig {
        HttpProxyTunnelConfig {
            enabled: true,
            host: "127.0.0.1".to_owned(),
            port,
            scheme: HttpProxyScheme::Http,
            username: Some("fixture-user".to_owned()),
            password: None,
            headers: None,
            connect_timeout_secs: Some(30),
        }
    }

    #[test]
    fn saved_http_preflight_carries_exact_bound_id_and_upstream_tls_authority() {
        let root = tempfile::tempdir().unwrap();
        let backend = store(root.path());
        backend
            .save_proxy(
                None,
                "Same label",
                proxy(18080),
                NativeTunnelPassword::Keep,
                || false,
            )
            .unwrap();
        backend
            .save_proxy(
                None,
                "Same label",
                proxy(19090),
                NativeTunnelPassword::Keep,
                || false,
            )
            .unwrap();
        let definitions = backend.summaries().unwrap();
        let mut config = crate::store::test_support::sqlite_config("profile-fixture", None);
        config.database_type = "postgresql".into();
        config.tunnel_id = Some(definitions[1].id.clone());
        config.host = Some("db.fixture.invalid".into());
        config.port = Some(5432);
        config.ssl_mode = datazen_driver_api::SslMode::VerifyFull;
        let plan = backend.plan_saved_http_proxy(&config).unwrap();
        assert_eq!(plan.profile_id, config.id);
        assert_eq!(plan.tunnel_id, definitions[1].id);
        assert_eq!(plan.upstream_host, "db.fixture.invalid");
        assert_eq!(plan.upstream_port, 5432);
        assert!(matches!(
            plan.database_tls,
            datazen_driver_api::SslMode::VerifyFull
        ));
        assert_eq!(plan.proxy_port, 19090);
        assert_eq!(plan.proxy_scheme, datazen_ui_api::HttpProxyScheme::Http);
        config.tunnel_id = Some("missing".into());
        assert!(matches!(
            backend.plan_saved_http_proxy(&config),
            Err(Error::MissingOrUnsupported)
        ));
    }

    #[test]
    fn create_reopen_edit_and_clear_preserve_ciphertext_and_other_records() {
        let root = tempfile::tempdir().unwrap();
        let backend = store(root.path());
        let key = crate::secrets::load_master_key(root.path(), backend.keys, true).unwrap();
        let encoded = encrypt_field("other fixture secret", &key).unwrap();
        let legacy = serde_json::json!({
            "id":"other", "name":"Legacy SSH", "kind":"ssh",
            "ssh":{"password":encoded}, "future":{"flag":true},
        });
        fs::write(&backend.path, serde_json::to_vec(&[&legacy]).unwrap()).unwrap();

        let created = backend
            .save_proxy(
                None,
                " New Proxy ",
                proxy(18080),
                NativeTunnelPassword::Replace("fixture proxy secret".into()),
                || false,
            )
            .unwrap();
        let summaries = backend.summaries().unwrap();
        assert_eq!(summaries.len(), 2);
        assert_eq!(created, summaries[1]);
        let id = &created.id;
        assert_eq!(summaries[1].name, "New Proxy");
        assert_eq!(
            serde_json::to_value(&summaries[1]).unwrap(),
            serde_json::json!({"id":id,"name":"New Proxy","kind":"httpProxy"})
        );

        let disk = backend.document().unwrap();
        assert_eq!(disk[0], legacy);
        let cipher = disk[1]["httpProxy"]["password"].as_str().unwrap();
        assert_ne!(cipher, "fixture proxy secret");
        assert_eq!(decrypt_field(cipher, &key).unwrap(), "fixture proxy secret");

        let fresh = store(root.path());
        let saved = fresh.proxy(id).unwrap();
        assert_eq!(saved.proxy, proxy(18080));
        assert!(saved.password_configured && saved.proxy.password.is_none());
        assert_eq!(fresh.proxy("other"), Err(Error::MissingOrUnsupported));
        let edited = fresh
            .save_proxy(
                Some(id),
                "Rename",
                proxy(18443),
                NativeTunnelPassword::Keep,
                || false,
            )
            .unwrap();
        assert_eq!(edited.id, *id);
        assert_eq!(edited.name, "Rename");
        assert_eq!(edited.kind, SavedTunnelKind::HttpProxy);
        assert_eq!(fresh.summaries().unwrap()[1], edited);
        let changed = fresh.document().unwrap();
        assert_eq!(changed[0], legacy);
        assert_eq!(changed[1]["httpProxy"]["password"], cipher);
        assert_eq!(fresh.proxy(id).unwrap().proxy.port, 18443);

        fresh
            .save_proxy(
                Some(id),
                "Rename",
                proxy(18443),
                NativeTunnelPassword::Clear,
                || false,
            )
            .unwrap();
        assert!(!store(root.path()).proxy(id).unwrap().password_configured);
        assert_eq!(fresh.document().unwrap()[0], legacy);
    }

    #[test]
    fn invalid_or_locked_store_and_missing_id_cannot_replace_saved_records() {
        let root = tempfile::tempdir().unwrap();
        let backend = store(root.path());
        let src = b"[{\"id\":\"same\",\"name\":\"a\",\"kind\":\"ssh\"},{\"id\":\"same\",\"name\":\"b\",\"kind\":\"ssh\"}]";
        fs::write(&backend.path, src).unwrap();
        assert_eq!(backend.summaries(), Err(Error::Unreadable));
        assert_eq!(
            backend.save_proxy(
                None,
                "Proxy",
                proxy(18080),
                NativeTunnelPassword::Keep,
                || false
            ),
            Err(Error::Unreadable)
        );
        assert_eq!(fs::read(&backend.path).unwrap(), src);
        fs::write(&backend.path, b"[]").unwrap();
        assert_eq!(
            backend.save_proxy(
                Some("deleted"),
                "Proxy",
                proxy(18080),
                NativeTunnelPassword::Keep,
                || false
            ),
            Err(Error::MissingOrUnsupported)
        );
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .open(backend.path.with_added_extension("lock"))
            .unwrap();
        lock.lock().unwrap();
        assert_eq!(
            backend.save_proxy(
                None,
                "Proxy",
                proxy(18080),
                NativeTunnelPassword::Keep,
                || false
            ),
            Err(Error::Unwritable)
        );
        assert_eq!(fs::read(&backend.path).unwrap(), b"[]");
    }

    #[test]
    fn saved_password_requires_original_key_and_existing_connection_keys_are_not_replaced() {
        let root = tempfile::tempdir().unwrap();
        let backend = store(root.path());
        assert_eq!(
            backend.save_proxy(
                None,
                "Proxy",
                proxy(18080),
                NativeTunnelPassword::Replace("fixture".into()),
                || false
            ),
            Err(Error::Credential)
        );
        assert!(!backend.path.exists());
        assert!(!root.path().join(".key").exists());
        backend
            .save_proxy(
                None,
                "Proxy",
                proxy(18080),
                NativeTunnelPassword::Replace("fixture".into()),
                || true,
            )
            .unwrap();
        let bytes = fs::read(&backend.path).unwrap();
        let original_key = root.path().join(".key");
        fs::rename(&original_key, root.path().join("original.test-only-key")).unwrap();
        let _other_key = crate::secrets::load_master_key(root.path(), backend.keys, true).unwrap();
        assert_eq!(
            backend.save_proxy(
                None,
                "Not saved",
                proxy(18080),
                NativeTunnelPassword::Replace("fixture".into()),
                || false
            ),
            Err(Error::Credential)
        );
        assert_eq!(fs::read(&backend.path).unwrap(), bytes);
        assert_eq!(backend.summaries().unwrap()[0].name, "Proxy");
    }
}
