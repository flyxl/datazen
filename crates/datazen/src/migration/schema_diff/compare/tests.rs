use super::*;
use datazen_driver_api::{CheckConstraint, ColumnSchema, TableOptions};

fn col(name: &str, ty: &str) -> ColumnSchema {
    ColumnSchema {
        name: name.into(),
        data_type: ty.into(),
        nullable: true,
        default_value: None,
        comment: None,
        is_primary_key: false,
        is_auto_increment: false,
    }
}

fn schema(cols: Vec<ColumnSchema>) -> TableSchema {
    TableSchema {
        table_name: "users".into(),
        columns: cols,
        primary_keys: vec![],
        indexes: vec![],
        foreign_keys: vec![],
        check_constraints: vec![],
        table_options: Default::default(),
    }
}

#[test]
fn source_column_missing_on_target_is_add() {
    let src = schema(vec![col("id", "int"), col("email", "varchar")]);
    let tgt = schema(vec![col("id", "int")]);
    let diff = diff_table_schemas("users", &src, &tgt, None);
    assert_eq!(diff.missing_on_target.len(), 1);
    assert_eq!(diff.missing_on_target[0].name, "email");
    assert_eq!(diff.added.len(), 1);
    assert!(diff.extra_on_target.is_empty());
}

#[test]
fn column_default_and_auto_increment_changes_are_detected() {
    let mut src_col = col("id", "int");
    src_col.default_value = Some("0".into());
    src_col.is_auto_increment = true;
    let mut tgt_col = col("id", "int");
    tgt_col.default_value = Some("1".into());
    let src = schema(vec![src_col]);
    let tgt = schema(vec![tgt_col]);
    let diff = diff_table_schemas("users", &src, &tgt, None);
    assert_eq!(diff.changed.len(), 1);
    assert!(diff.changed[0]
        .changes
        .contains(&super::super::types::ColumnChange::Default));
    assert!(diff.changed[0]
        .changes
        .contains(&super::super::types::ColumnChange::AutoIncrement));
}

#[test]
fn target_only_column_is_drop() {
    let src = schema(vec![col("id", "int")]);
    let tgt = schema(vec![col("id", "int"), col("legacy", "text")]);
    let diff = diff_table_schemas("users", &src, &tgt, None);
    assert_eq!(diff.extra_on_target.len(), 1);
    assert_eq!(diff.extra_on_target[0].name, "legacy");
    assert_eq!(diff.removed.len(), 1);
}

fn index(name: &str, columns: &[&str], unique: bool) -> IndexInfo {
    IndexInfo {
        name: name.into(),
        columns: columns.iter().map(|c| (*c).into()).collect(),
        is_unique: unique,
        is_primary: false,
        index_type: "btree".into(),
    }
}

#[test]
fn index_column_change_is_drop_and_create() {
    let mut src = schema(vec![col("id", "int"), col("email", "varchar")]);
    src.indexes.push(index("idx_email", &["email"], false));
    let mut tgt = schema(vec![col("id", "int"), col("email", "varchar")]);
    tgt.indexes
        .push(index("idx_email", &["id", "email"], false));
    let diff = diff_indexes(&src, &tgt);
    assert_eq!(diff.extra_on_target.len(), 1);
    assert_eq!(diff.extra_on_target[0].columns, vec!["id", "email"]);
    assert_eq!(diff.missing_on_target.len(), 1);
    assert_eq!(diff.missing_on_target[0].columns, vec!["email"]);
}

#[test]
fn index_unique_change_is_drop_and_create() {
    let mut src = schema(vec![col("id", "int")]);
    src.indexes.push(index("idx_id", &["id"], true));
    let mut tgt = schema(vec![col("id", "int")]);
    tgt.indexes.push(index("idx_id", &["id"], false));
    let diff = diff_indexes(&src, &tgt);
    assert_eq!(diff.extra_on_target.len(), 1);
    assert!(!diff.extra_on_target[0].is_unique);
    assert_eq!(diff.missing_on_target.len(), 1);
    assert!(diff.missing_on_target[0].is_unique);
}

#[test]
fn index_prefix_length_difference_is_not_treated_as_equal() {
    let mut src = schema(vec![col("id", "int"), col("region", "text")]);
    src.indexes
        .push(index("idx_region", &["region(10)"], false));
    let mut tgt = schema(vec![col("id", "int"), col("region", "text")]);
    tgt.indexes
        .push(index("idx_region", &["region(255)"], false));
    let diff = diff_indexes(&src, &tgt);
    assert_eq!(diff.missing_on_target[0].columns, vec!["region(10)"]);
    assert_eq!(diff.extra_on_target[0].columns, vec!["region(255)"]);
}

