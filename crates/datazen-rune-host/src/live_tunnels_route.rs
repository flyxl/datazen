//! Own a shared forwarder for the lifetime of a Native SQL connection.
use datazen_driver_api::{ConnectionConfig, DatabaseDriver, DriverCategory, TunnelKind};
use std::{borrow::Cow, path::Path};

pub(crate) enum Lease {
    #[cfg(unix)]
    Ssh(datazen::tunnel::SshTunnel),
    #[cfg(unix)]
    HttpProxy(datazen::tunnel::HttpProxyTunnel),
    #[cfg(unix)]
    WebSocket(datazen::tunnel::WebSocketTunnel),
}

impl Lease {
    #[cfg(unix)]
    fn local_port(&self) -> u16 {
        match self {
            Self::Ssh(tunnel) => tunnel.local_port(),
            Self::HttpProxy(tunnel) => tunnel.local_port(),
            Self::WebSocket(tunnel) => tunnel.local_port(),
        }
    }
}

pub(super) fn requires_forwarding(config: &ConnectionConfig) -> bool {
    config.tunnel_id.is_some()
        || match config.tunnel_kind {
            Some(kind) => kind != TunnelKind::None,
            None => {
                config.ssh_tunnel.as_ref().is_some_and(|ssh| ssh.enabled)
                    || config
                        .http_proxy_tunnel
                        .as_ref()
                        .is_some_and(|proxy| proxy.enabled)
                    || config
                        .websocket_tunnel
                        .as_ref()
                        .is_some_and(|relay| relay.enabled)
            }
        }
}

