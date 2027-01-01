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
