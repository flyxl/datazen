use super::InventoryRequest;

#[test]
fn ordinary_mounts_share_one_read_without_a_followup() {
    let mut request = InventoryRequest::default();
    assert!(request.begin(false));
    assert!(!request.begin(false));
    assert!(!request.finish());
    assert!(request.begin(false));
    assert!(!request.finish());
}

#[test]
fn explicit_refresh_supersedes_old_snapshot_and_reserves_only_one_new_read() {
    let mut request = InventoryRequest::default();
    assert!(request.begin(false));
    for _ in 0..10 {
        assert!(!request.begin(true));
        assert!(!request.begin(false));
    }
    assert!(request.finish()); // ignore old success or failure
    assert!(request.begin(false)); // only one follow-up
    assert!(!request.finish()); // deliver its result, never auto-retry
}


#[test]
fn workflow_inventory_preserves_large_integer_defaults_and_exact_saved_identity() {
    let raw = r#"[{"id":"first","name":"Same","description":"","variables":[{"name":"limit","type":"number","description":"","default":9223372036854775807}],"scheduled":false},{"id":"second","name":"Same","description":"","variables":[]}]"#;
    let rows = super::decode_workflow_inventory(raw.to_owned()).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].variables[0].default.as_ref().and_then(serde_json::Value::as_i64), Some(i64::MAX));
    assert_eq!(rows[1].id, "second");
    assert!(super::decode_workflow_inventory(raw.replace("second", "first")).is_err());
    assert!(super::decode_workflow_inventory(raw.replace("second", "")).is_err());
}
