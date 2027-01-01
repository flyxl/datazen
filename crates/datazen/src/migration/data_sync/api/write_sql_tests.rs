use super::*;
use datazen_driver_api::mock_driver::{MockDriver, MockDriverOptions};
use datazen_driver_api::ColumnSchema;

fn sqlserver_schema(identity: bool) -> TableSchema {
    TableSchema {
        table_name: "target".into(),
        columns: vec![
            ColumnSchema {
                name: "id".into(),
                data_type: "int".into(),
                nullable: false,
                default_value: None,
                comment: None,
                is_primary_key: true,
                is_auto_increment: identity,
            },
            ColumnSchema {
                name: "label".into(),
                data_type: "nvarchar(64)".into(),
                nullable: true,
                default_value: None,
                comment: None,
                is_primary_key: false,
                is_auto_increment: false,
            },
        ],
        primary_keys: vec!["id".into()],
        indexes: Vec::new(),
        foreign_keys: Vec::new(),
        check_constraints: Vec::new(),
        table_options: Default::default(),
    }
}

fn insert_changes(id: Option<Value>) -> TableChangeSet {
    TableChangeSet {
        source_table: "source".into(),
        target_table: "target".into(),
        changes: vec![RowChange {
            operation: ChangeOperation::Insert,
            key: vec![Value::Integer(1)],
            source_row: Some(vec![id, Some(Value::String("x".into()))]),
            target_row: None,
            changed_columns: Vec::new(),
            selected: true,
        }],
    }
}

// ---- 自宿主 apply.rs 原样迁入（错误改走 DataSyncError，文本不变） ----

#[test]
fn sqlserver_write_preflight_rejects_identity_inserts_without_session_support() {
    let schema = sqlserver_schema(true);
    let error = sqlserver_write_preflight(
        &schema,
        &insert_changes(Some(Value::Integer(1))),
        ConflictPolicy::Abort,
        false,
    )
    .expect_err("IDENTITY_INSERT must not be silently skipped");
    assert!(error.to_string().contains("IDENTITY_INSERT"), "{error}");
}

#[test]
fn sqlserver_write_preflight_rejects_unverifiable_string_conditions() {
    let schema = sqlserver_schema(false);
    let changes = TableChangeSet {
        source_table: "source".into(),
        target_table: "target".into(),
        changes: vec![RowChange {
            operation: ChangeOperation::Update,
            key: vec![Value::Integer(1)],
            source_row: Some(vec![
                Some(Value::Integer(1)),
                Some(Value::String("new".into())),
            ]),
            target_row: Some(vec![
                Some(Value::Integer(1)),
                Some(Value::String("old".into())),
            ]),
            changed_columns: vec!["label".into()],
            selected: true,
        }],
    };
    let error = sqlserver_write_preflight(&schema, &changes, ConflictPolicy::Abort, false)
        .expect_err("case/trailing-space changes require exact SQL equality");
    assert!(
        error.to_string().contains("collation and trailing-space"),
        "{error}"
    );
    assert!(sqlserver_write_preflight(&schema, &changes, ConflictPolicy::Force, false).is_ok());
}

#[test]
fn identity_insert_runtime_target_requires_projected_identity_and_session_toggle() {
    let schema = sqlserver_schema(true);
    let projection = vec!["id".to_string(), "label".to_string()];
    let target = identity_insert_target_for_projection(
        "sqlserver",
        &schema,
        &projection,
        "target_db",
        Some("dbo"),
        "target",
        true,
        true,
    )
    .expect("projected identity insert must carry its runtime session target");
    assert_eq!(target.database, "target_db");
    assert_eq!(target.schema.as_deref(), Some("dbo"));
    assert_eq!(target.table, "target");

    assert!(identity_insert_target_for_projection(
        "sqlserver",
        &schema,
        &["label".into()],
        "target_db",
        Some("dbo"),
        "target",
        true,
        true,
    )
    .is_none());
    assert!(identity_insert_target_for_projection(
        "sqlserver",
        &schema,
        &projection,
        "target_db",
        Some("dbo"),
        "target",
        true,
        false,
    )
    .is_none());
}

#[test]
fn explicit_identity_insert_rejects_missing_or_null_source_identity_values() {
    let schema = sqlserver_schema(true);
    let projection = vec!["id".to_string(), "label".to_string()];
    assert!(
        validate_projected_identity_values(&schema, &projection, &insert_changes(None))
            .unwrap_err()
            .to_string()
            .contains("missing or NULL")
    );
    assert!(validate_projected_identity_values(
        &schema,
        &projection,
        &insert_changes(Some(Value::Null))
    )
    .unwrap_err()
    .to_string()
    .contains("missing or NULL"));
    assert!(validate_projected_identity_values(
        &schema,
        &projection,
        &insert_changes(Some(Value::Integer(1)))
    )
    .is_ok());
    assert!(validate_projected_identity_values(
        &schema,
        &["label".into()],
        &insert_changes(None)
    )
    .is_ok());
}

// ---- 自宿主 apply.rs 迁入：投影漂移拒绝（改走切片签名） ----

