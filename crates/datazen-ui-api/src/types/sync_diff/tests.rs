use super::*;

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

fn encode<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or_else(|error| panic!("wire encode failed: {error}"))
}

fn column(name: &str, data_type: &str, nullable: bool, is_primary_key: bool) -> ColumnDiffEntry {
    ColumnDiffEntry {
        name: name.into(),
        data_type: data_type.into(),
        nullable,
        is_primary_key,
    }
}

#[test]
fn the_sync_unions_keep_their_literals() {
    let statuses = [
        (TableCompareStatus::Identical, "identical"),
        (TableCompareStatus::Different, "different"),
        (TableCompareStatus::SourceOnly, "source_only"),
        (TableCompareStatus::TargetOnly, "target_only"),
    ];
    for (value, literal) in statuses {
        assert_eq!(value.as_str(), literal);
        let parsed: TableCompareStatus = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
    let kinds = [
        (SyncObjectKind::Table, "table"),
        (SyncObjectKind::View, "view"),
        (SyncObjectKind::Function, "function"),
        (SyncObjectKind::Procedure, "procedure"),
    ];
    for (value, literal) in kinds {
        assert_eq!(value.as_str(), literal);
        let parsed: SyncObjectKind = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn a_comparison_row_keeps_its_nullable_row_counts() {
    let comparison = TableComparison {
        table: "users".into(),
        kind: Some(SyncObjectKind::View),
        status: TableCompareStatus::SourceOnly,
        source_rows: Some(42),
        target_rows: None,
    };
    let wire = encode(&comparison);
    assert_eq!(wire["status"], "source_only");
    assert_eq!(wire["kind"], "view");
    assert_eq!(wire["sourceRows"], 42);
    assert_eq!(wire["targetRows"], serde_json::Value::Null);
    let back: TableComparison = decode(wire);
    assert_eq!(back, comparison);

    let unkind = TableComparison {
        kind: None,
        ..comparison
    };
    assert!(encode(&unkind).get("kind").is_none());
}

#[test]
fn a_full_table_diff_round_trips() {
    let diff = TableSchemaDiff {
        table: "users".into(),
        target_only: None,
        missing_on_target: Some(vec![column("bio", "text", true, false)]),
        extra_on_target: None,
        added: vec![column("bio", "text", true, false)],
        removed: vec![column("legacy_flag", "boolean", true, false)],
        changed: vec![ChangedColumnDiff {
            name: "email".into(),
            source: column("email", "varchar(255)", false, false),
            target: column("email", "varchar(320)", false, false),
            changes: vec!["dataType".into()],
        }],
        missing_check_constraints: Some(vec![CheckConstraintDiffEntry {
            name: "users_email_check".into(),
            expression: "email ~ '^[^@]+@[^@]+$'".into(),
        }]),
        extra_check_constraints: None,
        table_options: Some(TableOptionsDiff {
            source: TableOptionsSnapshot {
                comment: Some("source users".into()),
                engine: None,
                charset: Some("utf8".into()),
            },
            target: TableOptionsSnapshot {
                comment: None,
                engine: Some("InnoDB".into()),
                charset: Some("utf8mb4".into()),
            },
            changes: vec!["charset".into()],
        }),
        source_ddl: Some("CREATE TABLE users (…)".into()),
        target_ddl: Some("CREATE TABLE users (…)".into()),
    };
    let wire = encode(&diff);
    assert_eq!(wire["added"][0]["name"], "bio");
    assert_eq!(wire["missingOnTarget"][0]["name"], "bio");
    assert_eq!(wire["removed"][0]["name"], "legacy_flag");
    assert_eq!(wire["changed"][0]["changes"][0], "dataType");
    assert_eq!(
        wire["missingCheckConstraints"][0]["name"],
        "users_email_check"
    );
    assert_eq!(wire["tableOptions"]["target"]["charset"], "utf8mb4");
    assert!(wire.get("extraCheckConstraints").is_none());
    let back: TableSchemaDiff = decode(wire);
    assert_eq!(back, diff);

    let legacy: TableSchemaDiff = decode(serde_json::json!({
        "table": "t",
        "added": [],
        "removed": [],
        "changed": []
    }));
    assert_eq!(legacy.table, "t");
    assert!(legacy.missing_on_target.is_none());
    assert!(legacy.table_options.is_none());
}

#[test]
fn canonical_panel_accessors_keep_nullable_flag_precedence_and_raw_ddl() {
    let base: TableSchemaDiff = decode(serde_json::json!({
        "table": "t",
        "added": [{"name":"legacy","dataType":"INT","nullable":false,"isPrimaryKey":true}],
        "removed": [],
        "changed": [],
        "sourceDdl": "CREATE TABLE t (id INT)",
        "targetDdl": "CREATE TABLE t (id BIGINT)"
    }));
    assert_eq!(base.target_only, None);
    assert_eq!(base.missing(), &[ColumnDiffEntry::new("legacy", "INT", false, true)]);
    assert!(!base.is_identical());
    let preferred = TableSchemaDiff {
        missing_on_target: Some(Vec::new()),
        extra_on_target: Some(Vec::new()),
        ..base.clone()
    };
    assert!(preferred.missing().is_empty());
    assert!(preferred.extra().is_empty());
    assert!(preferred.is_identical());
    for target_only in [None, Some(false), Some(true)] {
        let diff = TableSchemaDiff { target_only, ..preferred.clone() };
        assert_eq!(diff.is_identical(), target_only != Some(true));
        let wire = encode(&diff);
        assert_eq!(wire.get("targetOnly"), target_only.map(serde_json::Value::Bool).as_ref());
        assert_eq!(wire["sourceDdl"], "CREATE TABLE t (id INT)");
        assert_eq!(wire["targetDdl"], "CREATE TABLE t (id BIGINT)");
        assert_eq!(decode::<TableSchemaDiff>(wire), diff);
    }
    assert!(serde_json::from_value::<TableSchemaDiff>(
        serde_json::json!({"table":"t","removed":[],"changed":[]})
    ).is_err());
}
