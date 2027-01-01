use super::*;

#[test]
fn one_filter_witness_can_build_exact_count_and_seek_without_altering_the_source() {
    let columns = [make_column("id", true), make_column("name", false)];
    let order = resolve_order_spec_multi(&[("id", false)], &[], &["id".to_owned()]);
    let filters = [
        FilterCondition {
            column: "name".into(),
            operator: FilterOperator::Eq,
            value: Value::String("O'Reilly".into()),
            connector: None,
        },
        FilterCondition {
            column: "name".into(),
            operator: FilterOperator::IsNull,
            value: Value::Null,
            connector: Some(FilterConnector::Or),
        },
    ];
    let sql = table_read_sql::paged_select_sql(
        "users",
        &columns,
        Some(&filters),
        &order,
        PagingMode::Keyset,
        Some("\"id\" > 4"),
        &DEFAULT,
        2,
        8,
        None,
        None,
    )
    .expect("borrowed seek plan");
    assert_eq!(
        sql.sql,
        "SELECT \"id\", \"name\" FROM \"users\" WHERE (\"name\" = 'O''Reilly' OR \"name\" IS NULL) AND (\"id\" > 4) ORDER BY \"id\" ASC LIMIT 2 OFFSET 0",
    );
    assert_eq!(
        table_read_sql::count_sql("users", Some(&filters), &DEFAULT, None, None)
            .expect("borrowed count plan"),
        "SELECT COUNT(*) FROM \"users\" WHERE \"name\" = 'O''Reilly' OR \"name\" IS NULL",
    );
    assert_eq!(filters[0].value, Value::String("O'Reilly".into()));
    assert_eq!(filters[1].connector, Some(FilterConnector::Or));
}
