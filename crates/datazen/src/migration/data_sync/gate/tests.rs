use datazen_driver_api::{ColumnSchema, TableSchema};

use super::*;

fn col(name: &str, ty: &str, nullable: bool, pk: bool) -> ColumnSchema {
    ColumnSchema {
        name: name.into(),
        data_type: ty.into(),
        nullable,
        default_value: None,
        comment: None,
        is_primary_key: pk,
        is_auto_increment: false,
    }
}

fn schema(name: &str, cols: Vec<ColumnSchema>, pks: Vec<&str>) -> TableSchema {
    TableSchema {
        table_name: name.into(),
        columns: cols,
        primary_keys: pks.into_iter().map(str::to_string).collect(),
        indexes: vec![],
        foreign_keys: vec![],
        check_constraints: vec![],
        table_options: Default::default(),
    }
}

#[test]
fn identical_mysql_tables_pass_even_if_column_order_differs() {
    let src = schema(
        "users",
        vec![
            col("id", "INT", false, true),
            col("email", "VARCHAR(64)", false, false),
            col("age", "INT", true, false),
        ],
        vec!["id"],
    );
    let tgt = schema(
        "clients",
        vec![
            col("age", "INTEGER", true, false),
            col("id", "INT(11)", false, true),
            col("email", "varchar(64)", false, false),
        ],
        vec!["id"],
    );
    let v = check_table_gate("mysql", &src, &tgt);
    assert_eq!(
        v,
        GateVerdict::Compatible {
            primary_key: vec!["id".into()]
        }
    );
    assert!(v.is_compatible());
    assert!(v.reason_text().is_empty());
    assert_eq!(v.clone().into_result().unwrap(), vec!["id"]);
}

#[test]
fn missing_pk_is_incompatible() {
    let src = schema("t", vec![col("id", "INT", false, false)], vec![]);
    let tgt = schema("t", vec![col("id", "INT", false, false)], vec![]);
    let v = check_table_gate("mysql", &src, &tgt);
    assert!(!v.is_compatible());
    assert!(v.reason_text().contains("PRIMARY KEY"));
    assert!(v.into_result().is_err());
}

#[test]
fn pk_from_column_flags_when_list_empty() {
    let src = schema("t", vec![col("id", "INT", false, true)], vec![]);
    let tgt = schema("t", vec![col("id", "INT", false, true)], vec![]);
    assert!(check_table_gate("mysql", &src, &tgt).is_compatible());
}

#[test]
fn composite_pk_order_matters() {
    let src = schema(
        "t",
        vec![
            col("tenant_id", "INT", false, true),
            col("user_id", "INT", false, true),
        ],
        vec!["tenant_id", "user_id"],
    );
    let tgt = schema(
        "t",
        vec![
            col("tenant_id", "INT", false, true),
            col("user_id", "INT", false, true),
        ],
        vec!["user_id", "tenant_id"],
    );
    let v = check_table_gate("mysql", &src, &tgt);
    match v {
        GateVerdict::Incompatible { issues } => {
            assert_eq!(issues[0].code, CompatCode::PrimaryKeyMismatch);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn sqlserver_identity_attributes_must_match_and_identity_must_be_a_key() {
    let mut source = schema("t", vec![col("id", "INT", false, true)], vec!["id"]);
    source.columns[0].is_auto_increment = true;
    let mut target = source.clone();
    target.columns[0].is_auto_increment = false;
    let result = check_table_gate("sqlserver", &source, &target);
    assert!(matches!(result, GateVerdict::Incompatible { ref issues }
        if issues.iter().any(|issue| issue.code == CompatCode::WriteabilityMismatch)));

    target = source.clone();
    source.columns.push(col("sequence", "INT", false, false));
    target.columns.push(col("sequence", "INT", false, false));
    source.columns[1].is_auto_increment = true;
    target.columns[1].is_auto_increment = true;
    let result = check_table_gate("sqlserver", &source, &target);
    assert!(matches!(result, GateVerdict::Incompatible { ref issues }
        if issues.iter().any(|issue| issue.code == CompatCode::WriteabilityMismatch)));
}

#[test]
fn extra_and_missing_columns_listed() {
    let src = schema(
        "t",
        vec![col("id", "INT", false, true), col("a", "INT", true, false)],
        vec!["id"],
    );
    let tgt = schema(
        "t",
        vec![col("id", "INT", false, true), col("b", "INT", true, false)],
        vec!["id"],
    );
    let v = check_table_gate("mysql", &src, &tgt);
    match v {
        GateVerdict::Incompatible { issues } => {
            assert!(issues.iter().any(
                |i| i.code == CompatCode::ColumnMissing && i.column.as_deref() == Some("a")
            ));
            assert!(
                issues
                    .iter()
                    .any(|i| i.code == CompatCode::ColumnExtra
                        && i.column.as_deref() == Some("b"))
            );
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn type_and_nullability_mismatch() {
    let src = schema(
        "t",
        vec![
            col("id", "INT", false, true),
            col("note", "TEXT", true, false),
            col("n", "INT", true, false),
        ],
        vec!["id"],
    );
    let tgt = schema(
        "t",
        vec![
            col("id", "BIGINT", false, true),
            col("note", "VARCHAR(20)", true, false),
            col("n", "INT", false, false),
        ],
        vec!["id"],
    );
    let v = check_table_gate("mysql", &src, &tgt);
    match v {
        GateVerdict::Incompatible { issues } => {
            assert!(issues.iter().any(|i| i.code == CompatCode::TypeMismatch));
            assert!(issues
                .iter()
                .any(|i| i.code == CompatCode::NullabilityMismatch));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn view_is_not_a_base_table() {
    let issue = check_base_table(&TableType::View, "source", "v").unwrap();
    assert_eq!(issue.code, CompatCode::NotBaseTable);
    assert!(check_base_table(&TableType::Table, "source", "t").is_none());
    assert!(check_base_table(&TableType::MaterializedView, "target", "m").is_some());
    assert!(check_base_table(&TableType::SystemTable, "source", "s").is_some());
}

#[test]
fn indexes_do_not_affect_gate() {
    let mut src = schema(
        "t",
        vec![col("id", "INT", false, true), col("n", "INT", true, false)],
        vec!["id"],
    );
    src.indexes.push(datazen_driver_api::IndexInfo {
        name: "idx_n".into(),
        columns: vec!["n".into()],
        is_unique: false,
        is_primary: false,
        index_type: "btree".into(),
    });
    let tgt = schema(
        "t",
        vec![col("id", "INT", false, true), col("n", "INT", true, false)],
        vec!["id"],
    );
    assert!(check_table_gate("mysql", &src, &tgt).is_compatible());
}
