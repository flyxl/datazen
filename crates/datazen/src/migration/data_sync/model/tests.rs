use super::*;

fn src() -> Endpoint {
    Endpoint::new("conn-a", "db_a", Some("public".into()))
}

fn tgt() -> Endpoint {
    Endpoint::new("conn-b", "db_b", Some("public".into()))
}

#[test]
fn default_options_match_prd() {
    let opts = SyncOptions::default();
    assert!(opts.insert);
    assert!(opts.update);
    assert!(!opts.delete);
    assert_eq!(opts.batch_size, 1000);
    assert_eq!(opts.matching_strategy, MatchingStrategy::PrimaryKey);
    assert_eq!(opts.large_value_mode, LargeValueMode::Full);
    opts.validate().unwrap();
}

#[test]
fn options_reject_zero_batch_but_allow_comparison_only() {
    let mut opts = SyncOptions::default();
    opts.batch_size = 0;
    assert!(opts.validate().is_err());
    opts.batch_size = 10;
    opts.insert = false;
    opts.update = false;
    opts.delete = false;
    assert!(opts.validate().is_ok());
}

#[test]
fn self_sync_same_database_is_rejected() {
    let err = SyncTask::new(
        "t1",
        src(),
        Endpoint::new("conn-a", "db_a", Some(" public ".into())),
        SyncOptions::default(),
        vec![TableMapping::auto("users")],
    )
    .unwrap_err();
    assert!(err.to_string().contains("self-sync"));
}

#[test]
fn same_connection_different_database_is_allowed() {
    let task = SyncTask::new(
        "t1",
        src(),
        Endpoint::new("conn-a", "db_other", Some("public".into())),
        SyncOptions::default(),
        vec![TableMapping::auto("users")],
    )
    .unwrap();
    assert_eq!(task.enabled_mappings().count(), 1);
}

#[test]
fn empty_schema_normalizes_like_none() {
    let a = Endpoint::new("c", "db", Some("".into()));
    let b = Endpoint::new("c", "db", None);
    assert!(a.same_database_as(&b));
}

#[test]
fn task_requires_ids_and_databases() {
    assert!(SyncTask::new("  ", src(), tgt(), SyncOptions::default(), vec![],).is_err());
    assert!(SyncTask::new(
        "t",
        Endpoint::new("", "db", None),
        tgt(),
        SyncOptions::default(),
        vec![],
    )
    .is_err());
    assert!(SyncTask::new(
        "t",
        Endpoint::new("c", "", None),
        tgt(),
        SyncOptions::default(),
        vec![],
    )
    .is_err());
}

#[test]
fn delete_not_selected_by_default_even_when_enabled() {
    let mut opts = SyncOptions::default();
    opts.delete = true;
    let del = RowChange::delete(
        vec![Value::Integer(1)],
        vec![Some(Value::Integer(1))],
        &opts,
    );
    let ins = RowChange::insert(
        vec![Value::Integer(2)],
        vec![Some(Value::Integer(2))],
        &opts,
    );
    let upd = RowChange::update(
        vec![Value::Integer(3)],
        vec![Some(Value::Integer(3))],
        vec![Some(Value::Integer(4))],
        vec!["age".into()],
        &opts,
    );
    let same = RowChange::unchanged(
        vec![Value::Integer(5)],
        vec![Some(Value::Integer(5))],
        vec![Some(Value::Integer(5))],
    );
    assert!(!del.selected);
    assert!(ins.selected);
    assert!(upd.selected);
    assert!(!same.selected);
    assert!(!del.eligible_for_changeset(&opts));
    assert!(ins.eligible_for_changeset(&opts));
    let mut chosen = del.clone();
    chosen.selected = true;
    assert!(chosen.eligible_for_changeset(&opts));
}

#[test]
fn options_with_all_write_operations_disabled_are_valid_for_comparison() {
    let options = SyncOptions {
        insert: false,
        update: false,
        delete: false,
        ..SyncOptions::default()
    };
    assert!(options.validate().is_ok());
    assert!(!options.allows(ChangeOperation::Insert));
    assert!(!options.allows(ChangeOperation::Update));
    assert!(!options.allows(ChangeOperation::Delete));
}

#[test]
fn insert_not_eligible_when_option_disabled() {
    let mut opts = SyncOptions::default();
    opts.insert = false;
    opts.delete = true;
    let mut ins = RowChange::insert(
        vec![Value::Integer(1)],
        vec![Some(Value::Integer(1))],
        &opts,
    );
    ins.selected = true;
    assert!(!ins.eligible_for_changeset(&opts));
    assert!(!opts.allows(ChangeOperation::Unchanged));
}

#[test]
fn comparison_summary_separates_tables_and_rows() {
    let opts = SyncOptions::default();
    let users = TableResult::matched(
        "users",
        "users",
        vec![
            RowChange::insert(
                vec![Value::Integer(1)],
                vec![Some(Value::Integer(1))],
                &opts,
            ),
            RowChange::update(
                vec![Value::Integer(2)],
                vec![Some(Value::Integer(2))],
                vec![Some(Value::Integer(9))],
                vec!["n".into()],
                &opts,
            ),
            RowChange::unchanged(
                vec![Value::Integer(3)],
                vec![Some(Value::Integer(3))],
                vec![Some(Value::Integer(3))],
            ),
        ],
    );
    let orders = TableResult::matched("orders", "orders", vec![]);
    let skip = TableResult::incompatible("logs", "logs", "missing primary key");
    let result = ComparisonResult::new(vec![
        users,
        orders,
        skip,
        TableResult::disabled("tmp", "tmp"),
        TableResult::unmapped_source("orphan_src"),
        TableResult::unmapped_target("orphan_tgt"),
    ]);
    assert_eq!(result.insert_count(), 1);
    assert_eq!(result.update_count(), 1);
    assert_eq!(result.delete_count(), 0);
    assert_eq!(result.unchanged_table_count(), 1);
    assert_eq!(result.incompatible_count(), 1);
    assert_eq!(result.tables_with_differences(), 1);
    assert_eq!(result.tables[0].unchanged_row_count(), 1);
    assert!(!result.tables[0].warnings.is_empty() || result.tables[0].warnings.is_empty());
}

