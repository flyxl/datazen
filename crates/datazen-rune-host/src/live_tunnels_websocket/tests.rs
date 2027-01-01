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

fn old_redacted_relay(mut core: CoreRelay) -> Result<(WebSocketTunnelConfig, bool), Error> {
    let token_configured = core
        .auth_token
        .take()
        .is_some_and(|value| !value.is_empty());
    core.headers = None;
    let json = serde_json::to_value(core).map_err(|_| Error::Unreadable)?;
    let relay = serde_json::from_value(json).map_err(|_| Error::Unreadable)?;
    Ok((relay, token_configured))
}

#[test]
fn typed_redacted_relay_preserves_legacy_wire_and_default_fields() {
    for fixture in [
        serde_json::json!({"url": "ws://127.0.0.1:19080/relay"}),
        serde_json::json!({
            "url": "wss://relay.invalid/路由",
            "enabled": false,
            "mode": "raw_binary",
            "connectTimeoutSecs": 3,
            "pingIntervalSecs": 0,
            "authToken": "synthetic-token-never-returned",
            "headers": {"X-Synthetic-Header": "synthetic-header-never-returned"},
            "unknownFutureField": {"nested": [1,2,3]},
        }),
        serde_json::json!({
            "url": "ws://127.0.0.1:19081/relay",
            "mode": "datazen_v1",
            "authToken": "",
            "headers": {},
        }),
        serde_json::json!({
            "url": "ws://127.0.0.1:19082/relay",
            "authToken": null,
            "headers": null,
        }),
    ] {
        let old_core: CoreRelay = serde_json::from_value(fixture.clone()).unwrap();
        let core = CoreRelay::deserialize(&fixture).unwrap();
        assert_eq!(old_core, core);
        let url_ptr = core.url.as_ptr();
        let (expected, expected_token_configured) = old_redacted_relay(old_core).unwrap();
        let (actual, token_configured) = redacted_relay(core).unwrap();
        assert_eq!(actual.url.as_ptr(), url_ptr);
        assert_eq!(actual, expected);
        assert_eq!(token_configured, expected_token_configured);
        assert!(actual.auth_token.is_none() && actual.headers.is_none());
        let wire = serde_json::to_vec(&actual).unwrap();
        assert_eq!(wire, serde_json::to_vec(&expected).unwrap());
        let public = serde_json::to_value(&actual).unwrap();
        assert!(public.get("authToken").is_none());
        assert!(public.get("headers").is_none());
        assert!(public.get("unknownFutureField").is_none());
    }
    let core =
        CoreRelay::deserialize(&serde_json::json!({"url": "ws://127.0.0.1:19080/relay"})).unwrap();
    let (default, token) = redacted_relay(core).unwrap();
    assert!(default.enabled && !token);
    assert_eq!(default.connect_timeout_secs, Some(30));
    assert_eq!(default.ping_interval_secs, Some(30));
    assert_eq!(default.mode, Some(WebSocketMode::DatazenV1));
}

#[test]
fn borrowed_relay_decoder_and_typed_projection_preserve_failure_semantics() {
    for fixture in [
        serde_json::json!({"url": "ws://127.0.0.1/relay", "enabled": "true"}),
        serde_json::json!({"url": "ws://127.0.0.1/relay", "connectTimeoutSecs": -1}),
        serde_json::json!({"url": "ws://127.0.0.1/relay", "mode": null}),
        serde_json::json!({"url": "ws://127.0.0.1/relay", "headers": {"X-Synthetic": 42}}),
        serde_json::json!({"enabled": true}),
        serde_json::json!(["not", "relay"]),
    ] {
        assert!(serde_json::from_value::<CoreRelay>(fixture.clone()).is_err());
        assert!(CoreRelay::deserialize(&fixture).is_err());
    }
    for mode in ["", "unknown", "DATAZEN_V1", "Raw_Binary", "datazen_v1 "] {
        let fixture = serde_json::json!({"url": "ws://127.0.0.1/relay", "mode": mode});
        let core = CoreRelay::deserialize(&fixture).unwrap();
        assert_eq!(old_redacted_relay(core.clone()), Err(Error::Unreadable));
        assert_eq!(redacted_relay(core), Err(Error::Unreadable));
    }
}

