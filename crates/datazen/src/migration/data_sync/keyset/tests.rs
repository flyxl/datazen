use super::*;
use crate::migration::data_sync::{mysql_placeholder, postgres_placeholder};

fn mysql_ph(index: usize) -> Result<String, DataSyncError> {
    Ok(mysql_placeholder(index))
}

fn postgres_ph(index: usize) -> Result<String, DataSyncError> {
    Ok(postgres_placeholder(index))
}

fn cols() -> Vec<String> {
    vec!["id".into(), "name".into(), "age".into()]
}

fn pk1() -> Vec<String> {
    vec!["id".into()]
}

fn pk2() -> Vec<String> {
    vec!["tenant".into(), "region".into()]
}

#[test]
fn mysql_first_page_single_pk() {
    let (sql, params) = build_keyset_select_sql(
        "users",
        None,
        None,
        "mysql",
        &cols(),
        &pk1(),
        None,
        100,
        '`',
        mysql_ph,
    )
    .unwrap();
    assert!(params.is_empty());
    assert_eq!(
        sql,
        "SELECT `id`, `name`, `age` FROM `users` ORDER BY `id` ASC LIMIT 100"
    );
}

#[test]
fn mysql_catalog_qualified_table() {
    let (sql, params) = build_keyset_select_sql(
        "users",
        Some("mydb"),
        None,
        "mysql",
        &cols(),
        &pk1(),
        None,
        100,
        '`',
        mysql_ph,
    )
    .unwrap();
    assert!(params.is_empty());
    assert_eq!(
        sql,
        "SELECT `id`, `name`, `age` FROM `mydb`.`users` ORDER BY `id` ASC LIMIT 100"
    );
}

#[test]
fn mysql_next_page_single_pk() {
    let (sql, params) = build_keyset_select_sql(
        "users",
        None,
        None,
        "mysql",
        &cols(),
        &pk1(),
        Some(&[Value::Integer(42)]),
        50,
        '`',
        mysql_ph,
    )
    .unwrap();
    assert_eq!(params.len(), 1);
    assert!(matches!(params[0], Value::Integer(42)));
    assert_eq!(
        sql,
        "SELECT `id`, `name`, `age` FROM `users` WHERE (`id` > ?) ORDER BY `id` ASC LIMIT 50"
    );
}

#[test]
fn mysql_next_page_composite_pk() {
    let cols = vec!["tenant".into(), "region".into(), "n".into()];
    let (sql, params) = build_keyset_select_sql(
        "shards",
        None,
        None,
        "mysql",
        &cols,
        &pk2(),
        Some(&[Value::Integer(1), Value::String("east".into())]),
        10,
        '`',
        mysql_ph,
    )
    .unwrap();
    assert_eq!(params.len(), 3);
    assert!(matches!(params[0], Value::Integer(1)));
    assert!(matches!(params[1], Value::Integer(1)));
    assert!(matches!(params[2], Value::String(ref s) if s == "east"));
    assert_eq!(
        sql,
        "SELECT `tenant`, `region`, `n` FROM `shards` WHERE ((`tenant` > ?) OR (`tenant` = ? AND `region` > ?)) \
             ORDER BY `tenant` ASC, `region` ASC LIMIT 10"
    );
}

#[test]
fn postgres_first_page_single_pk() {
    let (sql, params) = build_keyset_select_sql(
        "users",
        None,
        None,
        "postgresql",
        &cols(),
        &pk1(),
        None,
        25,
        '"',
        postgres_ph,
    )
    .unwrap();
    assert!(params.is_empty());
    assert_eq!(
        sql,
        "SELECT \"id\", \"name\", \"age\" FROM \"users\" ORDER BY \"id\" ASC LIMIT 25"
    );
}

#[test]
fn postgres_next_page_composite_pk() {
    let cols = vec!["tenant".into(), "region".into(), "n".into()];
    let (sql, params) = build_keyset_select_sql(
        "shards",
        None,
        None,
        "postgresql",
        &cols,
        &pk2(),
        Some(&[Value::Integer(2), Value::String("west".into())]),
        5,
        '"',
        postgres_ph,
    )
    .unwrap();
    assert_eq!(params.len(), 3);
    assert!(matches!(params[0], Value::Integer(2)));
    assert!(matches!(params[1], Value::Integer(2)));
    assert!(matches!(params[2], Value::String(ref s) if s == "west"));
    assert_eq!(
        sql,
        "SELECT \"tenant\", \"region\", \"n\" FROM \"shards\" \
             WHERE ((\"tenant\" > $1) OR (\"tenant\" = $2 AND \"region\" > $3)) \
             ORDER BY \"tenant\" ASC, \"region\" ASC LIMIT 5"
    );
}

