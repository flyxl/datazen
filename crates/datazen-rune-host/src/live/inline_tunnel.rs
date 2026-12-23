//! Adapt unsaved form fields for the Native connection worker.
use datazen_driver_api::{ConnectionConfig, SshTunnelConfig, TunnelKind};
use datazen_ui_api::{NativeInlineTunnel, NativeSshLegEdit, NativeTunnelPassword};

fn supplied(secret: NativeTunnelPassword) -> Option<String> {
    match secret {
        NativeTunnelPassword::Replace(value) if !value.is_empty() => Some(value),
        _ => None,
    }
}

fn leg(fields: NativeSshLegEdit) -> SshTunnelConfig {
    SshTunnelConfig {
        enabled: true,
        host: fields.host,
        port: fields.port,
        username: fields.username,
        auth_method: fields.auth.as_str().into(),
        password: supplied(fields.password),
        private_key_path: fields.key_path,
        passphrase: supplied(fields.passphrase),
        jump: None,
    }
}

pub(super) fn apply(config: &mut ConnectionConfig, tunnel: NativeInlineTunnel) {
    config.tunnel_id = None;
    config.tunnel_kind = Some(match tunnel {
        NativeInlineTunnel::Ssh(edit) => {
            let mut target = leg(edit.target);
            target.jump = edit.jump.map(|jump| Box::new(leg(jump)));
            config.ssh_tunnel = Some(target);
            TunnelKind::Ssh
        }
        NativeInlineTunnel::HttpProxy(proxy) => {
            config.http_proxy_tunnel = Some(datazen_driver_api::HttpProxyTunnelConfig {
                enabled: proxy.enabled,
                host: proxy.host,
                port: proxy.port,
                scheme: proxy.scheme.as_str().into(),
                username: proxy.username,
                password: proxy.password,
                headers: proxy.headers.map(|headers| headers.into_iter().collect()),
                connect_timeout_secs: proxy.connect_timeout_secs.unwrap_or(30),
            });
            TunnelKind::HttpProxy
        }
        NativeInlineTunnel::WebSocket(relay) => {
            config.websocket_tunnel = Some(datazen_driver_api::WebSocketTunnelConfig {
                enabled: relay.enabled,
                url: relay.url,
                auth_token: relay.auth_token,
                headers: relay.headers.map(|headers| headers.into_iter().collect()),
                connect_timeout_secs: relay.connect_timeout_secs.unwrap_or(30),
                ping_interval_secs: relay.ping_interval_secs.unwrap_or(30),
                mode: relay
                    .mode
                    .unwrap_or(datazen_ui_api::WebSocketMode::DatazenV1)
                    .as_str()
                    .into(),
            });
            TunnelKind::WebSocket
        }
    });
}
