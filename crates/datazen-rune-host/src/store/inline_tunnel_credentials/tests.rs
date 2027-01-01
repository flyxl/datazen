use super::*;
use crate::store::FileConnectionRepository;

#[test]
fn new_inline_authentication_round_trips_without_plaintext_in_the_profile_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("connections.json");
    let mut repository = FileConnectionRepository::open(&path).unwrap();
    repository.load_key = |root, create| {
        crate::secrets::load_master_key(root, crate::secrets::KeyBackend::File, create)
    };
    let mut config = crate::store::test_support::sqlite_config("inline", None);
    config.database_type = "postgresql".into();
    config.tunnel_kind = Some(datazen_driver_api::TunnelKind::WebSocket);
    config.websocket_tunnel = Some(
        serde_json::from_value(serde_json::json!({
            "url": "ws://127.0.0.1:8070/relay",
            "authToken": "synthetic-inline-token",
            "headers": {"X-Fixture": "synthetic-inline-header"}
        }))
        .unwrap(),
    );
    repository.save_config(config).unwrap();
    let serialized = std::fs::read_to_string(&path).unwrap();
    assert!(serialized.contains(FORMAT_FIELD));
    assert!(!serialized.contains("synthetic-inline-token"));
    assert!(!serialized.contains("synthetic-inline-header"));
    let mut reopened = FileConnectionRepository::open(&path).unwrap();
    reopened.load_key = repository.load_key;
    let records = reopened.read_connections(Some("inline")).unwrap();
    let relay = records[0].websocket_tunnel.as_ref().unwrap();
    assert_eq!(relay.auth_token.as_deref(), Some("synthetic-inline-token"));
    assert_eq!(
        relay.headers.as_ref().unwrap()["X-Fixture"],
        "synthetic-inline-header"
    );
}
