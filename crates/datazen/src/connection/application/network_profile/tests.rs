use super::*;
use crate::connection::NamespaceTarget;
use serde_json::json;

fn draft() -> ProfileDraft {
    ProfileDraft::new("Fixture", "a-linked-network-driver")
        .with_initial_namespace(NamespaceTarget {
            database: Some("db.with.dot".into()),
            schema: Some("tenant".into()),
            ..Default::default()
        })
        .with_public_option("host", json!("local-fixture"))
        .with_public_option("port", json!(5432))
        .with_public_option("username", json!("fixture"))
}

#[test]
fn maps_explicit_network_fields_to_the_existing_driver_contract() {
    let mut input = draft();
    input.credentials = Some([("password".into(), "synthetic-only".into())].into());
    let config = direct_network_config(&input, "fixture-id".into()).expect("profile");
    assert_eq!(config.id, "fixture-id");
    assert_eq!(config.database_type, input.driver_id);
    assert_eq!(config.database.as_deref(), Some("db.with.dot"));
    assert_eq!(config.schema.as_deref(), Some("tenant"));
    assert_eq!(config.port, Some(5432));
    assert!(config.host.is_some());
    assert_eq!(config.username.as_deref(), Some("fixture"));
    assert_eq!(config.password.as_deref(), Some("synthetic-only"));
    assert!(config.ssh_tunnel.is_none() && config.options.is_none());
}

#[test]
fn rejects_opaque_routing_and_secrets_without_echoing_values() {
    for (key, value) in [
        ("options", json!({ "opaque": "fixture" })),
        ("password", json!("fixture")),
        ("port", json!(65536)),
        ("host", json!("tcp://fixture")),
    ] {
        let input = draft().with_public_option(key, value);
        assert!(direct_network_config(&input, "id".into()).is_err());
    }
    let mut input = draft();
    input.credentials = Some([("token".into(), "synthetic-only".into())].into());
    assert!(!format!(
        "{:?}",
        direct_network_config(&input, "id".into()).unwrap_err()
    )
    .contains("synthetic-only"));
    input = draft();
    input.initial_namespace.path = vec!["unexpected".into()];
    assert!(direct_network_config(&input, "id".into()).is_err());
}