/// Retain the original endpoint on direct routes. A forwarder owns the temporary
/// loopback endpoint; only that case may need a copy of the profile.
pub(crate) async fn open<'a>(
    data: &Path,
    config: Cow<'a, ConnectionConfig>,
    driver: &dyn DatabaseDriver,
) -> Result<(Cow<'a, ConnectionConfig>, Option<Lease>), &'static str> {
    if !requires_forwarding(&config) {
        return Ok((config, None));
    }
    let Some(default_port) = driver
        .default_port()
        .filter(|_| driver.driver_category() == DriverCategory::Sql)
    else {
        return Err("This operation cannot open the configured tunnel.");
    };

    #[cfg(not(unix))]
    {
        let _ = (data, default_port);
        Err("Native forwarding is unavailable on this platform.")
    }
    #[cfg(unix)]
    {
        use super::authority_host;
        use datazen_driver_api::SslMode;

        let port = config.port.unwrap_or(default_port);
        let host = config
            .host
            .as_deref()
            .filter(|host| port != 0 && authority_host(host))
            .ok_or("The tunnel needs a valid database host and port.")?;
        if matches!(config.ssl_mode, SslMode::VerifyFull) {
            return Err("Native forwarding cannot preserve the database TLS hostname.");
        }

        let definition = definition(data, &config)?;
        let lease = match definition {
            Definition::Ssh(ssh) => start_ssh(data, &ssh, host, port).await?,
            Definition::WebSocket(relay) => Lease::WebSocket(
                datazen::tunnel::WebSocketTunnel::start(&relay, host, port)
                    .await
                    .map_err(|_| "The WebSocket tunnel could not be opened.")?,
            ),
            Definition::HttpProxy(proxy) => {
                validate_proxy(&proxy)?;
                Lease::HttpProxy(
                    datazen::tunnel::HttpProxyTunnel::start(&proxy, host, port)
                        .await
                        .map_err(|_| "The HTTP CONNECT tunnel could not be opened.")?,
                )
            }
        };
        let mut config = config;
        let endpoint = config.to_mut();
        endpoint.host = Some("127.0.0.1".into());
        endpoint.port = Some(lease.local_port());
        endpoint.tunnel_kind = Some(TunnelKind::None);
        endpoint.tunnel_id = None;
        endpoint.ssh_tunnel = None;
        endpoint.http_proxy_tunnel = None;
        endpoint.websocket_tunnel = None;
        Ok((config, Some(lease)))
    }
}

#[cfg(unix)]
enum Definition {
    Ssh(datazen_driver_api::SshTunnelConfig),
    HttpProxy(datazen_driver_api::HttpProxyTunnelConfig),
    WebSocket(datazen_driver_api::WebSocketTunnelConfig),
}

#[cfg(unix)]
fn definition(data: &Path, config: &ConnectionConfig) -> Result<Definition, &'static str> {
    use super::{summary, NativeTunnelFile};
    use datazen_ui_api::SavedTunnelKind;

    if let Some(id) = config.tunnel_id.as_deref() {
        let catalog = NativeTunnelFile::new(data);
        let rows = catalog
            .strict_document()
            .map_err(|_| "The saved tunnel is unavailable.")?;
        let row = rows
            .iter()
            .find(|row| row.get("id").and_then(serde_json::Value::as_str) == Some(id))
            .ok_or("The saved tunnel is unavailable.")?;
        return match summary(row)
            .map_err(|_| "The saved tunnel is invalid.")?
            .kind
        {
            SavedTunnelKind::Ssh => catalog
                .unlock_ssh_definition(row)
                .ok()
                .and_then(|saved| saved.ssh)
                .map(Definition::Ssh)
                .ok_or("The saved SSH tunnel or its credentials are unavailable."),
            SavedTunnelKind::HttpProxy => catalog
                .unlock_http_proxy(row)
                .map(Definition::HttpProxy)
                .map_err(|_| "The saved HTTP proxy or its credentials are unavailable."),
            SavedTunnelKind::WebSocket => catalog
                .unlock_websocket(row)
                .map(Definition::WebSocket)
                .map_err(|_| "The saved WebSocket relay or its credentials are unavailable."),
        };
    }
    let kind = config.tunnel_kind.unwrap_or_else(|| {
        if config.ssh_tunnel.as_ref().is_some_and(|ssh| ssh.enabled) {
            TunnelKind::Ssh
        } else if config
            .http_proxy_tunnel
            .as_ref()
            .is_some_and(|proxy| proxy.enabled)
        {
            TunnelKind::HttpProxy
        } else {
            TunnelKind::WebSocket
        }
    });
    match kind {
        TunnelKind::Ssh => config
            .ssh_tunnel
            .as_ref()
            .filter(|ssh| ssh.enabled)
            .cloned()
            .map(Definition::Ssh)
            .ok_or("The SSH tunnel is invalid or unavailable."),
        TunnelKind::HttpProxy => config
            .http_proxy_tunnel
            .as_ref()
            .filter(|proxy| proxy.enabled)
            .cloned()
            .map(Definition::HttpProxy)
            .ok_or("The HTTP proxy is invalid or unavailable."),
        TunnelKind::WebSocket => config
            .websocket_tunnel
            .as_ref()
            .filter(|relay| relay.enabled)
            .cloned()
            .map(Definition::WebSocket)
            .ok_or("The WebSocket relay is invalid or unavailable."),
        _ => Err("This connection uses an unsupported tunnel type."),
    }
}

#[cfg(unix)]
pub(super) fn validate_proxy(
    proxy: &datazen_driver_api::HttpProxyTunnelConfig,
) -> Result<(), &'static str> {
    if !proxy.enabled
        || proxy.port == 0
        || proxy.connect_timeout_secs == 0
        || !super::authority_host(&proxy.host)
        || !(proxy.scheme.eq_ignore_ascii_case("http")
            || proxy.scheme.eq_ignore_ascii_case("https"))
    {
        return Err("The HTTP proxy is invalid or unavailable.");
    }
    Ok(())
}

#[cfg(unix)]
async fn start_ssh(
    data: &Path,
    ssh: &datazen_driver_api::SshTunnelConfig,
    host: &str,
    port: u16,
) -> Result<Lease, &'static str> {
    let (_lock, known_hosts) =
        super::probe::known_hosts(data).map_err(|_| "The SSH trust store is unavailable.")?;
    let lease = tokio::time::timeout(
        std::time::Duration::from_secs(15),
        datazen::tunnel::SshTunnel::start(ssh, host, port, known_hosts.clone()),
    )
    .await
    .map_err(|_| "The SSH tunnel timed out.")?
    .map_err(|_| "The SSH tunnel could not be opened.")?;
    if known_hosts.write_failed() {
        return Err("The SSH host key could not be saved.");
    }
    Ok(Lease::Ssh(lease))
}
