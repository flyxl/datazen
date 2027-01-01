use super::*;

#[test]
fn edit_preserves_other_fields_and_rejects_stale_review() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("connections.json");
    let config = crate::store::test_support::sqlite_config("target", None);
    let mut row = serde_json::to_value(&config).unwrap();
    row["password"] = "opaque fixture ciphertext".into();
    row["passwordFormat"] = "legacy-format-fixture".into();
    row["futureField"] = serde_json::json!({"keep": true});
    let mut decoy = row.clone();
    decoy["id"] = "other".into();
    std::fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({"connections": [row.clone(), decoy.clone()]}))
            .unwrap(),
    )
    .unwrap();
    let mut repository = FileConnectionRepository::open(&path).unwrap();
    repository.load_key = |_, _| panic!("A blank password must not load the key");
    let (draft, _, revision) = repository.begin_connection_edit("target").unwrap();
    assert!(draft.password.is_empty());

    let mut moved = config.clone();
    moved.database = Some("different-fixture.sqlite".into());
    assert!(matches!(
        repository.connection_edit_probe(revision, moved.clone()),
        Err(datazen_ui_api::ConnectionProbeError::CredentialsMustBeReentered)
    ));
    assert!(matches!(
        repository.edit_connection(revision, moved, false),
        Err(ConnectionError::CredentialsMustBeReentered)
    ));

    let mut fields = config;
    fields.name = "Edited profile".into();
    fields.password = None;
    repository
        .edit_connection(revision, fields.clone(), false)
        .unwrap();
    row["name"] = "Edited profile".into();
    let edited = std::fs::read(&path).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&edited).unwrap();
    assert_eq!(saved, serde_json::json!({"connections": [row, decoy]}));

    fields.name = "Stale edit".into();
    assert!(matches!(
        repository.connection_edit_probe(revision, fields.clone()),
        Err(datazen_ui_api::ConnectionProbeError::Unavailable)
    ));
    assert!(repository.edit_connection(revision, fields, false).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), edited);
}

#[test]
fn clearing_database_password_preserves_inline_tunnel_credentials() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("connections.json");
    let mut config = crate::store::test_support::sqlite_config("target", None);
    config.http_proxy_tunnel = Some(datazen_driver_api::HttpProxyTunnelConfig {
        enabled: true,
        host: "proxy.invalid".into(),
        port: 8080,
        scheme: "https".into(),
        username: Some("fixture-proxy-user".into()),
        password: Some("fixture-proxy-password".into()),
        headers: None,
        connect_timeout_secs: 30,
    });
    let mut row = serde_json::to_value(&config).unwrap();
    row["password"] = "opaque-db-fixture-ciphertext".into();
    row["passwordFormat"] = "legacy-fixture".into();
    std::fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({"connections": [row]})).unwrap(),
    )
    .unwrap();
    let mut repository = FileConnectionRepository::open(&path).unwrap();
    repository.load_key = |_, _| panic!("Clearing must not load the database password key");

    let (_, _, revision) = repository.begin_connection_edit("target").unwrap();
    repository.edit_connection(revision, config, true).unwrap();
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let row = &saved["connections"][0];
    assert!(row["password"].is_null());
    assert!(row.get("passwordFormat").is_none());
    assert_eq!(row["httpProxyTunnel"]["password"], "fixture-proxy-password");
}

#[test]
fn switching_driver_keeps_identity_and_named_tunnel_without_reusing_credentials() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("connections.json");
    let mut original = crate::store::test_support::sqlite_config("target", None);
    original.database_type = "postgresql".into();
    original.host = Some("old.invalid".into());
    original.port = Some(5432);
    original.tunnel_id = Some("named-fixture-route".into());
    original.schema = Some("old_schema".into());
    original.options = Some(serde_json::Map::from_iter([(
        "oldDriverOption".into(),
        true.into(),
    )]));
    let mut row = serde_json::to_value(&original).unwrap();
    row["password"] = "opaque-db-ciphertext-fixture".into();
    row["passwordFormat"] = "legacy-fixture".into();
    std::fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({"connections": [row]})).unwrap(),
    )
    .unwrap();
    let mut repository = FileConnectionRepository::open(&path).unwrap();
    repository.load_key = |_, _| panic!("This switch does not need to load the password key");
    let (_, _, revision) = repository.begin_connection_edit("target").unwrap();
    let mut fields = original;
    fields.database_type = "mysql".into();
    fields.port = Some(3306);
    assert!(matches!(
        repository.edit_connection(revision, fields.clone(), false),
        Err(ConnectionError::CredentialsMustBeReentered)
    ));
    repository.edit_connection(revision, fields, true).unwrap();
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let row = &saved["connections"][0];
    assert_eq!(row["id"], "target");
    assert_eq!(row["databaseType"], "mysql");
    assert_eq!(row["port"], 3306);
    assert_eq!(row["tunnelId"], "named-fixture-route");
    assert!(row["password"].is_null());
    assert!(row["schema"].is_null());
    assert!(row["options"].is_null());
}
