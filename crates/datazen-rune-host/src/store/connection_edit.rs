//! Saved profile edits are conditional on the exact stored row reviewed by the editor.

use super::connection_rename::{stamp, unavailable, unique, Stamp};
use super::credentials::seal;
use super::{ConnectionConfig, ConnectionRepositoryError, FileConnectionRepository, StoreFile};
use datazen::connection::{merge_missing_secrets, redact_secrets, ConnectionError};
use datazen_ui_api::{ConnectionDraft, SavedConnectionOptions, SslMode};

fn ui_ssl_mode(mode: &datazen_driver_api::SslMode) -> SslMode {
    use datazen_driver_api::SslMode as DriverMode;
    match mode {
        DriverMode::Disable => SslMode::Disable,
        DriverMode::Prefer => SslMode::Prefer,
        DriverMode::Require => SslMode::Require,
        DriverMode::VerifyCa => SslMode::VerifyCa,
        DriverMode::VerifyFull => SslMode::VerifyFull,
    }
}

pub(crate) fn apply_saved_options(config: &mut ConnectionConfig, options: &SavedConnectionOptions) {
    use datazen_driver_api::SslMode as DriverMode;
    config.ssl_mode = match options.ssl_mode {
        SslMode::Disable => DriverMode::Disable,
        SslMode::Prefer => DriverMode::Prefer,
        SslMode::Require => DriverMode::Require,
        SslMode::VerifyCa => DriverMode::VerifyCa,
        SslMode::VerifyFull => DriverMode::VerifyFull,
    };
    config.read_only = options.read_only;
    config.color_tag.clone_from(&options.color_tag);
    config.group.clone_from(&options.group);
    config.tunnel_id.clone_from(&options.tunnel_preset);
}

fn apply_draft_fields(config: &mut ConnectionConfig, fields: &mut ConnectionConfig) {
    if config.database_type != fields.database_type {
        config.database_type = std::mem::take(&mut fields.database_type);
        config.schema = None;
        config.options = None;
        config.server_version = None;
        if fields.host.is_none() && config.tunnel_id.is_none() && config.ssh_tunnel.take().is_some()
        {
            if matches!(
                config.tunnel_kind,
                Some(datazen_driver_api::TunnelKind::Ssh)
            ) {
                config.tunnel_kind = None;
            }
        }
    }
    if let Some(preset) = fields
        .tunnel_id
        .take()
        .filter(|id| config.tunnel_id.as_ref() != Some(id))
    {
        config.tunnel_id = Some(preset);
        config.tunnel_kind = fields.tunnel_kind;
        config.ssh_tunnel = None;
        config.http_proxy_tunnel = None;
        config.websocket_tunnel = None;
    }
    if has_inline_tunnel(fields) {
        config.tunnel_id = None;
        config.tunnel_kind = fields.tunnel_kind;
        config.ssh_tunnel = fields.ssh_tunnel.take();
        config.http_proxy_tunnel = fields.http_proxy_tunnel.take();
        config.websocket_tunnel = fields.websocket_tunnel.take();
    }
    config.name = std::mem::take(&mut fields.name);
    config.host = fields.host.take();
    config.port = fields.port;
    config.database = fields.database.take();
    config.username = fields.username.take();
    config.ssl_mode = fields.ssl_mode.clone();
    config.read_only = fields.read_only;
    config.color_tag = fields.color_tag.take();
    config.group = fields.group.take();
}

fn has_inline_tunnel(config: &ConnectionConfig) -> bool {
    config.tunnel_id.is_none()
        && config
            .tunnel_kind
            .is_some_and(|kind| kind != datazen_driver_api::TunnelKind::None)
        && (config.ssh_tunnel.is_some()
            || config.http_proxy_tunnel.is_some()
            || config.websocket_tunnel.is_some())
}

