use super::*;
use crate::migration::data_sync::{RowChange, TableResult};
use datazen_driver_api::Value;

fn comparison() -> ComparisonResult {
    let options = SyncOptions::default();
    ComparisonResult::new(vec![TableResult::matched(
        "users",
        "users",
        vec![
            RowChange::insert(
                vec![Value::Integer(1)],
                vec![Some(Value::Integer(1))],
                &options,
            ),
            RowChange::insert(
                vec![Value::Integer(2)],
                vec![Some(Value::Integer(2))],
                &options,
            ),
        ],
    )])
}

fn table_scope(excluded_rows: Vec<SyncSelectionExclusion>) -> SyncTableSelection {
    SyncTableSelection {
        source_table: "users".into(),
        target_table: "users".into(),
        selection_mode: SyncSelectionMode::All,
        operations: vec![ChangeOperation::Insert],
        excluded_rows,
    }
}

#[test]
fn table_scope_selects_unloaded_rows_and_excludes_one_key() {
    let selection = SyncRunSelection {
        revision: 1,
        rows: Vec::new(),
        scopes: vec![table_scope(vec![SyncSelectionExclusion {
            operation: ChangeOperation::Insert,
            key: vec![Value::Integer(2)],
        }])],
    };
    validate_selection(&comparison(), &selection, &SyncOptions::default()).unwrap();
    let applied = apply_selection(&comparison(), &selection, &SyncOptions::default()).unwrap();
    let selected: Vec<_> = applied.tables[0]
        .rows
        .iter()
        .filter(|row| row.selected)
        .map(|row| row.key.clone())
        .collect();
    assert_eq!(selected.len(), 1);
    assert!(matches!(selected[0].as_slice(), [Value::Integer(1)]));
}

#[test]
fn defaults_scope_selects_server_rows_across_pages_and_applies_exclusions() {
    let selection = SyncRunSelection {
        revision: 1,
        rows: Vec::new(),
        scopes: vec![SyncTableSelection {
            selection_mode: SyncSelectionMode::Defaults,
            excluded_rows: vec![SyncSelectionExclusion {
                operation: ChangeOperation::Insert,
                key: vec![Value::Integer(2)],
            }],
            ..table_scope(Vec::new())
        }],
    };
    validate_selection(&comparison(), &selection, &SyncOptions::default()).unwrap();
    let applied = apply_selection(&comparison(), &selection, &SyncOptions::default()).unwrap();
    let selected: Vec<_> = applied.tables[0]
        .rows
        .iter()
        .filter(|row| row.selected)
        .map(|row| row.key.clone())
        .collect();
    assert_eq!(selected.len(), 1);
    assert!(matches!(selected[0].as_slice(), [Value::Integer(1)]));
}

#[test]
fn table_scope_rejects_unknown_duplicate_and_disabled_inputs() {
    let unknown = SyncRunSelection {
        revision: 1,
        rows: Vec::new(),
        scopes: vec![SyncTableSelection {
            source_table: "missing".into(),
            target_table: "missing".into(),
            selection_mode: SyncSelectionMode::All,
            operations: vec![ChangeOperation::Insert],
            excluded_rows: Vec::new(),
        }],
    };
    assert!(validate_selection(&comparison(), &unknown, &SyncOptions::default()).is_err());

    let duplicate = SyncRunSelection {
        revision: 1,
        rows: Vec::new(),
        scopes: vec![table_scope(Vec::new()), table_scope(Vec::new())],
    };
    assert!(validate_selection(&comparison(), &duplicate, &SyncOptions::default()).is_err());

    let disabled = SyncRunSelection {
        revision: 1,
        rows: Vec::new(),
        scopes: vec![SyncTableSelection {
            operations: vec![ChangeOperation::Delete],
            ..table_scope(Vec::new())
        }],
    };
    assert!(validate_selection(&comparison(), &disabled, &SyncOptions::default()).is_err());
}

#[test]
fn table_scope_rejects_duplicate_exclusions_and_explicit_scope_rows() {
    let duplicate_exclusions = SyncRunSelection {
        revision: 1,
        rows: Vec::new(),
        scopes: vec![table_scope(vec![
            SyncSelectionExclusion {
                operation: ChangeOperation::Insert,
                key: vec![Value::Integer(2)],
            },
            SyncSelectionExclusion {
                operation: ChangeOperation::Insert,
                key: vec![Value::Integer(2)],
            },
        ])],
    };
    assert!(validate_selection(
        &comparison(),
        &duplicate_exclusions,
        &SyncOptions::default()
    )
    .is_err());

    let duplicate_row = SyncRunSelection {
        revision: 1,
        rows: vec![SyncSelectedRow {
            source_table: "users".into(),
            target_table: "users".into(),
            operation: ChangeOperation::Insert,
            key: vec![Value::Integer(1)],
        }],
        scopes: vec![table_scope(Vec::new())],
    };
    assert!(
        validate_selection(&comparison(), &duplicate_row, &SyncOptions::default()).is_err()
    );
}

#[test]
fn table_scope_rejects_explicit_row_that_was_excluded() {
    let selection = SyncRunSelection {
        revision: 1,
        rows: vec![SyncSelectedRow {
            source_table: "users".into(),
            target_table: "users".into(),
            operation: ChangeOperation::Insert,
            key: vec![Value::Integer(2)],
        }],
        scopes: vec![table_scope(vec![SyncSelectionExclusion {
            operation: ChangeOperation::Insert,
            key: vec![Value::Integer(2)],
        }])],
    };
    assert!(validate_selection(&comparison(), &selection, &SyncOptions::default()).is_err());
}

