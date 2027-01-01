use super::*;

#[test]
fn encrypted_share_import_is_atomic_and_overwrites_only_matching_ids() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("connections.json");
    std::fs::write(&store, br#"{"connections":[{"id":"same","name":"Old","databaseType":"sqlite"},{"id":"keep","name":"Example","databaseType":"sqlite"}],"groups":["Existing"],"future":true}"#).unwrap();
    let repository = crate::FileConnectionRepository::open(&store).unwrap();
    let fixture = dir.path().join("fixture.datazenconnection");
    let mut selected = crate::store::test_support::sqlite_config("same", None);
    selected.name = "Example".into();
    selected.group = Some("Sample".into());
    let bytes =
        datazen::connection_import::build_tableplus_export(&[selected], "share-passphrase")
            .unwrap();
    std::fs::write(&fixture, bytes).unwrap();
    let request = |password: &str| Request {
        epoch: 1,
        source: Source::File(fixture.clone()),
        password: password.into(),
    };
    let before = std::fs::read(&store).unwrap();
    assert_eq!(
        import(&repository, request("incorrect")),
        Err(Failure::WrongPassword)
    );
    assert_eq!(std::fs::read(&store).unwrap(), before);
    let result = import(&repository, request("share-passphrase")).unwrap();
    let after: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&store).unwrap()).unwrap();
    let rows = after["connections"].as_array().unwrap();
    assert_eq!(
        rows.iter().filter(|row| row["name"] == "Example").count(),
        2
    );
    assert!(rows.iter().any(|row| row["id"] == "keep"));
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (result.imported, result.overwritten, result.groups_added),
        (0, 1, 0)
    );
    assert!(after["groups"]
        .as_array()
        .unwrap()
        .iter()
        .any(|group| group == "Existing"));
    assert!(after["groups"]
        .as_array()
        .unwrap()
        .iter()
        .any(|group| group == "Sample"));
    assert_eq!(after["future"], true);
}