#[test]
fn reordered_target_columns_keep_canonical_values_and_reject_drift() {
    use super::super::{generate_table_sql, ChangeSet, ComparisonResult, TableResult};

    let opts = SyncOptions::default();
    let mut result = TableResult::matched(
        "source",
        "target",
        vec![RowChange::update(
            vec![Value::Integer(1)],
            vec![
                Some(Value::Integer(1)),
                Some(Value::Integer(10)),
                Some(Value::Integer(20)),
            ],
            vec![
                Some(Value::Integer(1)),
                Some(Value::Integer(9)),
                Some(Value::Integer(20)),
            ],
            vec!["a".into()],
            &opts,
        )],
    );
    result.columns = vec!["id".into(), "a".into(), "b".into()];
    result.column_types = vec!["INT".into(); 3];
    result.primary_keys = vec!["id".into()];
    let mut schema = TableSchema {
        table_name: "target".into(),
        columns: ["id", "b", "a"]
            .iter()
            .map(|name| ColumnSchema {
                name: (*name).into(),
                data_type: "INT".into(),
                nullable: false,
                default_value: None,
                comment: None,
                is_primary_key: *name == "id",
                is_auto_increment: false,
            })
            .collect(),
        primary_keys: vec!["id".into()],
        indexes: vec![],
        foreign_keys: vec![],
        check_constraints: vec![],
        table_options: Default::default(),
    };
    let types = resolve_projection_types(
        &result.columns,
        &result.column_types,
        &result.primary_keys,
        &schema,
        "mysql",
    )
    .unwrap();
    let set =
        ChangeSet::from_comparison("t", &ComparisonResult::new(vec![result.clone()]), &opts);
    let statements = generate_table_sql(
        &set.tables[0],
        None,
        &result.primary_keys,
        &result.columns,
        &types,
        |name| format!("`{name}`"),
        |_, _| "?".into(),
    )
    .unwrap();
    assert!(matches!(statements[0].parameters[0], Value::Integer(10)));
    assert_eq!(
        statements[0].sql,
        "UPDATE `target` SET `a` = ? WHERE `id` = ? AND (`a` = ? OR (`a` IS NULL AND ? IS NULL)) AND (`b` = ? OR (`b` IS NULL AND ? IS NULL))"
    );
    schema.primary_keys = vec!["b".into()];
    assert!(resolve_projection_types(
        &result.columns,
        &result.column_types,
        &result.primary_keys,
        &schema,
        "mysql"
    )
    .is_err());
    schema.primary_keys = vec!["id".into()];
    schema.columns[2].data_type = "TEXT".into();
    assert!(resolve_projection_types(
        &result.columns,
        &result.column_types,
        &result.primary_keys,
        &schema,
        "mysql"
    )
    .is_err());
    result.columns.clear();
    assert!(resolve_projection_types(
        &result.columns,
        &result.column_types,
        &result.primary_keys,
        &schema,
        "mysql"
    )
    .is_err());
}

// ---- 新增：复核门禁先于端口（下沉后的顺序契约） ----

/// 一个绝不能被触碰的端口：门禁（复核校验/空批次/关系匹配）必须
/// 在任何宿主状态查询之前完成拒绝。
struct UntouchedHost;

impl BatchSqlHost for UntouchedHost {
    fn write_sql_context(&self, _target_table: &str) -> Result<BatchSqlContext, DataSyncError> {
        panic!("the reviewed-batch gates must reject before any host lookup");
    }
}

fn relation_for(table: &str) -> RelationIdentity {
    RelationIdentity {
        database: "app".into(),
        schema: None,
        table: table.into(),
    }
}

fn reviewed_insert(id: Option<Value>, selected: bool) -> RowChange {
    RowChange {
        operation: ChangeOperation::Insert,
        key: vec![Value::Integer(1)],
        source_row: Some(vec![id, Some(Value::String("x".into()))]),
        target_row: None,
        changed_columns: Vec::new(),
        selected,
    }
}

#[test]
fn an_unreviewed_row_is_rejected_before_any_host_lookup() {
    let error = generate_reviewed_batch_sql(
        &UntouchedHost,
        &relation_for("target"),
        "source",
        "target",
        vec![reviewed_insert(Some(Value::Integer(1)), false)],
        &SyncOptions::default(),
    )
    .expect_err("an unreviewed row must never reach statement assembly");
    assert!(
        error
            .to_string()
            .contains("carries an unreviewed insert row"),
        "{error}"
    );
}

#[test]
fn a_batch_relation_mismatch_is_rejected_before_any_host_lookup() {
    let error = generate_reviewed_batch_sql(
        &UntouchedHost,
        &relation_for("other"),
        "source",
        "target",
        vec![reviewed_insert(Some(Value::Integer(1)), true)],
        &SyncOptions::default(),
    )
    .expect_err("the relation identity must match the target table");
    assert!(
        error
            .to_string()
            .contains("does not match target table target"),
        "{error}"
    );
}

