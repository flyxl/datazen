use super::*;

#[test]
fn saved_ssh_delete_checks_the_reviewed_revision_and_unbinds_only_matching_profiles() {
    let root = tempfile::tempdir().unwrap();
    let tunnels = super::super::tests::store(root.path());
    let profile_file = root.path().join("connections.json");
    let records = serde_json::json!([
        {"id":"ssh-fixture","name":"SSH fixture","kind":"ssh","ssh":{"authMethod":"agent"}},
        {"id":"other","name":"Other","kind":"ssh","future":{"preserve":true}},
    ]);
    let mut profiles = serde_json::json!({"connections":[
        {"id":"matching","name":"Matching","databaseType":"sqlite","tunnelId":"ssh-fixture","tunnelKind":"ssh","future":42},
        {"id":"neighbor","name":"Neighbor","databaseType":"sqlite","tunnelId":"other","tunnelKind":"ssh"},
    ],"future":{"extra":true}});
    fs::write(&tunnels.path, serde_json::to_vec(&records).unwrap()).unwrap();
    fs::write(&profile_file, serde_json::to_vec(&profiles).unwrap()).unwrap();
    let repository = FileConnectionRepository::open(&profile_file).unwrap();
    let ticket = tunnels.inspection_rows().unwrap().remove(0).ticket.unwrap();
    let review = tunnels.review_delete(&ticket, &repository).unwrap();
    assert_eq!(review.connection_names, ["Matching"]);

    profiles["connections"][1]["tunnelId"] = "ssh-fixture".into();
    let amended = serde_json::to_vec(&profiles).unwrap();
    fs::write(&profile_file, &amended).unwrap();
    assert_eq!(
        tunnels.delete_reviewed(&review, &repository),
        Err(DeleteError::Changed)
    );
    assert_eq!(fs::read(&profile_file).unwrap(), amended);
    assert_eq!(tunnels.summaries().unwrap().len(), 2);

    profiles["connections"][1]["tunnelId"] = "other".into();
    let original_profiles = serde_json::to_vec(&profiles).unwrap();
    fs::write(&profile_file, &original_profiles).unwrap();
    let mut amended_tunnels = records.clone();
    amended_tunnels[0]["name"] = "Replaced after review".into();
    let amended_tunnels = serde_json::to_vec(&amended_tunnels).unwrap();
    fs::write(&tunnels.path, &amended_tunnels).unwrap();
    assert_eq!(
        tunnels.delete_reviewed(&review, &repository),
        Err(DeleteError::Changed)
    );
    assert_eq!(fs::read(&tunnels.path).unwrap(), amended_tunnels);
    assert_eq!(fs::read(&profile_file).unwrap(), original_profiles);
    fs::write(&tunnels.path, serde_json::to_vec(&records).unwrap()).unwrap();
    tunnels.delete_reviewed(&review, &repository).unwrap();
    profiles["connections"][0]
        .as_object_mut()
        .unwrap()
        .remove("tunnelId");
    profiles["connections"][0]
        .as_object_mut()
        .unwrap()
        .remove("tunnelKind");
    let after: Value = serde_json::from_slice(&fs::read(&profile_file).unwrap()).unwrap();
    assert_eq!(after, profiles);
    let after: Value = serde_json::from_slice(&fs::read(&tunnels.path).unwrap()).unwrap();
    assert_eq!(after, serde_json::json!([records[1]]));
}

#[test]
fn publication_failure_after_unbind_has_a_distinct_result_without_dangling_references() {
    let root = tempfile::tempdir().unwrap();
    let profile_file = root.path().join("connections.json");
    fs::write(&profile_file, br#"{"connections":[{"id":"matching","name":"Matching","databaseType":"sqlite","tunnelId":"ssh-fixture","tunnelKind":"ssh"}]}"#).unwrap();
    let repository = FileConnectionRepository::open(&profile_file).unwrap();
    let review = repository.review_tunnel_references("ssh-fixture").unwrap();
    assert_eq!(
        repository.unbind_tunnel_then("ssh-fixture", &review.revision, || {
            Err(DeleteError::DeleteFailed)
        }),
        Err(DeleteError::DeleteFailed)
    );
    assert!(repository
        .review_tunnel_references("ssh-fixture")
        .unwrap()
        .names
        .is_empty());
}
