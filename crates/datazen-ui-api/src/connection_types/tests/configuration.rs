use super::*;

#[test]
fn ssl_mode_keeps_the_react_literals() {
    let table = [
        (SslMode::Disable, "disable"),
        (SslMode::Prefer, "prefer"),
        (SslMode::Require, "require"),
        (SslMode::VerifyCa, "verifyCa"),
        (SslMode::VerifyFull, "verifyFull"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: SslMode = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn database_type_stays_a_plain_string_until_t095_lands() {
    // generated.ts is a per-build literal union; the alias is the
    // honest mirror (driver-api's own decision), so any engine id is
    // legal — including ones this build's registry never listed.
    let engine: DatabaseType = String::from("postgresql");
    let mut config = minimal_connection_config();
    config.database_type = engine;
    assert_eq!(config.database_type, "postgresql");
    config.database_type = "superset".to_owned();
    let wire = encode(&config);
    assert_eq!(wire["databaseType"], "superset");
}

#[test]
fn a_minimal_connection_serializes_to_exactly_its_four_required_keys() {
    // Every `?:` field of the form's shape stays absent — the facade's
    // optionality rule: absent stays absent.
    let wire = encode(&minimal_connection_config());
    assert_eq!(
        wire,
        serde_json::json!({
            "id": "c1",
            "name": "Local Postgres",
            "databaseType": "postgresql",
            "sslMode": "disable",
        })
    );
    let back: ConnectionConfig = decode(wire);
    assert_eq!(back, minimal_connection_config());
}

#[test]
fn a_full_connection_round_trips_the_camel_case_wire() {
    let config = ConnectionConfig {
        host: Some("db.example.com".into()),
        port: Some(5432),
        database: Some("app".into()),
        schema: Some("public".into()),
        username: Some("app".into()),
        password: Some("secret".into()),
        ssl_mode: SslMode::VerifyFull,
        connection_timeout: Some(15),
        max_pool_size: Some(4),
        ssh_tunnel: None,
        tunnel_kind: Some(TunnelKind::HttpProxy),
        tunnel_id: Some("t1".into()),
        http_proxy_tunnel: Some(HttpProxyTunnelConfig {
            enabled: true,
            host: "proxy.example.com".into(),
            port: 3128,
            scheme: HttpProxyScheme::Https,
            username: None,
            password: None,
            headers: None,
            connect_timeout_secs: Some(30),
        }),
        websocket_tunnel: None,
        color_tag: Some("#aabbcc".into()),
        group: Some("Prod".into()),
        last_connected_at: Some("2026-01-02T03:04:05Z".into()),
        server_version: Some("16.2".into()),
        options: None,
        read_only: Some(true),
        pinned: Some(false),
        ..minimal_connection_config()
    };
    let wire = encode(&config);
    assert_eq!(wire["port"], 5432);
    assert_eq!(wire["sslMode"], "verifyFull");
    assert_eq!(wire["connectionTimeout"], 15);
    assert_eq!(wire["maxPoolSize"], 4);
    assert_eq!(wire["tunnelKind"], "httpProxy");
    assert_eq!(wire["tunnelId"], "t1");
    assert_eq!(wire["httpProxyTunnel"]["scheme"], "https");
    assert_eq!(wire["httpProxyTunnel"]["connectTimeoutSecs"], 30);
    assert_eq!(wire["colorTag"], "#aabbcc");
    assert_eq!(wire["group"], "Prod");
    assert_eq!(wire["lastConnectedAt"], "2026-01-02T03:04:05Z");
    assert_eq!(wire["serverVersion"], "16.2");
    assert_eq!(wire["readOnly"], true);
    assert_eq!(wire["pinned"], false);
    let back: ConnectionConfig = decode(wire);
    assert_eq!(back, config);
}

#[test]
fn connection_options_carry_opaque_driver_settings() {
    let mut options = serde_json::Map::new();
    options.insert("topology".into(), serde_json::json!({ "mode": "cluster" }));
    let config = ConnectionConfig {
        options: Some(options),
        ..minimal_connection_config()
    };
    let wire = encode(&config);
    assert_eq!(wire["options"]["topology"]["mode"], "cluster");
    let back: ConnectionConfig = decode(wire);
    assert_eq!(
        back.options.as_ref().and_then(|o| o.get("topology")),
        Some(&serde_json::json!({ "mode": "cluster" }))
    );
    // Absent options stay absent.
    assert!(encode(&minimal_connection_config())
        .get("options")
        .is_none());
}

#[test]
fn server_info_and_driver_capabilities_pin_their_fields() {
    let info = ServerInfo {
        server_version: "16.2".into(),
        server_type: "PostgreSQL".into(),
    };
    assert_eq!(
        encode(&info),
        serde_json::json!({ "serverVersion": "16.2", "serverType": "PostgreSQL" })
    );

    // Six required booleans — no optionality anywhere on the surface
    // (the four-boolean shape was `types/connection.ts`'s lagging copy;
    // `types/index.ts`, the authoritative pair, carries all six).
    let caps = DriverCapabilities {
        supports_cancel_query: true,
        supports_query_execution_cancel: false,
        supports_explain: true,
        supports_streaming_results: false,
        supports_offset: true,
        has_schema_level: false,
    };
    assert_eq!(
        encode(&caps),
        serde_json::json!({
            "supportsCancelQuery": true,
            "supportsQueryExecutionCancel": false,
            "supportsExplain": true,
            "supportsStreamingResults": false,
            "supportsOffset": true,
            "hasSchemaLevel": false,
        })
    );
    // The kernel's own wire struct carries a seventh boolean
    // (`hasMultiDatabase`) the frontend view leaves out — decoding it
    // is a noop, not an error.
    let from_kernel: DriverCapabilities = decode(serde_json::json!({
        "supportsCancelQuery": true,
        "supportsQueryExecutionCancel": false,
        "supportsExplain": true,
        "supportsStreamingResults": false,
        "supportsOffset": true,
        "hasSchemaLevel": true,
        "hasMultiDatabase": false,
    }));
    assert_eq!(from_kernel.has_schema_level, true);
}
