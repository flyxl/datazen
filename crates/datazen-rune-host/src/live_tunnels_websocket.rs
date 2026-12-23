//! Redacted WebSocket editor and atomic saved relay updates.
use super::*;
use datazen_ui_api::{NativeWebSocketDefinition, WebSocketTunnelConfig};

impl NativeTunnelFile {
    pub(crate) fn websocket(&self, id: &str) -> Result<NativeWebSocketDefinition, Error> {
        let rows = self.strict_document()?;
        let row = rows
            .iter()
            .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
            .ok_or(Error::MissingOrUnsupported)?;
        let public = summary(row)?;
        let mut relay = read_websocket(row)?;
        let token_configured = relay
            .auth_token
            .take()
            .is_some_and(|value| !value.is_empty());
        relay.headers = None;
        let relay =
            serde_json::from_value(serde_json::to_value(relay).map_err(|_| Error::Unreadable)?)
                .map_err(|_| Error::Unreadable)?;
        Ok(NativeWebSocketDefinition {
            id: public.id,
            name: public.name,
            relay,
            token_configured,
            revision: inspection_digest(row)?,
        })
    }

    pub(crate) fn save_websocket(
        &self,
        reviewed: Option<&NativeWebSocketDefinition>,
        name: &str,
        relay: WebSocketTunnelConfig,
        token: NativeTunnelPassword,
        no_protected_connections: impl FnOnce() -> bool,
    ) -> Result<SavedTunnelSummary, Error> {
        let name = name.trim();
        if name.is_empty()
            || name.chars().any(char::is_control)
            || !relay.enabled
            || relay.auth_token.is_some()
            || relay.headers.is_some()
            || relay.connect_timeout_secs == Some(0)
        {
            return Err(Error::InvalidDefinition);
        }
        let value = serde_json::to_value(relay).map_err(|_| Error::InvalidDefinition)?;
        let configured: datazen_driver_api::WebSocketTunnelConfig =
            serde_json::from_value(value.clone()).map_err(|_| Error::InvalidDefinition)?;
        datazen::tunnel::validate_websocket_config(&configured)
            .map_err(|_| Error::InvalidDefinition)?;

        let parent = self.path.parent().ok_or(Error::Unwritable)?;
        fs::create_dir_all(parent).map_err(|_| Error::Unwritable)?;
        let _lock =
            crate::store::try_catalog_write_lock(&self.path).map_err(|_| Error::Unwritable)?;
        let mut rows = self.strict_document()?;
        let index = reviewed
            .map(|old| {
                let index = rows
                    .iter()
                    .position(|row| row.get("id").and_then(Value::as_str) == Some(old.id.as_str()))
                    .ok_or(Error::MissingOrUnsupported)?;
                if inspection_digest(&rows[index])? != old.revision {
                    return Err(Error::InvalidDefinition);
                }
                let previous = read_websocket(&rows[index])?;
                if matches!(&token, NativeTunnelPassword::Keep)
                    && previous
                        .auth_token
                        .as_deref()
                        .is_some_and(|saved| !saved.is_empty())
                    && previous.url != configured.url
                {
                    return Err(Error::Credential);
                }
                Ok(index)
            })
            .transpose()?;

        let encrypted = match token {
            NativeTunnelPassword::Keep => None,
            NativeTunnelPassword::Clear => Some(None),
            NativeTunnelPassword::Replace(secret) => {
                if secret.is_empty() {
                    return Err(Error::InvalidDefinition);
                }
                let key = self.credential_write_key(parent, &rows, no_protected_connections)?;
                Some(Some(
                    encrypt_field(&secret, &key).map_err(|_| Error::Credential)?,
                ))
            }
        };

        let mut row = index.map(|index| rows[index].clone()).unwrap_or_else(|| {
            serde_json::json!({"id": uuid::Uuid::new_v4().to_string(), "kind": "websocket", "websocket": {}})
        });
        row["name"] = Value::String(name.into());
        let fields = row
            .get_mut("websocket")
            .and_then(Value::as_object_mut)
            .ok_or(Error::Unreadable)?;
        for key in [
            "enabled",
            "url",
            "mode",
            "connectTimeoutSecs",
            "pingIntervalSecs",
        ] {
            replace_optional(fields, key, value.get(key).cloned());
        }
        if let Some(token) = encrypted {
            replace_optional(fields, "authToken", token.map(Value::String));
        }
        let saved = summary(&row)?;
        if let Some(index) = index {
            rows[index] = row;
        } else {
            rows.push(row);
        }
        self.persist(parent, &validated_document(rows)?)?;
        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_is_redacted_and_a_changed_relay_requires_its_own_credential() {
        let root = tempfile::tempdir().unwrap();
        let backend = NativeTunnelFile {
            path: root.path().join("tunnels.json"),
            keys: crate::secrets::KeyBackend::File,
            inspections: Default::default(),
        };
        let relay = WebSocketTunnelConfig {
            enabled: true,
            url: "ws://127.0.0.1:19080/relay".into(),
            auth_token: None,
            headers: None,
            connect_timeout_secs: Some(3),
            ping_interval_secs: Some(0),
            mode: Some(datazen_ui_api::WebSocketMode::DatazenV1),
        };
        let created = backend
            .save_websocket(
                None,
                "Relay",
                relay.clone(),
                NativeTunnelPassword::Replace("fixture-only-token".into()),
                || true,
            )
            .unwrap();
        let snapshot = backend.websocket(&created.id).unwrap();
        assert!(snapshot.token_configured);
        assert!(snapshot.relay.auth_token.is_none());
        let before = fs::read(&backend.path).unwrap();
        assert!(!String::from_utf8_lossy(&before).contains("fixture-only-token"));

        let mut moved = relay.clone();
        moved.url = "ws://127.0.0.1:19081/relay".into();
        assert!(matches!(
            backend.save_websocket(
                Some(&snapshot),
                "Moved",
                moved.clone(),
                NativeTunnelPassword::Keep,
                || false
            ),
            Err(Error::Credential)
        ));
        assert_eq!(fs::read(&backend.path).unwrap(), before);

        backend
            .save_websocket(
                Some(&snapshot),
                "Moved",
                moved,
                NativeTunnelPassword::Clear,
                || false,
            )
            .unwrap();
        assert!(!backend.websocket(&created.id).unwrap().token_configured);
        assert!(backend
            .save_websocket(
                Some(&snapshot),
                "Stale",
                relay,
                NativeTunnelPassword::Keep,
                || false
            )
            .is_err());
    }
}
