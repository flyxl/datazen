use super::*;

#[test]
fn ssh_auth_method_keeps_the_react_literals() {
    let table = [
        (SshAuthMethod::Password, "password"),
        (SshAuthMethod::PrivateKey, "private_key"),
        (SshAuthMethod::Agent, "agent"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: SshAuthMethod = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn tunnel_kind_keeps_the_react_literals() {
    let table = [
        (TunnelKind::None, "none"),
        (TunnelKind::Ssh, "ssh"),
        (TunnelKind::HttpProxy, "httpProxy"),
        (TunnelKind::WebSocket, "websocket"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: TunnelKind = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn tunnel_inline_unions_keep_the_react_literals() {
    let schemes = [
        (HttpProxyScheme::Http, "http"),
        (HttpProxyScheme::Https, "https"),
    ];
    for (value, literal) in schemes {
        assert_eq!(value.as_str(), literal);
        let parsed: HttpProxyScheme = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
    let modes = [
        (WebSocketMode::DatazenV1, "datazen_v1"),
        (WebSocketMode::RawBinary, "raw_binary"),
    ];
    for (value, literal) in modes {
        assert_eq!(value.as_str(), literal);
        let parsed: WebSocketMode = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
    let kinds = [
        (SavedTunnelKind::Ssh, "ssh"),
        (SavedTunnelKind::HttpProxy, "httpProxy"),
        (SavedTunnelKind::WebSocket, "websocket"),
    ];
    for (value, literal) in kinds {
        assert_eq!(value.as_str(), literal);
        let parsed: SavedTunnelKind = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn ssh_tunnel_config_round_trips_with_a_recursive_jump_hop() {
    let tunnel = ssh_tunnel(Some(Box::new(ssh_tunnel(None))));
    let wire = encode(&tunnel);
    assert_eq!(wire["authMethod"], "private_key");
    assert_eq!(wire["privateKeyPath"], "~/.ssh/id_ed25519");
    assert_eq!(wire["jump"]["host"], "bastion.example.com");
    // `?:` credentials stay absent when unset.
    assert!(wire.get("password").is_none());
    assert!(wire.get("passphrase").is_none());
    assert!(wire["jump"].get("jump").is_none());
    let back: SshTunnelConfig = decode(wire);
    assert_eq!(back, tunnel);
    // The password union member still round-trips when present.
    let with_password = SshTunnelConfig {
        password: Some("hunter2".into()),
        ..ssh_tunnel(None)
    };
    assert_eq!(encode(&with_password)["password"], "hunter2");
}

#[test]
fn saved_tunnels_reference_one_of_the_three_real_strategies() {
    let tunnel = SavedTunnel {
        id: "t1".into(),
        name: "Prod Bastion".into(),
        kind: SavedTunnelKind::Ssh,
        ssh: Some(ssh_tunnel(None)),
        http_proxy: None,
        websocket: None,
    };
    let wire = encode(&tunnel);
    assert_eq!(wire["kind"], "ssh");
    assert_eq!(wire["ssh"]["authMethod"], "private_key");
    // Only one leg is populated; the others stay absent.
    assert!(wire.get("httpProxy").is_none());
    assert!(wire.get("websocket").is_none());
    let back: SavedTunnel = decode(wire);
    assert_eq!(back, tunnel);
}

#[test]
fn websocket_tunnels_round_trip_their_camel_case_wire() {
    // The one struct of the file the coder's tests never serialized —
    // a mutant that dropped this struct's camelCase rename (or its
    // `?:` skips) survived the whole round untouched.
    let mut headers = BTreeMap::new();
    headers.insert("X-Datazen".to_owned(), "1".to_owned());
    let tunnel = WebSocketTunnelConfig {
        enabled: true,
        url: "wss://relay.example.com/v1/tunnel".to_owned(),
        auth_token: Some("tok".to_owned()),
        headers: Some(headers),
        connect_timeout_secs: Some(30),
        ping_interval_secs: Some(15),
        mode: Some(WebSocketMode::DatazenV1),
    };
    let wire = encode(&tunnel);
    assert_eq!(wire["url"], "wss://relay.example.com/v1/tunnel");
    assert_eq!(wire["authToken"], "tok");
    assert_eq!(wire["headers"]["X-Datazen"], "1");
    assert_eq!(wire["connectTimeoutSecs"], 30);
    assert_eq!(wire["pingIntervalSecs"], 15);
    assert_eq!(wire["mode"], "datazen_v1");
    let back: WebSocketTunnelConfig = decode(wire);
    assert_eq!(back, tunnel);
    // Bare relay: exactly the two required keys — the `?:` legs absent.
    let bare = WebSocketTunnelConfig {
        enabled: true,
        url: "wss://relay.example.com/v1/tunnel".to_owned(),
        auth_token: None,
        headers: None,
        connect_timeout_secs: None,
        ping_interval_secs: None,
        mode: None,
    };
    assert_eq!(
        encode(&bare),
        serde_json::json!({
            "enabled": true,
            "url": "wss://relay.example.com/v1/tunnel",
        })
    );
}

#[test]
fn saved_tunnels_carry_their_tunnel_legs_under_the_facade_keys() {
    // The coder's saved-tunnel pin kept every leg `None`, so a dropped
    // camelCase rename on the struct survived — the single-word keys
    // don't show it; `httpProxy` and the websocket leg's fields do.
    let http = SavedTunnel {
        id: "t2".into(),
        name: "Prod Proxy".into(),
        kind: SavedTunnelKind::HttpProxy,
        ssh: None,
        http_proxy: Some(HttpProxyTunnelConfig {
            enabled: true,
            host: "proxy.example.com".into(),
            port: 3128,
            scheme: HttpProxyScheme::Http,
            username: None,
            password: None,
            headers: None,
            connect_timeout_secs: None,
        }),
        websocket: None,
    };
    let wire = encode(&http);
    assert_eq!(wire["kind"], "httpProxy");
    assert_eq!(wire["httpProxy"]["scheme"], "http");
    assert_eq!(wire["httpProxy"]["port"], 3128);
    assert!(wire.get("ssh").is_none());
    assert!(wire.get("websocket").is_none());
    let back: SavedTunnel = decode(wire);
    assert_eq!(back, http);

    let relay = SavedTunnel {
        id: "t3".into(),
        name: "Relay".into(),
        kind: SavedTunnelKind::WebSocket,
        ssh: None,
        http_proxy: None,
        websocket: Some(WebSocketTunnelConfig {
            enabled: true,
            url: "wss://relay.example.com/v1/tunnel".into(),
            auth_token: None,
            headers: None,
            connect_timeout_secs: None,
            ping_interval_secs: None,
            mode: Some(WebSocketMode::RawBinary),
        }),
    };
    let wire = encode(&relay);
    assert_eq!(wire["kind"], "websocket");
    assert_eq!(
        wire["websocket"]["url"],
        "wss://relay.example.com/v1/tunnel"
    );
    assert_eq!(wire["websocket"]["mode"], "raw_binary");
    let back: SavedTunnel = decode(wire);
    assert_eq!(back, relay);
}

#[test]
fn a_bare_http_proxy_tunnel_serializes_to_exactly_its_four_required_keys() {
    // The coder's full-connection pin only asserted specific keys, so
    // dropping the `?:` skips on username/password/headers survived —
    // `None` would have ridden the wire as explicit nulls unnoticed.
    let bare = HttpProxyTunnelConfig {
        enabled: true,
        host: "proxy.example.com".into(),
        port: 3128,
        scheme: HttpProxyScheme::Http,
        username: None,
        password: None,
        headers: None,
        connect_timeout_secs: None,
    };
    assert_eq!(
        encode(&bare),
        serde_json::json!({
            "enabled": true,
            "host": "proxy.example.com",
            "port": 3128,
            "scheme": "http",
        })
    );
    let back: HttpProxyTunnelConfig = decode(encode(&bare));
    assert_eq!(back, bare);
}
