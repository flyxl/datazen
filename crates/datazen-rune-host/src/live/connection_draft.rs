//! Build saved and new connection records without leaking inactive fields.
//! Connection tests keep the chosen route alive until the driver returns.
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen_driver_api::{ConnectionConfig, DriverError, SslMode};
use datazen_driver_bundle::operations as ops;
use datazen_ui_api::{ConnectionDraft, ConnectionProbeError};
use std::path::Path;

pub(super) enum ProbeRoute {
    Standard,
    DirectKv,
}

pub(super) async fn probe_connection(
    data_dir: &Path,
    registry: &DriverRegistry,
    config: ConnectionConfig,
    route: ProbeRoute,
) -> Result<(), ConnectionProbeError> {
    use ConnectionProbeError as Error;

    let driver = registry
        .get(&config.database_type)
        .await
        .ok_or(Error::Unavailable)?;
    let (config, _tunnel) = match route {
        ProbeRoute::Standard => crate::live_tunnels::route::open(data_dir, config, driver.as_ref())
            .await
            .map_err(|_| Error::TunnelUnavailable)?,
        ProbeRoute::DirectKv => (config, None),
    };
    match tokio::time::timeout(
        std::time::Duration::from_secs(6),
        driver.test_connection(&config),
    )
    .await
    {
        Ok(Ok(_)) => Ok(()),
        // This form distinguishes our deadline from a failed driver call.
        Ok(Err(_)) if matches!(route, ProbeRoute::DirectKv) => Err(Error::CannotConnect),
        Ok(Err(DriverError::AuthenticationFailed(_))) => Err(Error::AuthenticationFailed),
        Ok(Err(DriverError::ConnectionTimeout)) | Err(_) => Err(Error::TimedOut),
        Ok(Err(_)) => Err(Error::CannotConnect),
    }
}

pub(super) fn probe_draft(
    draft: &ConnectionDraft,
    id: String,
    supported_tcp: bool,
) -> Result<ConnectionConfig, ConnectionProbeError> {
    let engine = draft.engine.trim();
    // Only linked TCP engines. A file-driver test could create a database,
    // and key-value profiles need their topology and TLS options first.
    if ops::key_value(engine) || !supported_tcp {
        return Err(ConnectionProbeError::Unavailable);
    }
    if draft.address.trim().is_empty() {
        return Err(ConnectionProbeError::MissingAddress);
    }
    let config = connection_draft_record(draft, id, 4, false)
        .map_err(|_| ConnectionProbeError::InvalidAddress)?;
    if config.host.as_deref().is_none_or(str::is_empty) || config.port == Some(0) {
        return Err(ConnectionProbeError::InvalidAddress);
    }
    Ok(config)
}

pub(super) fn connection_draft_record(
    draft: &ConnectionDraft,
    id: String,
    timeout: u32,
    uses_file_path: bool,
) -> Result<ConnectionConfig, String> {
    let endpoint = if uses_file_path {
        if draft.database.trim().is_empty() {
            return Err("a database file path is required".into());
        }
        None
    } else {
        let address = draft.address.trim();
        if address.is_empty() {
            return Err("address is required".into());
        }
        Some(match address.rsplit_once(':') {
            Some((host, port)) => (
                host,
                Some(port.parse::<u16>().map_err(|_| {
                    String::from("the address must be host or host:port with a numeric port")
                })?),
            ),
            None => (address, None),
        })
    };
    Ok(record(draft, id, timeout, endpoint))
}

pub(super) fn saved_connection_draft_record(
    draft: &ConnectionDraft,
    id: String,
    port: &str,
    timeout: u32,
    uses_file_path: bool,
) -> Result<ConnectionConfig, ConnectionProbeError> {
    if uses_file_path {
        return connection_draft_record(draft, id, timeout, true)
            .map_err(|_| ConnectionProbeError::MissingAddress);
    }
    let host = draft.address.trim();
    if host.is_empty() {
        return Err(ConnectionProbeError::MissingAddress);
    }
    let port = match port.trim() {
        "" => None,
        value => Some(
            value
                .parse::<std::num::NonZeroU16>()
                .map_err(|_| ConnectionProbeError::InvalidAddress)?
                .get(),
        ),
    };
    Ok(record(draft, id, timeout, Some((host, port))))
}

fn record(
    draft: &ConnectionDraft,
    id: String,
    timeout: u32,
    endpoint: Option<(&str, Option<u16>)>,
) -> ConnectionConfig {
    ConnectionConfig {
        id,
        name: draft.display_name().to_owned(),
        database_type: draft.engine.trim().to_owned(),
        host: endpoint.map(|(host, _)| host.to_owned()),
        port: endpoint.and_then(|(_, port)| port),
        database: (!draft.database.is_empty()).then(|| draft.database.clone()),
        schema: None,
        username: (endpoint.is_some() && !draft.username.is_empty())
            .then(|| draft.username.clone()),
        password: (endpoint.is_some() && !draft.password.is_empty())
            .then(|| draft.password.clone()),
        ssl_mode: SslMode::default(),
        connection_timeout: timeout,
        max_pool_size: 10,
        ssh_tunnel: None,
        tunnel_kind: None,
        tunnel_id: None,
        http_proxy_tunnel: None,
        websocket_tunnel: None,
        color_tag: None,
        group: None,
        last_connected_at: None,
        server_version: None,
        options: None,
        read_only: false,
        pinned: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_endpoints_keep_credentials_out_of_both_drafts() {
        let mut draft = ConnectionDraft {
            username: "fixture".into(),
            password: "fixture".into(),
            address: "ignored".into(),
            ..Default::default()
        };
        assert!(connection_draft_record(&draft, "id".into(), 30, true).is_err());
        assert!(matches!(
            saved_connection_draft_record(&draft, "id".into(), "9", 30, true),
            Err(ConnectionProbeError::MissingAddress)
        ));
        draft.database = "test.db".into();
        for config in [
            connection_draft_record(&draft, "id".into(), 30, true).unwrap(),
            saved_connection_draft_record(&draft, "id".into(), "9", 30, true).unwrap(),
        ] {
            assert!(config.username.is_none() && config.password.is_none());
            assert!(config.host.is_none() && config.port.is_none());
            assert_eq!(config.database.as_deref(), Some("test.db"));
        }
    }

    #[test]
    fn separate_port_preserves_ipv6_and_probes_reject_zero() {
        let mut draft = ConnectionDraft {
            address: " ::1 ".into(),
            ..Default::default()
        };
        let record =
            saved_connection_draft_record(&draft, "id".into(), " 4040 ", 4, false).unwrap();
        assert_eq!(record.host.as_deref(), Some("::1"));
        assert_eq!(record.port, Some(4040));
        assert!(matches!(
            saved_connection_draft_record(&draft, "id".into(), "0", 4, false),
            Err(ConnectionProbeError::InvalidAddress)
        ));
        draft.address = "host:0".into();
        assert!(matches!(
            probe_draft(&draft, "id".into(), true),
            Err(ConnectionProbeError::InvalidAddress)
        ));
        draft.address = "host:4040".into();
        let config = probe_draft(&draft, "id".into(), true).unwrap();
        assert_eq!(config.host.as_deref(), Some("host"));
        assert_eq!(config.port, Some(4040));
        assert_eq!(config.connection_timeout, 4);
    }
}