#[test]
fn index_type_difference_is_not_treated_as_equal() {
    let mut src = schema(vec![col("id", "int")]);
    src.indexes.push(index("idx_id", &["id"], false));
    let mut tgt = schema(vec![col("id", "int")]);
    let mut hash = index("idx_id", &["id"], false);
    hash.index_type = "hash".into();
    tgt.indexes.push(hash);

    let diff = diff_indexes(&src, &tgt);
    assert_eq!(diff.missing_on_target.len(), 1);
    assert_eq!(diff.extra_on_target.len(), 1);
}

#[test]
fn check_constraints_are_diffed_by_name_without_changing_expression_semantics() {
    let mut src = schema(vec![col("id", "int")]);
    src.check_constraints.push(CheckConstraint {
        name: "users_age_check".into(),
        expression: "age >= 0".into(),
    });
    let mut tgt = schema(vec![col("id", "int")]);
    tgt.check_constraints.push(CheckConstraint {
        name: "users_age_check".into(),
        expression: "  age >= 0  ".into(),
    });
    assert!(diff_table_schemas("users", &src, &tgt, None)
        .missing_check_constraints
        .is_empty());

    tgt.check_constraints[0].expression = "age > 0".into();
    let diff = diff_table_schemas("users", &src, &tgt, None);
    assert_eq!(diff.missing_check_constraints[0].name, "users_age_check");
    assert_eq!(diff.extra_check_constraints[0].expression, "age > 0");

    src.check_constraints[0].expression = "name = 'A B'".into();
    tgt.check_constraints[0].expression = "name = 'a b'".into();
    let diff = diff_table_schemas("users", &src, &tgt, None);
    assert_eq!(diff.missing_check_constraints[0].expression, "name = 'A B'");
    assert_eq!(diff.extra_check_constraints[0].expression, "name = 'a b'");

    src.check_constraints[0].expression = "name = 'a  b'".into();
    tgt.check_constraints[0].expression = "name = 'a b'".into();
    let diff = diff_table_schemas("users", &src, &tgt, None);
    assert_eq!(
        diff.missing_check_constraints[0].expression,
        "name = 'a  b'"
    );
    assert_eq!(diff.extra_check_constraints[0].expression, "name = 'a b'");
}

#[test]
fn table_options_are_diffed_without_fabricating_unsupported_values() {
    let mut src = schema(vec![col("id", "int")]);
    src.table_options = TableOptions {
        comment: Some("orders".into()),
        engine: Some("InnoDB".into()),
        charset: Some("utf8mb4".into()),
        ..TableOptions::default()
    };
    let mut tgt = schema(vec![col("id", "int")]);
    tgt.table_options = TableOptions {
        comment: None,
        engine: Some("InnoDB".into()),
        charset: Some("latin1".into()),
        ..TableOptions::default()
    };
    let diff = diff_table_schemas("orders", &src, &tgt, None);
    let options = diff.table_options.expect("table option diff");
    assert_eq!(options.source.comment.as_deref(), Some("orders"));
    assert_eq!(options.target.charset.as_deref(), Some("latin1"));
    assert!(options.changes.contains(&TableOptionChange::Comment));
    assert!(options.changes.contains(&TableOptionChange::Charset));
    assert!(!options.changes.contains(&TableOptionChange::Engine));
}

// ------------------------------------------------ IR 对比（F4c-3 自桌面
// `commands/sync/tests.rs` 逐字迁移：断言的是 `diff_table_schemas_ir` /
// `format_ir_type` 的行为，属算法测试，按边界方案 §3「算法测试留在
// modules」的纪律落位；两个 raw-diff 测试同批归位。

fn ir_col(name: &str, ir_type: IRType, nullable: bool, is_primary_key: bool) -> IRColumn {
    IRColumn {
        name: name.into(),
        ir_type,
        nullable,
        default_expr: None,
        is_primary_key,
        is_auto_increment: false,
        comment: None,
    }
}

#[test]
fn ir_diff_treats_equivalent_varchar_as_same() {
    // Postgres `character varying(100)` and MySQL `varchar(100)` both map to
    // IRType::Varchar { length: Some(100) } — must not report dataType change.
    let src = IRTable {
        name: "t".into(),
        columns: vec![ir_col(
            "name",
            IRType::Varchar { length: Some(100) },
            true,
            false,
        )],
        primary_keys: vec![],
        table_options: None,
    };
    let tgt = IRTable {
        name: "t".into(),
        columns: vec![ir_col(
            "name",
            IRType::Varchar { length: Some(100) },
            true,
            false,
        )],
        primary_keys: vec![],
        table_options: None,
    };

    let diff = diff_table_schemas_ir("t", &src, &tgt);
    assert!(diff.added.is_empty());
    assert!(diff.removed.is_empty());
    assert!(diff.changed.is_empty());
}