#[test]
fn parameterized_filter_is_appended_after_seek_parameters() {
    let (sql, params) = build_keyset_select_sql_with_order_and_filter(
        "users",
        None,
        None,
        "postgresql",
        &cols(),
        &pk1(),
        &["\"id\"".into()],
        Some(&[Value::Integer(9)]),
        10,
        '"',
        postgres_ph,
        Some(("WHERE (\"name\" = $2)", &[Value::String("active".into())])),
    )
    .unwrap();
    assert!(matches!(
        params.as_slice(),
        [Value::Integer(9), Value::String(value)] if value == "active"
    ));
    assert_eq!(
        sql,
        "SELECT \"id\", \"name\", \"age\" FROM \"users\" WHERE (\"id\" > $1) AND ((\"name\" = $2)) ORDER BY \"id\" ASC LIMIT 10"
    );
}

#[test]
fn tuple_filter_and_seek_share_driver_order_and_placeholder_sequence() {
    let columns = vec!["tenant".into(), "id".into(), "value".into()];
    let keys = vec!["tenant".into(), "id".into()];
    let order = vec![r#""tenant" COLLATE "C""#.into(), r#""id""#.into()];
    let filter_params = [Value::String("1".into()), Value::String("5".into())];
    let (sql, params) = build_keyset_select_sql_with_order_and_filter(
        "events",
        None,
        Some("public"),
        "postgresql",
        &columns,
        &keys,
        &order,
        Some(&[Value::String("0".into()), Value::Integer(9)]),
        25,
        '"',
        postgres_ph,
        Some((
            r#"WHERE ("tenant" COLLATE "C", "id") >= ($4::text, $5::integer)"#,
            &filter_params,
        )),
    )
    .unwrap();
    assert!(matches!(
        params.as_slice(),
        [
            Value::String(seek_tenant),
            Value::String(seek_tenant_equal),
            Value::Integer(seek_id),
            Value::String(filter_tenant),
            Value::String(filter_id),
        ] if seek_tenant == "0" && seek_tenant_equal == "0" && *seek_id == 9 && filter_tenant == "1" && filter_id == "5"
    ));
    assert_eq!(
        sql,
        r#"SELECT "tenant", "id", "value" FROM "public"."events" WHERE (("tenant" COLLATE "C" > $1) OR ("tenant" COLLATE "C" = $2 AND "id" > $3)) AND (("tenant" COLLATE "C", "id") >= ($4::text, $5::integer)) ORDER BY "tenant" COLLATE "C" ASC, "id" ASC LIMIT 25"#
    );
}

#[test]
fn driver_pagination_clause_is_rendered_after_ordering() {
    let (sql, params) = build_keyset_select_sql_with_order_filter_and_pagination(
        "users",
        None,
        Some("dbo"),
        "sqlserver",
        &cols(),
        &pk1(),
        &["[id]".into()],
        Some(&[Value::Integer(9)]),
        "OFFSET 0 ROWS FETCH NEXT 25 ROWS ONLY",
        '[',
        |index| Ok(format!("@p{index}")),
        None,
    )
    .unwrap();
    assert!(matches!(params.as_slice(), [Value::Integer(9)]));
    assert_eq!(
        sql,
        "SELECT [id], [name], [age] FROM [dbo].[users] WHERE ([id] > @p1) ORDER BY [id] ASC OFFSET 0 ROWS FETCH NEXT 25 ROWS ONLY"
    );
}

#[test]
fn sqlserver_composite_keyset_uses_lexicographic_seek_and_driver_pagination() {
    let columns = vec!["tenant".into(), "sequence".into(), "value".into()];
    let keys = vec!["tenant".into(), "sequence".into()];
    let (sql, params) = build_keyset_select_sql_with_order_filter_and_pagination(
        "events",
        Some("archive"),
        Some("dbo"),
        "sqlserver",
        &columns,
        &keys,
        &["[tenant]".into(), "[sequence]".into()],
        Some(&[Value::Integer(3), Value::Integer(12)]),
        "OFFSET 0 ROWS FETCH NEXT 25 ROWS ONLY",
        '[',
        |index| Ok(format!("@P{index}")),
        None,
    )
    .unwrap();
    assert!(matches!(
        params.as_slice(),
        [Value::Integer(3), Value::Integer(3), Value::Integer(12)]
    ));
    assert_eq!(
        sql,
        "SELECT [tenant], [sequence], [value] FROM [archive].[dbo].[events] WHERE (([tenant] > @P1) OR ([tenant] = @P2 AND [sequence] > @P3)) ORDER BY [tenant] ASC, [sequence] ASC OFFSET 0 ROWS FETCH NEXT 25 ROWS ONLY"
    );
}

#[test]
fn keyset_placeholder_error_is_returned_before_query_execution() {
    let error = build_keyset_select_sql(
        "events",
        None,
        Some("dbo"),
        "sqlserver",
        &cols(),
        &pk1(),
        Some(&[Value::Integer(1)]),
        10,
        '[',
        |_| Err(DataSyncError::validation("parameter limit exceeded")),
    )
    .expect_err("unsupported placeholder must not degrade to another dialect");
    assert!(error.to_string().contains("parameter limit exceeded"));
}

#[test]
fn rejects_empty_pk() {
    let err = build_keyset_select_sql(
        "t",
        None,
        None,
        "postgresql",
        &cols(),
        &[],
        None,
        1,
        '"',
        postgres_ph,
    )
    .unwrap_err();
    assert!(err.to_string().contains("primary key"));
}

#[test]
fn rejects_mismatched_after_key() {
    let err = build_keyset_select_sql(
        "t",
        None,
        None,
        "postgresql",
        &cols(),
        &pk2(),
        Some(&[Value::Integer(1)]),
        1,
        '"',
        postgres_ph,
    )
    .unwrap_err();
    assert!(err.to_string().contains("after_key length"));
}

#[test]
fn postgres_schema_qualified_table() {
    let (sql, params) = build_keyset_select_sql(
        "users",
        None,
        Some("public"),
        "postgresql",
        &cols(),
        &pk1(),
        None,
        10,
        '"',
        postgres_ph,
    )
    .unwrap();
    assert!(params.is_empty());
    assert_eq!(
        sql,
        "SELECT \"id\", \"name\", \"age\" FROM \"public\".\"users\" ORDER BY \"id\" ASC LIMIT 10"
    );
}

#[test]
fn driver_order_expression_is_used_for_seek_and_order() {
    let (sql, params) = build_keyset_select_sql_with_order(
        "users",
        None,
        None,
        "postgresql",
        &cols(),
        &pk1(),
        &[r#""id" COLLATE "C""#.into()],
        Some(&[Value::String("a".into())]),
        10,
        '"',
        postgres_ph,
    )
    .unwrap();
    assert_eq!(params.len(), 1);
    assert!(sql.contains(r#"WHERE ("id" COLLATE "C" > $1)"#));
    assert!(sql.contains(r#"ORDER BY "id" COLLATE "C" ASC"#));
}

#[test]
fn typed_seek_callback_uses_the_exact_repeated_composite_key_ordinals() {
    let keys = vec!["tenant".into(), "amount".into(), "event_at".into()];
    let expressions = keys
        .iter()
        .map(|column| format!("\"{column}\""))
        .collect::<Vec<_>>();
    let key = vec![
        Value::Integer(1),
        Value::String("1.000001".into()),
        Value::Timestamp("2026-01-01T00:00:00Z".into()),
    ];
    let calls = std::cell::RefCell::new(Vec::new());
    let (sql, params) = build_keyset_select_sql_with_typed_seek(
        "fixture",
        None,
        Some("public"),
        "postgresql",
        &keys,
        &keys,
        &expressions,
        Some(&key),
        "LIMIT 5",
        '"',
        |index, column_index| {
            calls.borrow_mut().push((index, column_index));
            Ok(format!("${index}"))
        },
        Some(("WHERE \"tenant\" >= $7", &[Value::Integer(1)])),
    )
    .unwrap();
    assert_eq!(
        *calls.borrow(),
        [(1, 0), (2, 0), (3, 1), (4, 0), (5, 1), (6, 2)]
    );
    assert_eq!(
        params,
        [
            key[0].clone(),
            key[0].clone(),
            key[1].clone(),
            key[0].clone(),
            key[1].clone(),
            key[2].clone(),
            Value::Integer(1)
        ]
    );
    assert_eq!(
        (sql, params),
        build_keyset_select_sql_with_order_filter_and_pagination(
            "fixture",
            None,
            Some("public"),
            "postgresql",
            &keys,
            &keys,
            &expressions,
            Some(&key),
            "LIMIT 5",
            '"',
            |index| Ok(format!("${index}")),
            Some(("WHERE \"tenant\" >= $7", &[Value::Integer(1)])),
        )
        .unwrap()
    );
}
