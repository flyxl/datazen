use super::*;

#[test]
fn prepare_payload_has_versions_and_no_consumed_plan_id() {
    let spec = PrepareSpec {
        source: Endpoint::new("conn-a", "db_a", None),
        target: Endpoint::new("conn-b", "db_b", None),
        mappings: vec![TableMapping::auto("users")],
        options: SyncOptions::default(),
        filters: HashMap::new(),
        plan_id: None,
    };
    let payload = prepare_payload(&spec);
    assert_eq!(payload["planVersion"], serde_json::json!(1));
    assert_eq!(payload["handlerVersion"], serde_json::json!(1));
    assert_eq!(payload["checkpointVersion"], serde_json::json!(1));
    assert!(payload.get("consumedPlanId").is_none());
    assert_eq!(payload["source"]["database"], "db_a");
}

#[test]
fn apply_payload_carries_consumed_plan_and_revision() {
    let spec = ApplySpec {
        plan_id: "plan-7".into(),
        selection_revision: 3,
        options: SyncOptions::default(),
    };
    let payload = apply_payload(&spec);
    assert_eq!(payload["consumedPlanId"], "plan-7");
    assert_eq!(payload["selectionRevision"], 3);
}