#[test]
fn ir_diff_detects_columns_missing_on_target() {
    let src = IRTable {
        name: "t".into(),
        columns: vec![
            ir_col("id", IRType::Int64, false, true),
            ir_col("email", IRType::Text, true, false),
        ],
        primary_keys: vec!["id".into()],
        table_options: None,
    };
    let tgt = IRTable {
        name: "t".into(),
        columns: vec![ir_col("id", IRType::Int64, false, true)],
        primary_keys: vec!["id".into()],
        table_options: None,
    };

    let diff = diff_table_schemas_ir("t", &src, &tgt);
    assert_eq!(diff.missing_on_target.len(), 1);
    assert_eq!(diff.missing_on_target[0].name, "email");
    assert_eq!(diff.added.len(), 1);
    assert!(diff.extra_on_target.is_empty());
    assert!(diff.changed.is_empty());
}

#[test]
fn ir_diff_detects_type_nullable_and_pk_changes() {
    let src = IRTable {
        name: "t".into(),
        columns: vec![
            ir_col("id", IRType::Int32, false, true),
            ir_col("name", IRType::Varchar { length: Some(50) }, true, false),
        ],
        primary_keys: vec!["id".into()],
        table_options: None,
    };
    let tgt = IRTable {
        name: "t".into(),
        columns: vec![
            ir_col("id", IRType::Int64, false, false),
            ir_col("name", IRType::Varchar { length: Some(50) }, false, false),
            ir_col("extra", IRType::Text, true, false),
        ],
        primary_keys: vec![],
        table_options: None,
    };

    let diff = diff_table_schemas_ir("t", &src, &tgt);
    assert!(
        diff.added.is_empty(),
        "source columns are all present on target"
    );
    assert_eq!(diff.removed.len(), 1);
    assert_eq!(diff.removed[0].name, "extra");
    assert_eq!(diff.removed[0].data_type, "Text");
    assert_eq!(diff.changed.len(), 2);

    let id = diff.changed.iter().find(|c| c.name == "id").unwrap();
    assert!(id.changes.contains(&"dataType".into()));
    assert!(id.changes.contains(&"isPrimaryKey".into()));
    assert_eq!(id.source.data_type, "Int32");
    assert_eq!(id.target.data_type, "Int64");

    let name = diff.changed.iter().find(|c| c.name == "name").unwrap();
    assert_eq!(name.changes, vec!["nullable".to_string()]);
}

#[test]
fn format_ir_type_is_stable() {
    assert_eq!(
        format_ir_type(&IRType::Varchar { length: Some(255) }),
        "Varchar(Some(255))"
    );
    assert_eq!(
        format_ir_type(&IRType::Varchar { length: None }),
        "Varchar(None)"
    );
    assert_eq!(
        format_ir_type(&IRType::Decimal {
            precision: 10,
            scale: 2
        }),
        "Decimal(10,2)"
    );
}

#[test]
fn raw_diff_still_flags_native_string_mismatch() {
    let src = schema(vec![col("name", "character varying(100)")]);
    let tgt = schema(vec![col("name", "varchar(100)")]);

    let diff = diff_table_schemas("users", &src, &tgt, None);
    assert_eq!(diff.changed.len(), 1);
    assert!(diff.changed[0].changes.contains(&"dataType".into()));
}

#[test]
fn diff_table_schemas_detects_added_removed_changed() {
    let mut src = schema(vec![
        col("id", "integer"),
        col("name", "text"),
        col("legacy", "text"),
    ]);
    src.primary_keys = vec!["id".into()];
    let mut tgt = schema(vec![
        col("id", "integer"),
        col("name", "varchar"),
        col("email", "text"),
    ]);
    tgt.primary_keys = vec!["id".into()];

    // Source = desired state: columns on src missing from tgt are "added" (to target).
    let diff = diff_table_schemas("users", &src, &tgt, None);
    assert_eq!(diff.added.len(), 1);
    assert_eq!(diff.added[0].name, "legacy");
    assert_eq!(diff.removed.len(), 1);
    assert_eq!(diff.removed[0].name, "email");
    assert_eq!(diff.changed.len(), 1);
    assert_eq!(diff.changed[0].name, "name");
    assert!(diff.changed[0].changes.contains(&"dataType".into()));
}
