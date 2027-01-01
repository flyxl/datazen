//! Native's versioned encryption for credentials within a connection's inline tunnel.
use super::{
    ConnectionConfig, ConnectionRepositoryError, FileConnectionRepository, StoreFile,
    StoredConnection,
};
use datazen::connection_import::{decrypt_field, encrypt_field};

pub(super) const FORMAT_FIELD: &str = "nativeInlineTunnelSecretFormat";
pub(super) const FORMAT: &str = "aes-256-gcm-v1";

fn unavailable() -> ConnectionRepositoryError {
    ConnectionRepositoryError::BackendUnavailable(
        "the inline tunnel credentials are unavailable".into(),
    )
}

fn visit(
    config: &mut ConnectionConfig,
    mut field: impl FnMut(&mut String) -> Result<(), ConnectionRepositoryError>,
) -> Result<bool, ConnectionRepositoryError> {
    let mut present = false;
    let mut field = |value: &mut String| {
        if value.is_empty() {
            return Ok(());
        }
        present = true;
        field(value)
    };
    let mut next = config.ssh_tunnel.as_mut();
    while let Some(leg) = next {
        for secret in [&mut leg.password, &mut leg.passphrase]
            .into_iter()
            .flatten()
        {
            field(secret)?;
        }
        next = leg.jump.as_deref_mut();
    }
    if let Some(proxy) = config.http_proxy_tunnel.as_mut() {
        if let Some(secret) = proxy.password.as_mut() {
            field(secret)?;
        }
        if let Some(headers) = proxy.headers.as_mut() {
            for secret in headers.values_mut() {
                field(secret)?;
            }
        }
    }
    if let Some(relay) = config.websocket_tunnel.as_mut() {
        if let Some(secret) = relay.auth_token.as_mut() {
            field(secret)?;
        }
        if let Some(headers) = relay.headers.as_mut() {
            for secret in headers.values_mut() {
                field(secret)?;
            }
        }
    }
    Ok(present)
}

pub(super) fn reveal(
    row: &StoredConnection,
    config: &mut ConnectionConfig,
    key: &[u8; 32],
) -> Result<(), ConnectionRepositoryError> {
    if row
        .inline_tunnel_format()
        .and_then(serde_json::Value::as_str)
        != Some(FORMAT)
    {
        return Err(unavailable());
    }
    if !visit(config, |secret| {
        *secret = decrypt_field(secret, key).map_err(|_| unavailable())?;
        Ok(())
    })? {
        return Err(unavailable());
    }
    Ok(())
}

impl FileConnectionRepository {
    pub(super) fn seal_inline_tunnel(
        &self,
        state: &StoreFile,
        config: &mut ConnectionConfig,
        replace_db_password: bool,
    ) -> Result<bool, ConnectionRepositoryError> {
        let id = config.id.clone();
        let mut key = None;
        visit(config, |secret| {
            let key = match key.as_ref() {
                Some(key) => key,
                None => key.insert(
                    self.sealing_key(state, replace_db_password.then_some(id.as_str()))
                        .map_err(|_| unavailable())?,
                ),
            };
            *secret = encrypt_field(secret, key).map_err(|_| unavailable())?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests;