fn verify_credential_scope(
    edited: &ConnectionConfig,
    original: &ConnectionConfig,
    replacement_password: Option<&str>,
    clear_password: bool,
    replace_inline: bool,
) -> Result<(), ConnectionError> {
    if replace_inline {
        if replacement_password.is_none()
            && !clear_password
            && original.password.is_some()
            && original.classify_edit(edited)
                == datazen_driver_api::ConnectionEditImpact::ConfirmationRequired
        {
            return Err(ConnectionError::CredentialsMustBeReentered);
        }
        return Ok(());
    }
    // Stored ciphertext suffices to detect inheritance. No secret is decrypted
    // for an edit that would send inherited credentials to another authority.
    let mut candidate = edited.clone();
    redact_secrets(&mut candidate);
    candidate.password = replacement_password.map(str::to_owned);
    let mut saved = original.clone();
    if clear_password {
        saved.password = None;
    }
    merge_missing_secrets(&mut candidate, saved)
}

impl FileConnectionRepository {
    pub(crate) fn begin_connection_edit(
        &self,
        id: &str,
    ) -> Result<(ConnectionDraft, SavedConnectionOptions, Stamp), ConnectionRepositoryError> {
        let store = StoreFile::read(&self.path)?;
        let row = &store.connections[unique(&store, id)?];
        let config = row.config();
        Ok((
            ConnectionDraft {
                name: config.name.clone(),
                engine: config.database_type.clone(),
                address: config.host.clone().unwrap_or_default(),
                username: config.username.clone().unwrap_or_default(),
                password: String::new(),
                database: config.database.clone().unwrap_or_default(),
            },
            SavedConnectionOptions {
                tunnel_preset: None,
                port: config.port.map(|port| port.to_string()).unwrap_or_default(),
                clear_saved_password: false,
                ssl_mode: ui_ssl_mode(&config.ssl_mode),
                read_only: config.read_only,
                color_tag: config.color_tag.clone(),
                group: config.group.clone(),
            },
            stamp(row)?,
        ))
    }

    pub(crate) fn connection_edit_probe(
        &self,
        expected: Stamp,
        mut fields: ConnectionConfig,
    ) -> Result<ConnectionConfig, datazen_ui_api::ConnectionProbeError> {
        use datazen_ui_api::ConnectionProbeError as Error;

        let store = StoreFile::read(&self.path).map_err(|_| Error::Unavailable)?;
        let index = unique(&store, &fields.id).map_err(|_| Error::Unavailable)?;
        let row = &store.connections[index];
        let original = row.config();
        if stamp(row).map_err(|_| Error::Unavailable)? != expected {
            return Err(Error::Unavailable);
        }
        let replace_inline = has_inline_tunnel(&fields);
        let mut config = original.clone();
        apply_draft_fields(&mut config, &mut fields);
        config.connection_timeout = fields.connection_timeout;
        verify_credential_scope(
            &config,
            original,
            fields.password.as_deref(),
            false,
            replace_inline,
        )
        .map_err(|_| Error::CredentialsMustBeReentered)?;
        let reveal_tunnel = !replace_inline && config.tunnel_id.is_none();
        let revealed = if fields.password.is_none()
            || (reveal_tunnel
                && (config.ssh_tunnel.is_some()
                    || config.http_proxy_tunnel.is_some()
                    || config.websocket_tunnel.is_some()))
        {
            Some(
                self.reveal_snapshot(row)
                    .map_err(|_| Error::AuthenticationFailed)?,
            )
        } else {
            None
        };
        if let Some(revealed) = revealed.as_ref().filter(|_| reveal_tunnel) {
            if config.ssh_tunnel.is_some() {
                config.ssh_tunnel.clone_from(&revealed.ssh_tunnel);
            }
            if config.http_proxy_tunnel.is_some() {
                config
                    .http_proxy_tunnel
                    .clone_from(&revealed.http_proxy_tunnel);
            }
            if config.websocket_tunnel.is_some() {
                config
                    .websocket_tunnel
                    .clone_from(&revealed.websocket_tunnel);
            }
        }
        config.password = match fields.password.take() {
            Some(password) => Some(password),
            None => revealed.and_then(|record| record.password),
        };
        Ok(config)
    }

