use super::*;

#[test]
fn real_review_operations_keep_the_legacy_public_contract() {
    assert_eq!(crate::PAGE_SIZE, 500);
    assert_eq!(crate::PAGE_SIZE, PAGE_SIZE);
    for (operation, spelling) in [
        (Operation::Insert, "INSERT"),
        (Operation::Update, "UPDATE"),
        (Operation::Delete, "DELETE"),
        (Operation::Unchanged, "UNCHANGED"),
    ] {
        let original_root_path: crate::DataSyncOperation = operation;
        assert_eq!(original_root_path.as_str(), spelling);
    }
}

#[test]
fn real_review_row_retains_original_root_type_and_full_nullable_payload() {
    let change = crate::DataSyncRowChange {
        operation: crate::DataSyncOperation::Update,
        key: vec![serde_json::json!("测试"), serde_json::json!(4)],
        source_row: Some(vec![Some(serde_json::json!(true)), None]),
        target_row: Some(vec![
            Some(serde_json::Value::Null),
            Some(serde_json::json!(3)),
        ]),
        changed_columns: vec!["name".into(), "value".into()],
        selected: true,
    };
    let review = ReviewRow {
        id: 501,
        change: change.clone(),
    };
    assert_eq!(review.id, 501);
    assert_eq!(review.change, change);
    let operation: Operation = review.change.operation;
    assert_eq!(operation, Operation::Update);
}