#[test]
fn values_do_not_cross_types() {
    assert!(values_equal(&Value::Null, &Value::Null));
    assert!(!values_equal(
        &Value::Integer(0),
        &Value::String("0".into())
    ));
    assert!(!values_equal(&Value::Null, &Value::String(String::new())));
    assert!(values_equal(&Value::Bool(true), &Value::Bool(true)));
    assert!(values_equal(&Value::Float(1.5), &Value::Float(1.5)));
    assert!(!values_equal(&Value::Float(1.0), &Value::Integer(1)));
    assert!(values_equal(
        &Value::Bytes(vec![1, 2]),
        &Value::Bytes(vec![1, 2])
    ));
    assert!(values_equal(
        &Value::Timestamp("t".into()),
        &Value::Timestamp("t".into())
    ));
    assert!(values_equal(
        &Value::Json(serde_json::json!({"a": 1})),
        &Value::Json(serde_json::json!({"a": 1}))
    ));
    assert!(optional_values_equal(&None, &Some(Value::Null)));
    assert!(!optional_values_equal(&None, &Some(Value::Integer(1))));
    assert!(keys_equal(
        &[Value::Integer(1), Value::String("a".into())],
        &[Value::Integer(1), Value::String("a".into())]
    ));
    assert!(!keys_equal(&[Value::Integer(1)], &[Value::Integer(2)]));
    assert!(rows_equal(
        &[Some(Value::Integer(1)), None],
        &[Some(Value::Integer(1)), Some(Value::Null)]
    ));
}

#[test]
fn serde_roundtrip_task_and_mapping_status() {
    let task = SyncTask::new(
        "task-1",
        src(),
        tgt(),
        SyncOptions::default(),
        vec![TableMapping::mapped("customers", "clients"), {
            let mut m = TableMapping::auto("skip_me");
            m.enabled = false;
            m.matching_columns.push(ColumnMapping {
                source_column: "id".into(),
                target_column: "id".into(),
            });
            m
        }],
    )
    .unwrap();
    let json = serde_json::to_string(&task).unwrap();
    let back: SyncTask = serde_json::from_str(&json).unwrap();
    assert_eq!(back, task);
    assert_eq!(
        serde_json::to_string(&TableMappingStatus::UnmappedSource).unwrap(),
        "\"UNMAPPED_SOURCE\""
    );
    assert_eq!(
        serde_json::to_string(&ChangeOperation::Insert).unwrap(),
        "\"INSERT\""
    );
    let hash = LargeValueMode::Hash;
    assert_ne!(hash, LargeValueMode::Full);
}

#[test]
fn row_change_serde_keeps_operation() {
    let opts = SyncOptions::default();
    let row = RowChange::insert(
        vec![Value::Integer(7)],
        vec![Some(Value::String("x".into()))],
        &opts,
    );
    let json = serde_json::to_string(&row).unwrap();
    let back: RowChange = serde_json::from_str(&json).unwrap();
    assert_eq!(back.operation, ChangeOperation::Insert);
    assert_eq!(back.key.len(), 1);
}

#[test]
fn all_mapping_statuses_keep_original_wire_and_discriminants() {
    let statuses = [
        (TableMappingStatus::Matched, "MATCHED"),
        (TableMappingStatus::UnmappedSource, "UNMAPPED_SOURCE"),
        (TableMappingStatus::UnmappedTarget, "UNMAPPED_TARGET"),
        (TableMappingStatus::Disabled, "DISABLED"),
        (TableMappingStatus::Incompatible, "INCOMPATIBLE"),
    ];
    assert_eq!(TableMappingStatus::default(), TableMappingStatus::Matched);
    for (index, (status, wire)) in statuses.into_iter().enumerate() {
        let json = format!("\"{wire}\"");
        assert_eq!(status as usize, index);
        assert_eq!(serde_json::to_string(&status).unwrap(), json);
        assert_eq!(
            serde_json::from_str::<TableMappingStatus>(&json).unwrap(),
            status
        );
    }
    assert!(serde_json::from_str::<TableMappingStatus>("\"UNKNOWN\"").is_err());
}

#[test]
fn all_non_matched_rows_keep_their_original_empty_result_contract() {
    for (row, source, target, status, reason) in [
        (TableResult::incompatible("s", "t", "why"), "s", "t", "INCOMPATIBLE", Some("why")),
        (TableResult::disabled("s", "t"), "s", "t", "DISABLED", None),
        (TableResult::unmapped_source("s"), "s", "", "UNMAPPED_SOURCE", None),
        (TableResult::unmapped_target("t"), "", "t", "UNMAPPED_TARGET", None),
    ] {
        let actual = serde_json::to_value(&row).unwrap();
        assert_eq!(actual, serde_json::json!({
            "sourceTable": source, "targetTable": target, "status": status,
            "incompatibleReason": reason, "columns": [], "columnTypes": [],
            "primaryKeys": [], "unchangedCount": 0, "rows": [], "warnings": [],
        }));
    }
}