#[test]
fn an_empty_batch_returns_no_statements_without_any_host_lookup() {
    let statements = generate_reviewed_batch_sql(
        &UntouchedHost,
        &relation_for("target"),
        "source",
        "target",
        Vec::new(),
        &SyncOptions::default(),
    )
    .expect("an empty reviewed batch is a no-op, not an error");
    assert!(statements.is_empty());
}

// ---- 新增：装配 happy path（哑适配器 + mock 驱动） ----

struct DummySource;

impl datazen_driver_api::SyncSourceAdapter for DummySource {
    fn column_to_ir(
        &self,
        column: &ColumnSchema,
        _native_full_type: Option<&str>,
    ) -> datazen_driver_api::IRColumn {
        datazen_driver_api::IRColumn {
            name: column.name.clone(),
            ir_type: datazen_driver_api::IRType::Int32,
            nullable: column.nullable,
            default_expr: None,
            is_primary_key: column.is_primary_key,
            is_auto_increment: column.is_auto_increment,
            comment: None,
        }
    }
}

struct DummyTarget;

impl datazen_driver_api::SyncTargetAdapter for DummyTarget {
    fn ir_type_to_native(&self, _ir_type: &datazen_driver_api::IRType) -> String {
        "INT".into()
    }
    fn format_default(&self, _default: &datazen_driver_api::IRDefault) -> Option<String> {
        None
    }
    fn format_literal(
        &self,
        _value: &Option<Value>,
        _ir_type: &datazen_driver_api::IRType,
    ) -> String {
        "NULL".into()
    }
    fn quote_ident(&self, name: &str) -> String {
        format!("\"{name}\"")
    }
    fn qualify_relation(&self, database: &str, schema: Option<&str>, table: &str) -> String {
        match schema {
            Some(schema) => format!("\"{database}\".\"{schema}\".\"{table}\""),
            None => format!("\"{database}\".\"{table}\""),
        }
    }
}

fn mock_mysql() -> std::sync::Arc<MockDriver> {
    MockDriver::new(
        "mysql",
        MockDriverOptions {
            parameterized_writes: true,
            ..Default::default()
        },
    )
}

#[test]
fn a_reviewed_insert_assembles_a_parameterized_write() {
    let schema = sqlserver_schema(false);
    let driver = mock_mysql();
    let dialect = datazen_driver_api::LegacySqlDialect::new(driver.as_ref());
    let ctx = WriteSqlContext {
        family: "mysql",
        database: "app",
        schema: None,
        schema_obj: &schema,
        preview_source: &DummySource,
        preview_target: &DummyTarget,
        dialect: &dialect,
        identity_insert_requires_session_toggle: false,
    };
    let change_set = insert_changes(Some(Value::Integer(1)));
    let statements = generate_write_sql_for_table(
        &ctx,
        &change_set,
        &["id".to_string(), "label".to_string()],
        &["int".to_string(), "nvarchar(64)".to_string()],
        &["id".to_string()],
        ConflictPolicy::Abort,
    )
    .expect("a matched projection with a primary key must assemble");
    assert_eq!(statements.len(), 1);
    assert_eq!(statements[0].operation, ChangeOperation::Insert);
    assert!(
        statements[0]
            .sql
            .starts_with("INSERT INTO \"app\".\"target\""),
        "{}",
        statements[0].sql
    );
    assert!(
        statements[0].sql.contains("?"),
        "parameterized writes must bind values, not inline them: {}",
        statements[0].sql
    );
    assert!(
        statements[0].identity_insert.is_none(),
        "non-sqlserver families never carry an identity-insert target"
    );
}

#[test]
fn a_stale_projection_is_refused_as_compare_again() {
    let schema = sqlserver_schema(false);
    let driver = mock_mysql();
    let dialect = datazen_driver_api::LegacySqlDialect::new(driver.as_ref());
    let ctx = WriteSqlContext {
        family: "mysql",
        database: "app",
        schema: None,
        schema_obj: &schema,
        preview_source: &DummySource,
        preview_target: &DummyTarget,
        dialect: &dialect,
        identity_insert_requires_session_toggle: false,
    };
    let change_set = insert_changes(Some(Value::Integer(1)));
    let error = generate_write_sql_for_table(
        &ctx,
        &change_set,
        &["id".to_string(), "label".to_string(), "extra".to_string()],
        &[
            "int".to_string(),
            "nvarchar(64)".to_string(),
            "int".to_string(),
        ],
        &["id".to_string()],
        ConflictPolicy::Abort,
    )
    .expect_err("a projection that no longer matches the schema must be refused");
    assert_eq!(
        error.to_string(),
        "comparison projection is stale or missing; compare again"
    );
}

#[test]
fn sync_options_input_overrides_defaults() {
    let input = SyncOptionsInput {
        insert: Some(false),
        update: Some(true),
        delete: Some(true),
        matching_strategy: None,
        batch_size: Some(50),
        large_value_mode: None,
        conflict_policy: None,
    };
    let opts = resolve_options(Some(input));
    assert!(!opts.insert);
    assert!(opts.update);
    assert!(opts.delete);
    assert_eq!(opts.batch_size, 50);
}
