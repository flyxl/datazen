use super::*;
use crate::migration::data_transfer::filter::FilterLogic;
use crate::migration::data_transfer::model::Endpoint;
use crate::migration::data_transfer::model::TransferRecordsetTupleRange;
use async_trait::async_trait;
use datazen_driver_api::filters::{FilterCondition, FilterOperator};
use datazen_driver_api::ColumnSchema;
use datazen_driver_api::{
    ConnectionConfig, ConnectionHandle, DatabaseDriver, DatabaseType, DriverError,
    MultiQueryResult, QueryResult, ServerInfo, TableInfo,
};

fn schema(primary_keys: &[&str]) -> TableSchema {
    TableSchema {
        table_name: "users".into(),
        columns: vec![
            ColumnSchema {
                name: "id".into(),
                data_type: "INTEGER".into(),
                nullable: false,
                default_value: None,
                comment: None,
                is_primary_key: primary_keys.contains(&"id"),
                is_auto_increment: false,
            },
            ColumnSchema {
                name: "name".into(),
                data_type: "TEXT".into(),
                nullable: false,
                default_value: None,
                comment: None,
                is_primary_key: primary_keys.contains(&"name"),
                is_auto_increment: false,
            },
        ],
        primary_keys: primary_keys.iter().map(|v| (*v).into()).collect(),
        indexes: vec![],
        foreign_keys: vec![],
        check_constraints: vec![],
        table_options: Default::default(),
    }
}

fn rs(order_by: Option<&str>) -> TransferRecordset {
    TransferRecordset {
        order_by: order_by.map(str::to_string),
        start: Some(TransferRecordsetBound {
            value: serde_json::json!(2),
            inclusive: true,
        }),
        end: Some(TransferRecordsetBound {
            value: serde_json::json!(5),
            inclusive: false,
        }),
        tuple_range: None,
        limit: Some(10),
    }
}

fn tuple_recordset(
    columns: &[&str],
    start: Option<(Vec<serde_json::Value>, bool)>,
    end: Option<(Vec<serde_json::Value>, bool)>,
) -> TransferRecordset {
    TransferRecordset {
        order_by: None,
        start: None,
        end: None,
        tuple_range: Some(TransferRecordsetTupleRange {
            columns: columns.iter().map(|column| (*column).to_string()).collect(),
            start: start
                .map(|(values, inclusive)| TransferRecordsetTupleBound { values, inclusive }),
            end: end.map(|(values, inclusive)| TransferRecordsetTupleBound { values, inclusive }),
        }),
        limit: None,
    }
}

fn three_column_schema() -> TableSchema {
    let mut schema = schema(&["name", "id"]);
    schema.table_name = "events".into();
    schema.columns[0].data_type = "BIGINT".into();
    schema.columns.push(ColumnSchema {
        name: "revision".into(),
        data_type: "NUMERIC(12,2)".into(),
        nullable: false,
        default_value: None,
        comment: None,
        is_primary_key: true,
        is_auto_increment: false,
    });
    schema.primary_keys = vec!["name".into(), "id".into(), "revision".into()];
    schema
}

#[test]
fn legacy_scalar_recordset_round_trips_without_new_wire_fields() {
    let legacy = serde_json::json!({
        "orderBy": "id",
        "start": { "value": "2", "inclusive": false },
        "end": { "value": "9", "inclusive": true },
        "limit": 4
    });
    let decoded: TransferRecordset = serde_json::from_value(legacy.clone()).unwrap();
    assert_eq!(serde_json::to_value(decoded).unwrap(), legacy);
    let omitted_inclusive: TransferRecordset = serde_json::from_value(serde_json::json!({
        "orderBy": "id",
        "end": { "value": "9" }
    }))
    .unwrap();
    assert!(omitted_inclusive.end.unwrap().inclusive);
}

