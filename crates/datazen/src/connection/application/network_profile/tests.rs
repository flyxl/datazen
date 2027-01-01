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

#[test]
fn probe_reuses_real_network_validation_without_minting_a_saved_profile() {
    let mut input = draft();
    input.name.clear();
    input.credentials = Some([("password".into(), "synthetic-probe-only".into())].into());
    assert!(direct_network_config(&input, "saved-id".into()).is_err());
    let config = direct_network_probe_config(&input, "temporary-request-id".into())
        .expect("valid endpoint can be tested before it is named");
    assert_eq!(config.id, "temporary-request-id");
    assert!(config.name.is_empty());
    assert_eq!(config.connection_timeout, 4);
    assert_eq!(config.max_pool_size, 1);
    assert!(config.read_only);
    assert_eq!(config.database.as_deref(), Some("db.with.dot"));
    assert_eq!(config.schema.as_deref(), Some("tenant"));
    assert_eq!(config.password.as_deref(), Some("synthetic-probe-only"));

    for (key, value) in [
        ("port", json!(0)),
        ("host", json!("")),
        ("sshTunnel", json!({"host":"unexpected"})),
    ] {
        assert!(direct_network_probe_config(
            &input.clone().with_public_option(key, value),
            "temporary-request-id".into()
        )
        .is_err());
    }
}

#[test]
fn direct_profile_addresses_are_hosts_not_authority_strings() {
    for host in [
        "local-fixture:5432",
        "[::1]:5432",
        "local-fixture?other",
        "local-fixture#other",
        "local-fixture%2fother",
        "local-fixture@other",
    ] {
        let input = draft().with_public_option("host", json!(host));
        assert!(direct_network_config(&input, "saved".into()).is_err());
        assert!(direct_network_probe_config(&input, "test".into()).is_err());
    }
    for (host, expected) in [
        ("local-fixture", "local-fixture"),
        ("127.0.0.1", "127.0.0.1"),
        ("::1", "::1"),
        ("[::1]", "::1"),
    ] {
        let input = draft().with_public_option("host", json!(host));
        assert_eq!(
            direct_network_config(&input, "saved".into())
                .unwrap()
                .host
                .as_deref(),
            Some(expected)
        );
        assert_eq!(
            direct_network_probe_config(&input, "test".into())
                .unwrap()
                .host
                .as_deref(),
            Some(expected)
        );
    }
}