    pub(crate) fn edit_connection(
        &self,
        expected: Stamp,
        mut fields: ConnectionConfig,
        clear_saved_password: bool,
    ) -> Result<(), ConnectionError> {
        self.transaction(|store| {
            let index = unique(store, &fields.id)?;
            let row = &store.connections[index];
            if stamp(row)? != expected {
                return Err(unavailable());
            }
            let replace_inline = has_inline_tunnel(&fields);
            let mut config = row.config().clone();
            apply_draft_fields(&mut config, &mut fields);
            if let Err(error) = verify_credential_scope(
                &config,
                row.config(),
                fields.password.as_deref(),
                clear_saved_password,
                replace_inline,
            ) {
                return Ok((Err(error), false));
            }
            if clear_saved_password {
                config.password = None;
            }
            let password = fields
                .password
                .take()
                .map(|password| {
                    let key = self
                        .sealing_key(store, Some(&config.id))
                        .map_err(ConnectionRepositoryError::BackendUnavailable)?;
                    seal(&password, &key).map_err(ConnectionRepositoryError::BackendUnavailable)
                })
                .transpose()?;
            let tunnel_sealed = replace_inline
                .then(|| {
                    self.seal_inline_tunnel(
                        store,
                        &mut config,
                        clear_saved_password || password.is_some(),
                    )
                })
                .transpose()?;
            let original = row.config();
            let changed = config.database_type != original.database_type
                || config.name != original.name
                || config.host != original.host
                || config.port != original.port
                || config.database != original.database
                || config.username != original.username
                || ui_ssl_mode(&config.ssl_mode) != ui_ssl_mode(&original.ssl_mode)
                || config.read_only != original.read_only
                || config.color_tag != original.color_tag
                || config.group != original.group
                || config.tunnel_id != original.tunnel_id
                || replace_inline
                || password.is_some()
                || (clear_saved_password
                    && (original.password.is_some() || row.format().is_some()));
            if changed {
                let row = &mut store.connections[index];
                row.replace_config_fields(config)?;
                if let Some(sealed) = tunnel_sealed {
                    row.set_inline_tunnel_format(sealed);
                } else if row.config().tunnel_id.is_some() {
                    row.set_inline_tunnel_format(false);
                }
                if clear_saved_password {
                    row.clear_password_format();
                }
                if let Some(password) = password {
                    row.set_sealed_password(password);
                }
            }
            Ok((Ok(()), changed))
        })?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_preserves_other_fields_and_rejects_stale_review() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("connections.json");
        let config = crate::store::test_support::sqlite_config("target", None);
        let mut row = serde_json::to_value(&config).unwrap();
        row["password"] = "opaque fixture ciphertext".into();
        row["passwordFormat"] = "legacy-format-fixture".into();
        row["futureField"] = serde_json::json!({"keep": true});
        let mut decoy = row.clone();
        decoy["id"] = "other".into();
        std::fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({"connections": [row.clone(), decoy.clone()]}))
                .unwrap(),
        )
        .unwrap();
        let mut repository = FileConnectionRepository::open(&path).unwrap();
        repository.load_key = |_, _| panic!("A blank password must not load the key");
        let (draft, _, revision) = repository.begin_connection_edit("target").unwrap();
        assert!(draft.password.is_empty());

        let mut moved = config.clone();
        moved.database = Some("different-fixture.sqlite".into());
        assert!(matches!(
            repository.connection_edit_probe(revision, moved.clone()),
            Err(datazen_ui_api::ConnectionProbeError::CredentialsMustBeReentered)
        ));
        assert!(matches!(
            repository.edit_connection(revision, moved, false),
            Err(ConnectionError::CredentialsMustBeReentered)
        ));

        let mut fields = config;
        fields.name = "Edited profile".into();
        fields.password = None;
        repository
            .edit_connection(revision, fields.clone(), false)
            .unwrap();
        row["name"] = "Edited profile".into();
        let edited = std::fs::read(&path).unwrap();
        let saved: serde_json::Value = serde_json::from_slice(&edited).unwrap();
        assert_eq!(saved, serde_json::json!({"connections": [row, decoy]}));

        fields.name = "Stale edit".into();
        assert!(matches!(
            repository.connection_edit_probe(revision, fields.clone()),
            Err(datazen_ui_api::ConnectionProbeError::Unavailable)
        ));
        assert!(repository.edit_connection(revision, fields, false).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), edited);
    }

    #[test]
    fn clearing_database_password_preserves_inline_tunnel_credentials() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("connections.json");
        let mut config = crate::store::test_support::sqlite_config("target", None);
        config.http_proxy_tunnel = Some(datazen_driver_api::HttpProxyTunnelConfig {
            enabled: true,
            host: "proxy.invalid".into(),
            port: 8080,
            scheme: "https".into(),
            username: Some("fixture-proxy-user".into()),
            password: Some("fixture-proxy-password".into()),
            headers: None,
            connect_timeout_secs: 30,
        });
        let mut row = serde_json::to_value(&config).unwrap();
        row["password"] = "opaque-db-fixture-ciphertext".into();
        row["passwordFormat"] = "legacy-fixture".into();
        std::fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({"connections": [row]})).unwrap(),
        )
        .unwrap();
        let mut repository = FileConnectionRepository::open(&path).unwrap();
        repository.load_key = |_, _| panic!("Clearing must not load the database password key");

        let (_, _, revision) = repository.begin_connection_edit("target").unwrap();
        repository.edit_connection(revision, config, true).unwrap();
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let row = &saved["connections"][0];
        assert!(row["password"].is_null());
        assert!(row.get("passwordFormat").is_none());
        assert_eq!(row["httpProxyTunnel"]["password"], "fixture-proxy-password");
    }

    #[test]
    fn switching_driver_keeps_identity_and_named_tunnel_without_reusing_credentials() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("connections.json");
        let mut original = crate::store::test_support::sqlite_config("target", None);
        original.database_type = "postgresql".into();
        original.host = Some("old.invalid".into());
        original.port = Some(5432);
        original.tunnel_id = Some("named-fixture-route".into());
        original.schema = Some("old_schema".into());
        original.options = Some(serde_json::Map::from_iter([(
            "oldDriverOption".into(),
            true.into(),
        )]));
        let mut row = serde_json::to_value(&original).unwrap();
        row["password"] = "opaque-db-ciphertext-fixture".into();
        row["passwordFormat"] = "legacy-fixture".into();
        std::fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({"connections": [row]})).unwrap(),
        )
        .unwrap();
        let mut repository = FileConnectionRepository::open(&path).unwrap();
        repository.load_key = |_, _| panic!("This switch does not need to load the password key");
        let (_, _, revision) = repository.begin_connection_edit("target").unwrap();
        let mut fields = original;
        fields.database_type = "mysql".into();
        fields.port = Some(3306);
        assert!(matches!(
            repository.edit_connection(revision, fields.clone(), false),
            Err(ConnectionError::CredentialsMustBeReentered)
        ));
        repository.edit_connection(revision, fields, true).unwrap();
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let row = &saved["connections"][0];
        assert_eq!(row["id"], "target");
        assert_eq!(row["databaseType"], "mysql");
        assert_eq!(row["port"], 3306);
        assert_eq!(row["tunnelId"], "named-fixture-route");
        assert!(row["password"].is_null());
        assert!(row["schema"].is_null());
        assert!(row["options"].is_null());
    }
}
