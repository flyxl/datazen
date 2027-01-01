use super::*;
use datazen_driver_api::{filters::FilterOperator, ColumnSchema};

fn schema() -> TableSchema {
    TableSchema {
        table_name: "users".into(),
        columns: vec![
            ColumnSchema {
                name: "id".into(),
                data_type: "INTEGER".into(),
                nullable: false,
                default_value: None,
                comment: None,
                is_primary_key: true,
                is_auto_increment: false,
            },
            ColumnSchema {
                name: "status".into(),
                data_type: "TEXT".into(),
                nullable: false,
                default_value: None,
                comment: None,
                is_primary_key: false,
                is_auto_increment: false,
            },
        ],
        primary_keys: vec!["id".into()],
        indexes: vec![],
        foreign_keys: vec![],
        check_constraints: vec![],
        table_options: Default::default(),
    }
}

fn condition(column: &str, operator: FilterOperator, value: Value) -> FilterCondition {
    FilterCondition {
        column: column.into(),
        operator,
        value,
        connector: None,
    }
}

#[test]
fn builds_parameterized_and_filter_without_interpolating_values() {
    let filter = SourceFilter::new(
        vec![
            condition(
                "status",
                FilterOperator::Eq,
                Value::String("active'".into()),
            ),
            condition("id", FilterOperator::Gt, Value::Integer(2)),
        ],
        FilterLogic::And,
    )
    .unwrap();
    filter.validate(&schema()).unwrap();
    let (where_sql, params) = filter
        .build_where('"', 1, |i, _| Ok(format!("${i}")))
        .unwrap();
    assert_eq!(
        where_sql.as_deref(),
        Some("WHERE (\"status\" = $1) AND (\"id\" > $2)")
    );
    assert_eq!(params.len(), 2);
    assert!(matches!(params[0], Value::String(ref value) if value == "active'"));
}

#[test]
fn rejects_unknown_columns_and_empty_values() {
    let unknown = SourceFilter::new(
        vec![condition("secret", FilterOperator::Eq, Value::Integer(1))],
        FilterLogic::And,
    )
    .unwrap();
    assert!(unknown.validate(&schema()).is_err());
    let empty = SourceFilter::new(
        vec![condition(
            "id",
            FilterOperator::Eq,
            Value::String(String::new()),
        )],
        FilterLogic::And,
    )
    .unwrap();
    assert!(empty.validate(&schema()).is_err());
}

#[test]
fn in_values_are_bounded_and_parameterized() {
    let filter = SourceFilter::new(
        vec![condition(
            "id",
            FilterOperator::In,
            Value::Json(serde_json::json!([1, 2, 3])),
        )],
        FilterLogic::Or,
    )
    .unwrap();
    let (where_sql, params) = filter
        .build_where('`', 3, |i, _| Ok(format!("?{i}")))
        .unwrap();
    assert_eq!(where_sql.as_deref(), Some("WHERE (`id` IN (?3, ?4, ?5))"));
    assert_eq!(params.len(), 3);
}

#[test]
fn accepts_frontend_json_arrays_without_untagged_value_coercion() {
    let filter: SourceFilter = serde_json::from_value(serde_json::json!({
        "filters": [{"column": "id", "operator": "in", "value": [1, 2, 3]}],
        "logic": "and"
    }))
    .unwrap();
    let (_, params) = filter
        .build_where('"', 1, |i, _| Ok(format!("${i}")))
        .unwrap();
    assert!(matches!(
        params.as_slice(),
        [Value::Integer(1), Value::Integer(2), Value::Integer(3)]
    ));
}

#[test]
fn preserves_binary_filter_values_with_an_explicit_marker() {
    let filter = SourceFilter::new(
        vec![condition(
            "status",
            FilterOperator::Eq,
            Value::Bytes(vec![0, 255]),
        )],
        FilterLogic::And,
    )
    .unwrap();
    let (_, params) = filter
        .build_where('"', 1, |i, _| Ok(format!("${i}")))
        .unwrap();
    assert!(matches!(params.as_slice(), [Value::Bytes(value)] if value == &[0, 255]));
}

#[test]
fn passes_source_type_to_placeholder_formatter() {
    let filter = SourceFilter::new(
        vec![condition(
            "id",
            FilterOperator::Gt,
            Value::String("2".into()),
        )],
        FilterLogic::And,
    )
    .unwrap();
    let (sql, params) = filter
        .build_where_typed(
            '"',
            1,
            |column| (column == "id").then_some("integer".into()),
            |index, data_type| Ok(format!("${index}::{}", data_type.unwrap_or("none"))),
        )
        .unwrap();
    assert_eq!(sql.as_deref(), Some("WHERE (\"id\" > $1::integer)"));
    assert!(matches!(params.as_slice(), [Value::String(value)] if value == "2"));
}

#[test]
fn borrowed_payload_matches_owned_json_parse_values_and_errors() {
    for text in [
        r#"{}"#,
        r#"{"filters":[{"column":"id","operator":"eq","value":9007199254740993}],"logic":"or"}"#,
        r#"{"filters":[{"column":"id","operator":"isNull"}]}"#,
        r#"{"filters":[{"column":"id","operator":"in","value":["0001",9007199254740993,null]}]}"#,
        r#"{"filters":[{"column":"payload","operator":"eq","value":{"$binary":"AA=="}}]}"#,
        r#"{"filters":[{"column":"id","operator":"eq","value":18446744073709551615}]}"#,
        r#"{"filters":[{"column":"id","operator":"eq","unknown":true}]}"#,
        r#"{"filters":[{"column":"id","operator":"unknown"}]}"#,
        r#"{"filters":[{"column":false,"operator":"eq"}]}"#,
        r#"{"filters":[null]}"#,
        r#"{"filters":null}"#,
        r#"{"logic":"invalid"}"#,
        r#"{"extra":false}"#,
        r#"null"#,
        r#"[]"#,
            r#"{"filters":[],"recordset":{"limit":10}}"#,
    ] {
        let value: serde_json::Value = serde_json::from_str(text).unwrap();
        let owned = serde_json::from_value::<SourceFilterPayload>(value.clone())
            .map(|payload| serde_json::to_value(payload).unwrap())
            .map_err(|error| error.to_string());
        let borrowed = SourceFilterPayload::deserialize(&value)
            .map(|payload| serde_json::to_value(payload).unwrap())
            .map_err(|error| error.to_string());
        assert_eq!(borrowed, owned, "{text}");
    }
}