#[test]
fn saved_relay_read_preserves_validation_errors_before_projection() {
    for (kind, relay, expected) in [
        (
            "ssh",
            serde_json::json!({"url":"ws://127.0.0.1/relay"}),
            Error::MissingOrUnsupported,
        ),
        (
            "websocket",
            serde_json::json!({"url":"ws://127.0.0.1/relay","mode":null}),
            Error::Unreadable,
        ),
        (
            "websocket",
            serde_json::json!({"url":"https://127.0.0.1/relay"}),
            Error::InvalidDefinition,
        ),
        (
            "websocket",
            serde_json::json!({"url":"ws://synthetic:fixture@127.0.0.1/relay"}),
            Error::InvalidDefinition,
        ),
        (
            "websocket",
            serde_json::json!({"url":"ws://127.0.0.1/relay","mode":"unknown"}),
            Error::InvalidDefinition,
        ),
    ] {
        let row =
            serde_json::json!({"id":"fixture","name":"Fixture","kind":kind,"websocket":relay});
        assert_eq!(read_websocket(&row), Err(expected));
    }
    let uppercase = serde_json::json!({
        "id":"fixture","name":"Fixture","kind":"websocket",
        "websocket":{"url":"ws://127.0.0.1/relay", "mode":"DATAZEN_V1"}
    });
    let core = read_websocket(&uppercase).unwrap();
    assert_eq!(old_redacted_relay(core.clone()), Err(Error::Unreadable));
    assert_eq!(redacted_relay(core), Err(Error::Unreadable));
}

#[test]
fn native_read_never_returns_headers_or_token_and_does_not_repair_invalid_mode() {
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
        connect_timeout_secs: None,
        ping_interval_secs: None,
        mode: None,
    };
    let saved = backend
        .save_websocket(
            None,
            "Synthetic Relay",
            relay,
            NativeTunnelPassword::Replace("synthetic-token-never-returned".into()),
            || true,
        )
        .unwrap();
    let mut rows = backend.strict_document().unwrap();
    assert_eq!(rows.len(), 1);
    rows[0]["websocket"]["headers"] =
        serde_json::json!({"X-Synthetic": "synthetic-header-never-returned"});
    let before = serde_json::to_vec(&rows).unwrap();
    fs::write(&backend.path, &before).unwrap();
    let loaded = backend.websocket(&saved.id).unwrap();
    assert!(loaded.token_configured);
    assert!(loaded.relay.auth_token.is_none() && loaded.relay.headers.is_none());
    assert_eq!(loaded.relay.connect_timeout_secs, Some(30));
    assert_eq!(loaded.relay.ping_interval_secs, Some(30));
    assert_eq!(loaded.relay.mode, Some(WebSocketMode::DatazenV1));
    let public = serde_json::to_string(&loaded.relay).unwrap();
    assert!(!public.contains("synthetic-token-never-returned"));
    assert!(!public.contains("synthetic-header-never-returned"));
    assert_eq!(fs::read(&backend.path).unwrap(), before);

    // The Core validator lowercases this mode, but the original UI decoder
    // rejected it. A read must not silently repair or accept that input.
    rows[0]["websocket"]["mode"] = serde_json::json!("DATAZEN_V1");
    let bad = serde_json::to_vec(&rows).unwrap();
    fs::write(&backend.path, &bad).unwrap();
    assert!(matches!(
        backend.websocket(&saved.id),
        Err(Error::Unreadable)
    ));
    assert_eq!(fs::read(&backend.path).unwrap(), bad);
}
