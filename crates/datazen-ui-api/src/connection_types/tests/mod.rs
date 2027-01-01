use super::*;

mod compatibility;
mod configuration;
mod metadata;
mod tunnels;

// No React test suite backs this file — these tests are the port's
// own pins: every literal table, the null/absent two-state of every
// optional family, the recursion the tree shapes promise, and the
// camelCase wire. No `Default` pins: the file declares no initial
// constants (see module docs).

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

fn encode<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or_else(|error| panic!("wire encode failed: {error}"))
}

fn minimal_connection_config() -> ConnectionConfig {
    ConnectionConfig {
        id: "c1".into(),
        name: "Local Postgres".into(),
        database_type: "postgresql".into(),
        host: None,
        port: None,
        database: None,
        schema: None,
        username: None,
        password: None,
        ssl_mode: SslMode::Disable,
        connection_timeout: None,
        max_pool_size: None,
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
        read_only: None,
        pinned: None,
    }
}

fn ssh_tunnel(jump: Option<Box<SshTunnelConfig>>) -> SshTunnelConfig {
    SshTunnelConfig {
        enabled: true,
        host: "bastion.example.com".into(),
        port: 22,
        username: "deploy".into(),
        auth_method: SshAuthMethod::PrivateKey,
        password: None,
        private_key_path: Some("~/.ssh/id_ed25519".into()),
        passphrase: None,
        jump,
    }
}