#[test]
fn two_column_tuple_uses_native_row_predicates_and_declared_scan_order() {
    let schema = schema(&["name", "id"]);
    let recordset = tuple_recordset(
        &["name", "id"],
        Some((
            vec![serde_json::json!("東京"), serde_json::json!("-8")],
            true,
        )),
        Some((
            vec![serde_json::json!("東京"), serde_json::json!("2147483647")],
            false,
        )),
    );
    let scope = build_source_scope(
        &schema,
        None,
        Some(&recordset),
        '"',
        "postgresql",
        |index, data_type| Ok(format!("${index}::{}", data_type.unwrap_or("none"))),
        |column| {
            schema
                .columns
                .iter()
                .find(|candidate| candidate.name == column)
                .map(|candidate| candidate.data_type.clone())
        },
    )
    .unwrap();
    assert_eq!(
        scope.where_sql.as_deref(),
        Some(
            r#"WHERE ("name", "id") >= ($1::TEXT, $2::INTEGER) AND ("name", "id") < ($3::TEXT, $4::INTEGER)"#
        )
    );
    assert_eq!(
        scope.recordset_sql.as_deref(),
        Some(r#"ORDER BY "name" ASC, "id" ASC"#)
    );
    assert!(matches!(
        scope.params.as_slice(),
        [Value::String(start_name), Value::Integer(-8), Value::String(end_name), Value::Integer(2147483647)]
            if start_name == "東京" && end_name == "東京"
    ));
}

#[test]
fn three_column_tuple_binds_mixed_key_types_in_start_then_end_order() {
    let schema = three_column_schema();
    let recordset = tuple_recordset(
        &["name", "id", "revision"],
        Some((
            vec![
                serde_json::json!("租户雪"),
                serde_json::json!("-9223372036854775808"),
                serde_json::json!("-1.25"),
            ],
            false,
        )),
        Some((
            vec![
                serde_json::json!("租户雪"),
                serde_json::json!("9223372036854775807"),
                serde_json::json!("10.50"),
            ],
            true,
        )),
    );
    let scope = build_source_scope(
        &schema,
        None,
        Some(&recordset),
        '`',
        "mysql",
        |_, _| Ok("?".to_string()),
        |column| {
            schema
                .columns
                .iter()
                .find(|candidate| candidate.name == column)
                .map(|candidate| candidate.data_type.clone())
        },
    )
    .unwrap();
    assert_eq!(
        scope.where_sql.as_deref(),
        Some(
            "WHERE (`name`, `id`, `revision`) > (?, ?, ?) AND (`name`, `id`, `revision`) <= (?, ?, ?)"
        )
    );
    assert_eq!(
        scope.recordset_sql.as_deref(),
        Some("ORDER BY `name` ASC, `id` ASC, `revision` ASC")
    );
    assert!(matches!(
        scope.params.as_slice(),
        [
            Value::String(name1), Value::Integer(i64::MIN), Value::String(decimal1),
            Value::String(name2), Value::Integer(i64::MAX), Value::String(decimal2)
        ] if name1 == "租户雪" && name2 == "租户雪" && decimal1 == "-1.25" && decimal2 == "10.50"
    ));
}

#[test]
fn tuple_ranges_reject_partial_reordered_null_unknown_nullable_and_mixed_bounds() {
    let schema = schema(&["name", "id"]);
    let valid = tuple_recordset(
        &["name", "id"],
        Some((vec![serde_json::json!("x"), serde_json::json!(1)], true)),
        None,
    );
    let mut invalid = valid.clone();
    invalid.tuple_range.as_mut().unwrap().columns = vec!["id".into()];
    assert!(resolve_recordset(&invalid, &schema).is_err());
    invalid.tuple_range.as_mut().unwrap().columns = vec!["id".into(), "name".into()];
    assert!(resolve_recordset(&invalid, &schema).is_err());
    invalid = valid.clone();
    invalid
        .tuple_range
        .as_mut()
        .unwrap()
        .start
        .as_mut()
        .unwrap()
        .values
        .pop();
    assert!(resolve_recordset(&invalid, &schema).is_err());
    invalid = valid.clone();
    invalid
        .tuple_range
        .as_mut()
        .unwrap()
        .start
        .as_mut()
        .unwrap()
        .values[0] = serde_json::Value::Null;
    assert!(resolve_recordset(&invalid, &schema).is_err());
    invalid = valid.clone();
    invalid
        .tuple_range
        .as_mut()
        .unwrap()
        .start
        .as_mut()
        .unwrap()
        .values[0] = serde_json::json!(7);
    assert!(resolve_recordset(&invalid, &schema).is_err());
    invalid = valid.clone();
    invalid.order_by = Some("id".into());
    assert!(resolve_recordset(&invalid, &schema).is_err());

    let mut nullable_schema = schema.clone();
    nullable_schema.columns[1].nullable = true;
    assert!(resolve_recordset(&valid, &nullable_schema).is_err());
    let mut unknown_type_schema = schema;
    unknown_type_schema.columns[1].data_type = "custom_sortable".into();
    assert!(resolve_recordset(&valid, &unknown_type_schema).is_err());
}

#[test]
fn tuple_ranges_reject_reversed_empty_and_unverified_driver_ordering() {
    let schema = three_column_schema();
    let mut recordset = tuple_recordset(
        &["name", "id", "revision"],
        Some((
            vec![
                serde_json::json!("同名"),
                serde_json::json!(10),
                serde_json::json!("1"),
            ],
            true,
        )),
        Some((
            vec![
                serde_json::json!("同名"),
                serde_json::json!(9),
                serde_json::json!("2"),
            ],
            true,
        )),
    );
    assert!(resolve_recordset(&recordset, &schema).is_err());
    recordset
        .tuple_range
        .as_mut()
        .unwrap()
        .end
        .as_mut()
        .unwrap()
        .values[1] = serde_json::json!(10);
    recordset
        .tuple_range
        .as_mut()
        .unwrap()
        .end
        .as_mut()
        .unwrap()
        .values[2] = serde_json::json!("1.00");
    recordset
        .tuple_range
        .as_mut()
        .unwrap()
        .end
        .as_mut()
        .unwrap()
        .inclusive = false;
    assert!(resolve_recordset(&recordset, &schema).is_err());
    recordset
        .tuple_range
        .as_mut()
        .unwrap()
        .end
        .as_mut()
        .unwrap()
        .inclusive = true;
    assert!(resolve_recordset(&recordset, &schema).is_ok());
    let unsupported = build_source_scope(
        &schema,
        None,
        Some(&recordset),
        '"',
        "sqlite",
        |_, _| Ok("?".to_string()),
        |column| {
            schema
                .columns
                .iter()
                .find(|candidate| candidate.name == column)
                .map(|c| c.data_type.clone())
        },
    );
    assert!(unsupported
        .unwrap_err()
        .to_string()
        .contains("cannot guarantee"));
}

#[test]
fn defaults_to_single_effective_primary_key_and_parameterizes_scope() {
    let schema = schema(&["id"]);
    let scope = build_source_scope(
        &schema,
        None,
        Some(&rs(None)),
        '"',
        "postgresql",
        |index, data_type| Ok(format!("${index}::{}", data_type.unwrap_or("none"))),
        |column| {
            Some(
                schema
                    .columns
                    .iter()
                    .find(|c| c.name == column)?
                    .data_type
                    .clone(),
            )
        },
    )
    .unwrap();
    assert_eq!(
        scope.where_sql.as_deref(),
        Some(r#"WHERE ("id" >= $1::INTEGER) AND ("id" < $2::INTEGER)"#)
    );
    assert_eq!(
        scope.recordset_sql.as_deref(),
        Some(r#"ORDER BY "id" ASC LIMIT $3::none"#)
    );
    assert!(matches!(
        scope.params.as_slice(),
        [Value::Integer(2), Value::Integer(5), Value::Integer(10)]
    ));
}

#[test]
fn rejects_missing_primary_key_without_explicit_order_and_composite_default() {
    let no_pk = schema(&[]);
    assert!(resolve_recordset(&rs(None), &no_pk)
        .unwrap_err()
        .to_string()
        .contains("no primary key"));
    let composite = schema(&["id", "name"]);
    assert!(resolve_recordset(&rs(None), &composite)
        .unwrap_err()
        .to_string()
        .contains("composite"));
}

#[test]
fn rejects_invalid_bounds_limits_and_identifiers() {
    let schema = schema(&["id"]);
    let mut invalid = rs(Some("missing"));
    assert!(resolve_recordset(&invalid, &schema).is_err());
    invalid.order_by = Some("id".into());
    invalid.start = Some(TransferRecordsetBound {
        value: serde_json::Value::Null,
        inclusive: true,
    });
    assert!(resolve_recordset(&invalid, &schema).is_err());
    invalid.start = None;
    invalid.limit = Some(0);
    assert!(resolve_recordset(&invalid, &schema).is_err());
    invalid.limit = Some(i64::MAX as u64 + 1);
    assert!(resolve_recordset(&invalid, &schema).is_err());
}

#[test]
fn strict_recordset_serde_rejects_unknown_fields() {
    let result = serde_json::from_value::<TransferRecordset>(serde_json::json!({
        "orderBy": "id",
        "unknown": true
    }));
    assert!(result.is_err());
}

#[test]
fn test_tester_rejects_reversed_bounds_before_query() {
    let schema = schema(&["id"]);
    let mut recordset = rs(Some("id"));
    recordset.start.as_mut().unwrap().value = serde_json::json!("20");
    recordset.end.as_mut().unwrap().value = serde_json::json!("10");

    let result = build_source_scope(
        &schema,
        None,
        Some(&recordset),
        '"',
        "postgresql",
        |_, _| Ok("?".to_string()),
        |column| {
            schema
                .columns
                .iter()
                .find(|candidate| candidate.name == column)
                .map(|candidate| candidate.data_type.clone())
        },
    );
    assert!(result.is_err(), "start > end must fail closed before query");
}

#[test]
fn test_tester_rejects_integer_bound_overflow_from_frontend_text() {
    let schema = schema(&["id"]);
    let recordset = TransferRecordset {
        order_by: Some("id".into()),
        start: Some(TransferRecordsetBound {
            value: serde_json::json!("2147483648"),
            inclusive: true,
        }),
        end: None,
        tuple_range: None,
        limit: None,
    };

    let result = build_source_scope(
        &schema,
        None,
        Some(&recordset),
        '"',
        "postgresql",
        |_, _| Ok("?".to_string()),
        |column| {
            schema
                .columns
                .iter()
                .find(|candidate| candidate.name == column)
                .map(|candidate| candidate.data_type.clone())
        },
    );
    assert!(result.is_err(), "integer bound overflow must fail closed");
}

#[test]
fn equal_bounds_require_both_endpoints_to_be_inclusive() {
    let schema = schema(&["id"]);
    let mut recordset = rs(Some("id"));
    recordset.start.as_mut().unwrap().value = serde_json::json!("10");
    recordset.end.as_mut().unwrap().value = serde_json::json!("10");
    recordset.end.as_mut().unwrap().inclusive = true;
    assert!(resolve_recordset(&recordset, &schema).is_ok());

    recordset.end.as_mut().unwrap().inclusive = false;
    assert!(resolve_recordset(&recordset, &schema).is_err());
}

#[test]
fn typed_bounds_cover_signed_unsigned_and_malformed_integer_text() {
    let mut schema = schema(&["id"]);
    schema.columns[0].data_type = "BIGINT UNSIGNED".into();
    let mut recordset = rs(Some("id"));
    recordset.start.as_mut().unwrap().value = serde_json::json!("18446744073709551615");
    recordset.end = None;
    assert!(resolve_recordset(&recordset, &schema).is_ok());

    recordset.start.as_mut().unwrap().value = serde_json::json!("-1");
    assert!(resolve_recordset(&recordset, &schema).is_err());
    recordset.start.as_mut().unwrap().value = serde_json::json!("not-an-integer");
    assert!(resolve_recordset(&recordset, &schema).is_err());

    schema.columns[0].data_type = "SMALLINT".into();
    recordset.start.as_mut().unwrap().value = serde_json::json!("32768");
    assert!(resolve_recordset(&recordset, &schema).is_err());
}

#[test]
fn decimal_and_float_bounds_are_validated_before_comparison() {
    let mut schema = schema(&["id"]);
    schema.columns[0].data_type = "NUMERIC(12,4)".into();
    let mut recordset = rs(Some("id"));
    recordset.start.as_mut().unwrap().value = serde_json::json!("1.20");
    recordset.end.as_mut().unwrap().value = serde_json::json!("1.2");
    recordset.end.as_mut().unwrap().inclusive = true;
    assert!(resolve_recordset(&recordset, &schema).is_ok());
    recordset.end.as_mut().unwrap().value = serde_json::json!("1.19");
    assert!(resolve_recordset(&recordset, &schema).is_err());
    recordset.start.as_mut().unwrap().value = serde_json::json!("not-a-decimal");
    assert!(resolve_recordset(&recordset, &schema).is_err());

    schema.columns[0].data_type = "DOUBLE PRECISION".into();
    recordset.start.as_mut().unwrap().value = serde_json::json!("1.0");
    recordset.end.as_mut().unwrap().value = serde_json::json!("2.0");
    assert!(resolve_recordset(&recordset, &schema).is_ok());
    recordset.end.as_mut().unwrap().value = serde_json::json!("NaN");
    assert!(resolve_recordset(&recordset, &schema).is_err());
}

#[test]
fn text_bounds_remain_strings_and_fail_closed_when_collation_order_is_unknown() {
    let mut schema = schema(&["id"]);
    schema.columns[0].data_type = "VARCHAR(32)".into();
    let mut recordset = rs(Some("id"));
    recordset.start.as_mut().unwrap().value = serde_json::json!("b");
    recordset.end.as_mut().unwrap().value = serde_json::json!("a");
    assert!(resolve_recordset(&recordset, &schema).is_err());
    recordset.end.as_mut().unwrap().value = serde_json::json!("z");
    assert!(resolve_recordset(&recordset, &schema).is_err());
    recordset.end = None;
    let resolved = resolve_recordset(&recordset, &schema).unwrap();
    assert!(matches!(
        resolved.start.unwrap().values.as_slice(),
        [Value::String(value)] if value == "b"
    ));
}

#[test]
fn boolean_and_non_finite_bounds_fail_closed() {
    let mut schema = schema(&["id"]);
    schema.columns[0].data_type = "BOOLEAN".into();
    let mut recordset = rs(Some("id"));
    recordset.start.as_mut().unwrap().value = serde_json::json!("true");
    recordset.end.as_mut().unwrap().value = serde_json::json!("false");
    assert!(resolve_recordset(&recordset, &schema).is_err());

    recordset.start.as_mut().unwrap().value = serde_json::json!("false");
    recordset.end.as_mut().unwrap().value = serde_json::json!("true");
    let resolved = resolve_recordset(&recordset, &schema).unwrap();
    assert!(matches!(
        resolved.start.unwrap().values.as_slice(),
        [Value::Bool(false)]
    ));

    schema.columns[0].data_type = "DOUBLE PRECISION".into();
    recordset.start.as_mut().unwrap().value = serde_json::json!("Infinity");
    recordset.end.as_mut().unwrap().value = serde_json::json!("Infinity");
    assert!(resolve_recordset(&recordset, &schema).is_err());
    recordset.start.as_mut().unwrap().value = serde_json::Value::Null;
    assert!(resolve_recordset(&recordset, &schema).is_err());
}

#[test]
fn legacy_table_mapping_without_recordset_deserializes() {
    let mapping: super::super::model::TableMapping = serde_json::from_value(serde_json::json!({
        "sourceTable": "users",
        "targetTable": "users",
        "enabled": true,
        "columnMappings": []
    }))
    .unwrap();
    assert!(mapping.recordset.is_none());
}

// ---- F4c-3：共享闭包收口（for_driver / for_family、计数装配与解析）----

/// 最小驱动夹具：只有身份与方言面（family、引号、占位符）是真行为，
/// 会话方法全部 Unsupported——被测函数不开会话，宿主侧的执行留在租约上。
struct FixtureDriver {
    family: &'static str,
    quote: char,
    typed_placeholders: bool,
    reject_placeholder: Option<&'static str>,
}

fn unsupported<T>() -> Result<T, DriverError> {
    Err(DriverError::Unsupported("unused in test".into()))
}

#[async_trait]
impl DatabaseDriver for FixtureDriver {
    async fn cancel_query(&self, _: &ConnectionHandle) -> Result<(), DriverError> {
        Ok(())
    }
    fn driver_type(&self) -> DatabaseType {
        self.family.into()
    }
    fn quote_char(&self) -> char {
        self.quote
    }
    fn parameter_placeholder(
        &self,
        index: usize,
        data_type: Option<&str>,
    ) -> Result<String, DriverError> {
        if let Some(reason) = self.reject_placeholder {
            return Err(DriverError::Unsupported(reason.into()));
        }
        if self.typed_placeholders {
            Ok(format!("${index}::{}", data_type.unwrap_or("none")))
        } else {
            Ok("?".into())
        }
    }
    async fn connect(&self, _: &ConnectionConfig) -> Result<ConnectionHandle, DriverError> {
        unsupported()
    }
    async fn test_connection(&self, _: &ConnectionConfig) -> Result<ServerInfo, DriverError> {
        unsupported()
    }
    async fn disconnect(&self, _: ConnectionHandle) -> Result<(), DriverError> {
        Ok(())
    }
    async fn get_databases(&self, _: &ConnectionHandle) -> Result<Vec<String>, DriverError> {
        unsupported()
    }
    async fn get_tables(
        &self,
        _: &ConnectionHandle,
        _: &str,
        _: Option<&str>,
    ) -> Result<Vec<TableInfo>, DriverError> {
        unsupported()
    }
    async fn get_table_schema(
        &self,
        _: &ConnectionHandle,
        _: &str,
        _: &str,
        _: Option<&str>,
    ) -> Result<TableSchema, DriverError> {
        unsupported()
    }
    async fn query(&self, _: &ConnectionHandle, _: &str) -> Result<QueryResult, DriverError> {
        unsupported()
    }
    async fn query_multi(
        &self,
        _: &ConnectionHandle,
        _: &str,
        _: Option<u32>,
    ) -> Result<MultiQueryResult, DriverError> {
        unsupported()
    }
    async fn query_with_params(
        &self,
        _: &ConnectionHandle,
        _: &str,
        _: &[Value],
    ) -> Result<QueryResult, DriverError> {
        unsupported()
    }
    async fn execute(&self, _: &ConnectionHandle, _: &str) -> Result<u64, DriverError> {
        unsupported()
    }
}

#[test]
fn for_driver_assembles_typed_placeholders_schema_types_and_driver_quoting() {
    // 与 two_column_tuple_uses_native_row_predicates_and_declared_scan_order
    // 同一断言面：闭包版与驱动版产出逐字相同的 SQL，钉住收口前后的等价性。
    let schema = schema(&["name", "id"]);
    let recordset = tuple_recordset(
        &["name", "id"],
        Some((
            vec![serde_json::json!("東京"), serde_json::json!("-8")],
            true,
        )),
        Some((
            vec![serde_json::json!("東京"), serde_json::json!("2147483647")],
            false,
        )),
    );
    let driver = FixtureDriver {
        family: "postgresql",
        quote: '"',
        typed_placeholders: true,
        reject_placeholder: None,
    };
    let scope = build_source_scope_for_driver(&schema, None, Some(&recordset), &driver).unwrap();
    assert_eq!(
        scope.where_sql.as_deref(),
        Some(
            r#"WHERE ("name", "id") >= ($1::TEXT, $2::INTEGER) AND ("name", "id") < ($3::TEXT, $4::INTEGER)"#
        )
    );
    assert_eq!(
        scope.recordset_sql.as_deref(),
        Some(r#"ORDER BY "name" ASC, "id" ASC"#)
    );
    assert_eq!(scope.count_params.len(), 4);
}

#[test]
fn for_driver_forwards_filter_column_types_into_placeholders() {
    let schema = schema(&["id"]);
    let filter = SourceFilter::new(
        vec![
            FilterCondition {
                column: "name".into(),
                operator: FilterOperator::Eq,
                value: Value::String("active".into()),
                connector: None,
            },
            FilterCondition {
                column: "id".into(),
                operator: FilterOperator::Gt,
                value: Value::Integer(2),
                connector: None,
            },
        ],
        FilterLogic::And,
    )
    .unwrap();
    let driver = FixtureDriver {
        family: "postgresql",
        quote: '"',
        typed_placeholders: true,
        reject_placeholder: None,
    };
    let scope = build_source_scope_for_driver(&schema, Some(&filter), None, &driver).unwrap();
    // 列类型从 schema 现查（name=TEXT、id=INTEGER），占位符经驱动方言转发。
    assert_eq!(
        scope.where_sql.as_deref(),
        Some(r#"WHERE ("name" = $1::TEXT) AND ("id" > $2::INTEGER)"#)
    );
    assert!(matches!(
        scope.params.as_slice(),
        [Value::String(name), Value::Integer(2)] if name == "active"
    ));
}

#[test]
fn tuple_range_family_comes_from_the_caller_not_the_driver_self_report() {
    let schema = schema(&["name", "id"]);
    // 文本分量两端相等（排序规则门放行），整数分量拉开区间。
    let recordset = tuple_recordset(
        &["name", "id"],
        Some((vec![serde_json::json!("a"), serde_json::json!(1)], true)),
        Some((vec![serde_json::json!("a"), serde_json::json!(9)], true)),
    );
    // 驱动自报 fixture：不在 tuple 排序白名单里，for_driver 必须拒绝。
    let driver = FixtureDriver {
        family: "fixture",
        quote: '"',
        typed_placeholders: false,
        reject_placeholder: None,
    };
    let error = build_source_scope_for_driver(&schema, None, Some(&recordset), &driver)
        .expect_err("fixture family cannot guarantee tuple ordering");
    assert_eq!(
        error.to_string(),
        "source driver 'fixture' cannot guarantee matching composite tuple predicate and scan ordering"
    );
    // for_family 保住调用方来源（Job handler 用端点配置类型）：同一驱动、
    // 显式 postgresql family → 放行。
    let scope =
        build_source_scope_for_family(&schema, None, Some(&recordset), &driver, "postgresql")
            .unwrap();
    assert!(scope.where_sql.is_some());
}

#[test]
fn placeholder_refusal_maps_to_unsupported_with_the_driver_text() {
    let schema = schema(&["id"]);
    let recordset = rs(Some("id"));
    let driver = FixtureDriver {
        family: "postgresql",
        quote: '"',
        typed_placeholders: false,
        reject_placeholder: Some("driver refuses typed placeholders"),
    };
    let error = build_source_scope_for_driver(&schema, None, Some(&recordset), &driver)
        .expect_err("placeholder refusal must surface");
    // DriverError::Unsupported 的 Display 带 "Unsupported: " 前缀，闭包原样
    // 转发（error.to_string()），收口后不变。
    assert!(
        matches!(error, TransferError::Unsupported(ref message) if message == "Unsupported: driver refuses typed placeholders")
    );
    assert_eq!(
        error.to_string(),
        "Unsupported: driver refuses typed placeholders"
    );
}

fn count_endpoint() -> Endpoint {
    Endpoint {
        db_session_id: "session-1".into(),
        database: "appdb".into(),
        schema: Some("  ".into()),
    }
}

#[test]
fn count_scoped_rows_sql_qualifies_and_appends_the_where_tail() {
    let mut endpoint = count_endpoint();
    let driver = FixtureDriver {
        family: "postgresql",
        quote: '"',
        typed_placeholders: false,
        reject_placeholder: None,
    };
    // 空白 schema 被归一化掉：PG 系限定名只带表名。
    let scope = SourceScope {
        where_sql: None,
        recordset_sql: None,
        params: Vec::new(),
        count_params: Vec::new(),
    };
    assert_eq!(
        count_scoped_rows_sql(&driver, &endpoint, "users", &scope),
        r#"SELECT COUNT(*) FROM "users""#
    );
    // WHERE 尾巴原样接上；参数顺序由 scope.count_params 承诺。
    let scoped = SourceScope {
        where_sql: Some(r#"WHERE "id" > $1"#.into()),
        recordset_sql: None,
        params: vec![Value::Integer(2)],
        count_params: vec![Value::Integer(2)],
    };
    assert_eq!(
        count_scoped_rows_sql(&driver, &endpoint, "users", &scoped),
        r#"SELECT COUNT(*) FROM "users" WHERE "id" > $1"#
    );
    // 有 schema 走 schema.table；MySQL 系走 database.table（schema 被忽略）。
    endpoint.schema = Some("public".into());
    assert_eq!(
        count_scoped_rows_sql(&driver, &endpoint, "users", &scope),
        r#"SELECT COUNT(*) FROM "public"."users""#
    );
    let mysql = FixtureDriver {
        family: "mysql",
        quote: '`',
        typed_placeholders: false,
        reject_placeholder: None,
    };
    assert_eq!(
        count_scoped_rows_sql(&mysql, &endpoint, "users", &scope),
        "SELECT COUNT(*) FROM `appdb`.`users`"
    );
}

#[test]
fn parse_scoped_row_count_rejects_shapes_and_clamps_to_the_limit() {
    // 无行 / 空行 / 空单元：单一拒绝文本。
    assert_eq!(
        parse_scoped_row_count(None, None).unwrap_err().to_string(),
        "source count query returned no count"
    );
    // 负数与不可解析字符串是两种不同的拒绝。
    assert_eq!(
        parse_scoped_row_count(Some(&Value::Integer(-1)), None)
            .unwrap_err()
            .to_string(),
        "source count was negative"
    );
    assert_eq!(
        parse_scoped_row_count(Some(&Value::String("x".into())), None)
            .unwrap_err()
            .to_string(),
        "source count was not an unsigned integer"
    );
    assert_eq!(
        parse_scoped_row_count(Some(&Value::Bool(true)), None)
            .unwrap_err()
            .to_string(),
        "source count query returned an unsupported value"
    );
    // 整数 / 字符串两种载体都能取数；限幅取小。
    assert_eq!(
        parse_scoped_row_count(Some(&Value::Integer(7)), None).unwrap(),
        7
    );
    assert_eq!(
        parse_scoped_row_count(Some(&Value::String("42".into())), None).unwrap(),
        42
    );
    assert_eq!(
        parse_scoped_row_count(Some(&Value::Integer(100)), Some(10)).unwrap(),
        10
    );
    assert_eq!(
        parse_scoped_row_count(Some(&Value::Integer(3)), Some(10)).unwrap(),
        3
    );
}

/// Reproduces the same covered row set used by review count and transfer scan,
/// against actual SQLite rather than a mock that returns a fixed row list.
#[tokio::test]
async fn transfer_disjunction_is_grouped_before_recordset_bounds() {
    use datazen_driver_sqlite::SqliteDriver;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("or-range.sqlite");
    std::fs::File::create(&path).unwrap();
    let config: ConnectionConfig = serde_json::from_value(serde_json::json!({
        "id":"transfer-or-range-fixture","name":"transfer OR range fixture",
        "databaseType":"sqlite","database":path,
    }))
    .unwrap();
    let driver = SqliteDriver::new();
    let handle = driver.connect(&config).await.unwrap();
    driver
        .execute(
            &handle,
            "CREATE TABLE fixture (id INTEGER PRIMARY KEY, note TEXT)",
        )
        .await
        .unwrap();
    driver
        .execute(
            &handle,
            "INSERT INTO fixture VALUES (1,'a'),(2,'b'),(3,'a'),(4,'b'),(5,'neither')",
        )
        .await
        .unwrap();
    let schema = driver
        .get_table_schema(&handle, "fixture", "main", None)
        .await
        .unwrap();
    let filter = SourceFilter(serde_json::json!({
        "filters":[
            {"column":"note","operator":"eq","value":"a"},
            {"column":"note","operator":"eq","value":"b"}
        ],
        "logic":"or"
    }));
    let recordset: TransferRecordset = serde_json::from_value(serde_json::json!({
        "orderBy":"id",
        "start":{"value":2,"inclusive":true},
        "end":{"value":4,"inclusive":false}
    }))
    .unwrap();
    let scope =
        build_source_scope_for_driver(&schema, Some(&filter), Some(&recordset), &driver).unwrap();
    let mut scan = "SELECT id FROM fixture".to_owned();
    scope.append_to(&mut scan);
    let rows = driver
        .query_with_params(&handle, &scan, &scope.params)
        .await
        .unwrap()
        .rows;
    let endpoint = Endpoint {
        db_session_id: "fixture".into(),
        database: "main".into(),
        schema: None,
    };
    let count_sql = count_scoped_rows_sql(&driver, &endpoint, "fixture", &scope);
    let count_rows = driver
        .query_with_params(&handle, &count_sql, &scope.count_params)
        .await
        .unwrap()
        .rows;
    let count = parse_scoped_row_count(count_rows[0][0].as_ref(), None).unwrap();
    assert_eq!(
        (rows, count),
        (
            vec![vec![Some(Value::Integer(2))], vec![Some(Value::Integer(3))]],
            2
        ),
        "review and scan must both honor all range bounds; generated scan {scan}"
    );
    // Confirm the unchanged paths, using the same database and exact bind
    // values rather than only asserting a string-shaped SQL preview.
    let and = SourceFilter(serde_json::json!({
        "filters":[
            {"column":"note","operator":"eq","value":"a"},
            {"column":"id","operator":"gte","value":2}
        ],
        "logic":"and"
    }));
    let single = SourceFilter(serde_json::json!({
        "filters":[{"column":"note","operator":"eq","value":"b"}],
        "logic":"or"
    }));
    let empty = SourceFilter(serde_json::json!({"filters":[]}));
    for (filter, bounds, expected) in [
        (Some(&filter), None, vec![1, 2, 3, 4]),
        (Some(&and), Some(&recordset), vec![3]),
        (Some(&single), Some(&recordset), vec![2]),
        (Some(&empty), Some(&recordset), vec![2, 3]),
        (None, None, vec![1, 2, 3, 4, 5]),
    ] {
        let scope = build_source_scope_for_driver(&schema, filter, bounds, &driver).unwrap();
        let mut query = "SELECT id FROM fixture".to_owned();
        scope.append_to(&mut query);
        if bounds.is_none() {
            query.push_str(" ORDER BY id");
        }
        let rows = driver
            .query_with_params(&handle, &query, &scope.params)
            .await
            .unwrap()
            .rows;
        assert_eq!(
            rows,
            expected
                .into_iter()
                .map(|id| vec![Some(Value::Integer(id))])
                .collect::<Vec<_>>()
        );
    }

    // Run the actual one-way Transfer engine, using a different disposable
    // SQLite file as its target. Neither a mocked driver nor manual INSERTs
    // stand in for the production copy path.
    use crate::migration::data_transfer::{
        execute_transfer_data, inspect_tables, TableMapping, TransferJob, TransferMode,
        ValueFormatter, WriteMode,
    };
    use std::collections::HashMap;

    let target_path = dir.path().join("or-range-target.sqlite");
    std::fs::File::create(&target_path).unwrap();
    let mut target_config = config.clone();
    target_config.id = "transfer-or-range-target-fixture".into();
    target_config.database = Some(target_path.to_str().unwrap().into());
    let target_handle = driver.connect(&target_config).await.unwrap();
    driver
        .execute(
            &target_handle,
            "CREATE TABLE fixture (id INTEGER PRIMARY KEY, note TEXT)",
        )
        .await
        .unwrap();
    let target_schema = driver
        .get_table_schema(&target_handle, "fixture", "main", None)
        .await
        .unwrap();
    let mut mapping = TableMapping::auto("fixture");
    mapping.source_filter = Some(filter);
    mapping.recordset = Some(recordset);
    let job = TransferJob {
        source: endpoint,
        target: Some(Endpoint {
            db_session_id: "fixture-target".into(),
            database: "main".into(),
            schema: None,
        }),
        sql_file_target: None,
        mode: TransferMode::Data,
        write_mode: WriteMode::Insert,
        tables: vec![mapping],
        options: Default::default(),
    };
    let source_tables = driver.get_tables(&handle, "main", None).await.unwrap();
    let target_tables = driver
        .get_tables(&target_handle, "main", None)
        .await
        .unwrap();
    let source_schemas = HashMap::from([("fixture".into(), schema)]);
    let target_schemas = HashMap::from([("fixture".into(), target_schema)]);
    let inspected = inspect_tables(
        &source_tables,
        &target_tables,
        &job.tables,
        &source_schemas,
        &target_schemas,
        job.mode,
        &HashMap::from([("fixture".into(), count)]),
    );
    let result = execute_transfer_data(
        &driver,
        &handle,
        &driver,
        &target_handle,
        &job,
        &inspected,
        &source_schemas,
        &ValueFormatter::SameFamily,
        None,
        false,
        None,
        None,
    )
    .await
    .unwrap();
    assert_eq!(result.rows_inserted, 2);
    assert!(!result.partial && !result.cancelled);
    assert_eq!(
        driver
            .query(&target_handle, "SELECT id, note FROM fixture ORDER BY id")
            .await
            .unwrap()
            .rows,
        vec![
            vec![Some(Value::Integer(2)), Some(Value::String("b".into()))],
            vec![Some(Value::Integer(3)), Some(Value::String("a".into()))],
        ]
    );
    driver.disconnect(target_handle).await.unwrap();
    assert_eq!(
        driver
            .query(&handle, "SELECT id FROM fixture")
            .await
            .unwrap()
            .rows
            .len(),
        5
    );
    driver.disconnect(handle).await.unwrap();
}