#[test]
fn table_scope_contract_rejects_client_row_payloads() {
    let parsed = serde_json::from_value::<SyncRunSelection>(serde_json::json!({
        "revision": 1,
        "rows": [],
        "scopes": [{
            "sourceTable": "users",
            "targetTable": "users",
            "operations": ["INSERT"],
            "excludedRows": [{
                "operation": "INSERT",
                "key": [1],
                "sourceRow": [1, "attacker supplied payload"]
            }]
        }]
    }));
    assert!(parsed.is_err());
}

#[test]
fn selection_accepts_only_rows_from_the_server_comparison() {
    let selection = SyncRunSelection {
        revision: 1,
        rows: vec![SyncSelectedRow {
            source_table: "users".into(),
            target_table: "users".into(),
            operation: ChangeOperation::Insert,
            key: vec![Value::Integer(1)],
        }],
        scopes: Vec::new(),
    };
    validate_selection(&comparison(), &selection, &SyncOptions::default()).unwrap();
    let bad = SyncRunSelection {
        rows: vec![SyncSelectedRow {
            key: vec![Value::Integer(99)],
            ..selection.rows[0].clone()
        }],
        ..selection
    };
    assert!(validate_selection(&comparison(), &bad, &SyncOptions::default()).is_err());
}

#[test]
fn selected_rows_have_no_source_values_or_sql() {
    let rows = selected_rows(&comparison(), &SyncOptions::default());
    assert_eq!(rows.len(), 2);
    assert!(matches!(rows[0].key.as_slice(), [Value::Integer(1)]));
}

#[test]
fn filter_values_are_part_of_relation_fingerprint() {
    let schema = datazen_driver_api::TableSchema {
        table_name: "users".into(),
        columns: vec![],
        primary_keys: vec![],
        indexes: vec![],
        foreign_keys: vec![],
        check_constraints: vec![],
        table_options: Default::default(),
    };
    let active: SyncSourceFilter = serde_json::from_value(serde_json::json!({
        "filters": [{"column": "status", "operator": "eq", "value": "active"}],
        "logic": "and"
    }))
    .unwrap();
    let archived: SyncSourceFilter = serde_json::from_value(serde_json::json!({
        "filters": [{"column": "status", "operator": "eq", "value": "archived"}],
        "logic": "and",
        "recordset": {"start": {"value": "100"}, "limit": 25}
    }))
    .unwrap();
    let first = fingerprint_relations_with_filters(
        "db",
        Some("public"),
        vec![("users".into(), Some(schema.clone()), Some(active))],
    )
    .unwrap();
    let second = fingerprint_relations_with_filters(
        "db",
        Some("public"),
        vec![("users".into(), Some(schema), Some(archived))],
    )
    .unwrap();
    assert_ne!(first, second);
}

#[test]
fn tuple_columns_values_and_inclusive_endpoints_are_part_of_plan_fingerprint() {
    let schema = datazen_driver_api::TableSchema {
        table_name: "events".into(),
        columns: vec![],
        primary_keys: vec![],
        indexes: vec![],
        foreign_keys: vec![],
        check_constraints: vec![],
        table_options: Default::default(),
    };
    let fingerprint = |filter: serde_json::Value| {
        fingerprint_relations_with_filters(
            "db",
            Some("public"),
            vec![(
                "events".into(),
                Some(schema.clone()),
                Some(serde_json::from_value(filter).unwrap()),
            )],
        )
        .unwrap()
    };
    let base = serde_json::json!({
        "filters": [],
        "recordset": {"tupleRange": {
            "columns": ["tenant_id", "id"],
            "start": {"values": ["10", "20"], "inclusive": true},
            "end": {"values": ["10", "99"], "inclusive": false}
        }}
    });
    let changed_column = serde_json::json!({
        "filters": [],
        "recordset": {"tupleRange": {
            "columns": ["tenant_id", "region"],
            "start": {"values": ["10", "20"], "inclusive": true},
            "end": {"values": ["10", "99"], "inclusive": false}
        }}
    });
    let changed_value = serde_json::json!({
        "filters": [],
        "recordset": {"tupleRange": {
            "columns": ["tenant_id", "id"],
            "start": {"values": ["10", "21"], "inclusive": true},
            "end": {"values": ["10", "99"], "inclusive": false}
        }}
    });
    let changed_endpoint = serde_json::json!({
        "filters": [],
        "recordset": {"tupleRange": {
            "columns": ["tenant_id", "id"],
            "start": {"values": ["10", "20"], "inclusive": false},
            "end": {"values": ["10", "99"], "inclusive": false}
        }}
    });
    let base_hash = fingerprint(base);
    assert_ne!(base_hash, fingerprint(changed_column));
    assert_ne!(base_hash, fingerprint(changed_value));
    assert_ne!(base_hash, fingerprint(changed_endpoint));
}

#[test]
fn conflict_policy_has_a_distinct_plan_fingerprint() {
    assert_ne!(
        fingerprint_conflict_policy(ConflictPolicy::Abort),
        fingerprint_conflict_policy(ConflictPolicy::Skip)
    );
    assert_ne!(
        fingerprint_conflict_policy(ConflictPolicy::Skip),
        fingerprint_conflict_policy(ConflictPolicy::Force)
    );
}

#[test]
fn run_request_rejects_client_replacement_sql_rows_or_mapping() {
    for field in [
        "statements",
        "tables",
        "mapping",
        "rows",
        "sourceDbSessionId",
    ] {
        let payload = serde_json::json!({
            "planId": "opaque-plan",
            "selection": { "revision": 1, "rows": [] },
            "options": SyncOptions::default(),
            "jobId": null,
            field: []
        });
        assert!(
            serde_json::from_value::<SyncRunRequest>(payload).is_err(),
            "client field {field} must be rejected"
        );
    }
}
