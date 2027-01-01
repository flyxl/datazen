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
    let rows = super::decode_workflow_inventory(raw.as_bytes()).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].variables[0].default.as_ref().and_then(serde_json::Value::as_i64), Some(i64::MAX));
    assert_eq!(rows[1].id, "second");
    assert!(super::decode_workflow_inventory(raw.replace("second", "first").as_bytes()).is_err());
    assert!(super::decode_workflow_inventory(raw.replace("second", "").as_bytes()).is_err());
}

#[test]
fn workflow_history_and_report_decode_existing_dtos_without_numeric_or_identity_loss() {
    let rows = r#"[{"id":"r","workflowId":"w","workflowName":"Same","success":true,"totalTimeMs":9,"createdAt":"2026-12-30"},{"id":"s","workflowId":"v","workflowName":"Same","success":false,"totalTimeMs":11,"createdAt":"2026-12-29"}]"#;
    let actual = super::decode_workflow_history(rows.as_bytes()).unwrap();
    assert_eq!(actual[1].id, "s");
    assert_eq!(actual[1].workflow_id, "v");
    assert!(super::decode_workflow_history(rows.replace("\"s\"", "\"r\"").as_bytes()).is_err());
    assert!(super::decode_workflow_history(rows.replace("\"v\"", "\"\"").as_bytes()).is_err());
    let report = br#"{"success":true,"finalOutput":"Recorded","steps":[{"stepId":"s","stepType":"transform","status":"success","result":{"exact":9223372036854775807},"executionTimeMs":2}],"totalTimeMs":9}"#;
    let result = super::decode_workflow_report(report).unwrap();
    assert_eq!(result.steps[0].result.as_ref().unwrap()["exact"].as_i64(), Some(i64::MAX));
    assert!(super::decode_workflow_report(br#"{"success":true}"#).is_err());
}
