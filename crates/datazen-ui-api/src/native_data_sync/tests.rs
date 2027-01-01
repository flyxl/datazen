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

#[test]
fn real_apply_outcome_preserves_all_existing_root_spellings_and_receipts() {
    use DataSyncExecutionOutcome as Outcome;
    for (outcome, spelling) in [
        (Outcome::NotStarted, "not_started"),
        (Outcome::Committed, "committed"),
        (Outcome::PartiallyApplied, "partially_applied"),
        (Outcome::RolledBack, "rolled_back"),
        (Outcome::Unknown, "unknown"),
    ] {
        let root: crate::DataSyncExecutionOutcome = outcome;
        assert_eq!(root.as_str(), spelling);
        let receipt = ApplyResult {
            outcome: root,
            message: None,
            inserted: 0,
            updated: 0,
            deleted: 0,
            job: None,
            remaining: None,
        };
        assert_eq!(receipt.outcome, outcome);
    }
}

#[test]
fn real_review_cells_keep_every_original_representation() {
    use serde_json::json;
    use serde_json::Value;
    assert_eq!(crate::format_cell(None), "NULL");
    assert_eq!(crate::format_cell(Some(&Value::Null)), "NULL");
    assert_eq!(crate::format_cell(Some(&json!(true))), "true");
    assert_eq!(crate::format_cell(Some(&json!("a"))), "a");
    assert_eq!(crate::format_cell(Some(&json!(123))), "123");
    assert_eq!(crate::format_cell(Some(&json!([1, 2]))), "[1,2]");
    assert_eq!(crate::format_cell(Some(&json!({"a":1}))), "{\"a\":1}");
}

#[test]
fn real_mapping_selection_retains_operation_flags_and_unchanged_guard() {
    let opts = crate::SyncOptions {
        insert: true,
        update: true,
        delete: true,
    };
    assert!(crate::operation_allowed(Operation::Insert, &opts));
    assert!(crate::operation_allowed(Operation::Update, &opts));
    assert!(crate::operation_allowed(Operation::Delete, &opts));
    assert!(!crate::operation_allowed(Operation::Unchanged, &opts));
    let none = crate::SyncOptions::default();
    assert!(!crate::operation_allowed(Operation::Insert, &none));
    assert!(!crate::operation_allowed(Operation::Update, &none));
    assert!(!crate::operation_allowed(Operation::Delete, &none));
}
