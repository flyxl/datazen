//! Redacted WebSocket editor and atomic saved relay updates.
use super::*;
use datazen_driver_api::WebSocketTunnelConfig as CoreRelay;
use datazen_ui_api::{NativeWebSocketDefinition, WebSocketMode, WebSocketTunnelConfig};

// Only the editor's public DTO crosses this boundary. The original driver
// config has already been validated; never relax the UI's closed mode decoder.
fn redacted_relay(core: CoreRelay) -> Result<(WebSocketTunnelConfig, bool), Error> {
    let CoreRelay {
        enabled,
        url,
        auth_token,
        headers: _,
        connect_timeout_secs,
        ping_interval_secs,
        mode,
    } = core;
    let mode = match mode.as_str() {
        "datazen_v1" => WebSocketMode::DatazenV1,
        "raw_binary" => WebSocketMode::RawBinary,
        // The previous UI serde decoder refused unknown and noncanonical case.
        _ => return Err(Error::Unreadable),
    };
    Ok((
        WebSocketTunnelConfig {
            enabled,
            url,
            auth_token: None,
            headers: None,
            connect_timeout_secs: Some(connect_timeout_secs),
            ping_interval_secs: Some(ping_interval_secs),
            mode: Some(mode),
        },
        auth_token.is_some_and(|value| !value.is_empty()),
    ))
}

impl NativeTunnelFile {
    pub(crate) fn websocket(&self, id: &str) -> Result<NativeWebSocketDefinition, Error> {
        let rows = self.strict_document()?;
        let row = rows
            .iter()
            .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
            .ok_or(Error::MissingOrUnsupported)?;
        let public = summary(row)?;
        let (relay, token_configured) = redacted_relay(read_websocket(row)?)?;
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
        let configured = CoreRelay::deserialize(&value).map_err(|_| Error::InvalidDefinition)?;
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
#[path = "live_tunnels_websocket/tests.rs"]
mod tests;
