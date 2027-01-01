use super::*;
use crate::migration::data_sync::changeset::TableChangeSet;
use crate::migration::data_sync::model::{ConflictPolicy, RowChange, SyncOptions};
use std::collections::HashMap;
use std::sync::Arc;

// ---- keyed read (F4c-1, 自宿主 select.rs 原样迁入) ----

// `parameterized_writes` is what makes the mock render a placeholder at
// all; the sigil itself comes from the driver (`?n` here, `$n` on
// postgres), so what these tests pin down is the *index order*, which is
// the part `select_by_key_sql` owns.
fn keyed_postgres() -> std::sync::Arc<datazen_driver_api::mock_driver::MockDriver> {
    datazen_driver_api::mock_driver::MockDriver::new(
        "postgresql",
        datazen_driver_api::mock_driver::MockDriverOptions {
            parameterized_writes: true,
            ..Default::default()
        },
    )
}

// The keyed read only needs the dialect rules, so the test hands it the
// same legacy adapter the host hands it.
fn keyed_dialect(
    driver: &Arc<datazen_driver_api::mock_driver::MockDriver>,
) -> datazen_driver_api::LegacySqlDialect<'_, datazen_driver_api::mock_driver::MockDriver> {
    datazen_driver_api::LegacySqlDialect::new(driver.as_ref())
}

fn keyed_columns() -> Vec<String> {
    ["id", "name"].map(String::from).to_vec()
}

fn keyed_types() -> HashMap<String, String> {
    [("id".to_string(), "int4".to_string())]
        .into_iter()
        .collect()
}

#[test]
fn a_keyed_read_binds_the_reviewed_key() {
    let driver = keyed_postgres();
    let dialect = keyed_dialect(&driver);
    let sql = select_by_key_sql(
        &dialect,
        &'"',
        "app",
        None,
        "users",
        &keyed_columns(),
        &["id".to_string()],
        &keyed_types(),
    )
    .expect("a relation with a primary key must produce a keyed read");
    assert_eq!(
        sql, r#"SELECT "id", "name" FROM "app"."users" WHERE "id" = ?1 ORDER BY "id""#,
        "the predicate must bind the reviewed key and never widen to a scan"
    );
}

#[test]
fn a_composite_key_binds_placeholder_indexes_in_key_order() {
    let driver = keyed_postgres();
    let dialect = keyed_dialect(&driver);
    let sql = select_by_key_sql(
        &dialect,
        &'"',
        "app",
        Some("public"),
        "users",
        &keyed_columns(),
        &["id".to_string(), "name".to_string()],
        &keyed_types(),
    )
    .expect("a composite key must produce a keyed read");
    assert_eq!(
        sql, r#"SELECT "id", "name" FROM "app"."public"."users" WHERE "id" = ?1 AND "name" = ?2 ORDER BY "id", "name""#,
        "the executor binds key values positionally, so placeholder indexes must follow key order"
    );
}

#[test]
fn a_relation_without_a_primary_key_is_refused_instead_of_scanned() {
    let driver = keyed_postgres();
    let dialect = keyed_dialect(&driver);
    let error = select_by_key_sql(
        &dialect,
        &'"',
        "app",
        None,
        "users",
        &keyed_columns(),
        &[],
        &keyed_types(),
    )
    .expect_err("no key means no reviewed row can be re-read; a full-table SELECT must never be returned");
    assert!(
        error.to_string().contains("no primary key"),
        "the refusal must name the missing key, got: {error}"
    );
}

fn q(name: &str) -> String {
    quote_ident_sql(name, '"')
}

fn opts() -> SyncOptions {
    let mut o = SyncOptions::default();
    o.delete = true;
    o
}

fn pg_ph(idx: usize, _: Option<&str>) -> String {
    postgres_placeholder(idx)
}

fn my_ph(idx: usize, _: Option<&str>) -> String {
    mysql_placeholder(idx)
}

#[test]
fn insert_update_delete_parameterized_and_preview() {
    let options = opts();
    let insert = RowChange::insert(
        vec![Value::Integer(1)],
        vec![Some(Value::Integer(1)), Some(Value::String("a".into()))],
        &options,
    );
    let update = RowChange::update(
        vec![Value::Integer(2)],
        vec![Some(Value::Integer(2)), Some(Value::String("b".into()))],
        vec![Some(Value::Integer(2)), Some(Value::String("old".into()))],
        vec!["name".into()],
        &options,
    );
    let mut delete = RowChange::delete(
        vec![Value::Integer(3)],
        vec![Some(Value::Integer(3)), Some(Value::String("c".into()))],
        &options,
    );
    delete.selected = true;
    let table = TableChangeSet {
        source_table: "users".into(),
        target_table: "clients".into(),
        changes: vec![insert, update, delete],
    };
    let stmts = generate_table_sql(
        &table,
        None,
        &["id".into()],
        &["id".into(), "name".into()],
        &[],
        q,
        pg_ph,
    )
    .unwrap();
    assert_eq!(stmts.len(), 3);
    assert_eq!(
        stmts[0].sql,
        r#"INSERT INTO "clients" ("id", "name") VALUES ($1, $2)"#
    );
    assert!(stmts[0].preview_sql.contains("'a'"));
    assert_eq!(
        stmts[1].sql,
        r#"UPDATE "clients" SET "name" = $1 WHERE "id" = $2 AND ("name" = $3 OR ("name" IS NULL AND $4 IS NULL))"#
    );
    assert_eq!(stmts[1].parameters.len(), 4);
    assert_eq!(
        stmts[2].sql,
        r#"DELETE FROM "clients" WHERE "id" = $1 AND ("name" = $2 OR ("name" IS NULL AND $3 IS NULL))"#
    );
    assert_eq!(stmts[2].parameters.len(), 3);
    assert_eq!(
        stmts[2].preview_sql,
        r#"DELETE FROM "clients" WHERE "id" = 3 AND ("name" = 'c' OR ("name" IS NULL AND 'c' IS NULL))"#
    );
}

#[test]
fn mysql_placeholders_and_backticks() {
    let options = SyncOptions::default();
    let insert = RowChange::insert(
        vec![Value::Integer(1)],
        vec![Some(Value::Integer(1))],
        &options,
    );
    let table = TableChangeSet {
        source_table: "t".into(),
        target_table: "t".into(),
        changes: vec![insert],
    };
    let stmts = generate_table_sql(
        &table,
        None,
        &["id".into()],
        &["id".into()],
        &[],
        |n| quote_ident_sql(n, '`'),
        my_ph,
    )
    .unwrap();
    assert_eq!(stmts[0].sql, "INSERT INTO `t` (`id`) VALUES (?)");
}

#[test]
fn rejects_unchanged_and_bad_arity() {
    let same = RowChange::unchanged(
        vec![Value::Integer(1)],
        vec![Some(Value::Integer(1))],
        vec![Some(Value::Integer(1))],
    );
    let table = TableChangeSet {
        source_table: "t".into(),
        target_table: "t".into(),
        changes: vec![same],
    };
    assert!(
        generate_table_sql(&table, None, &["id".into()], &["id".into()], &[], q, my_ph)
            .is_err()
    );
    assert!(generate_table_sql(&table, None, &[], &["id".into()], &[], q, my_ph).is_err());
}

#[test]
fn mysql_catalog_qualified_target_table() {
    let options = SyncOptions::default();
    let insert = RowChange::insert(
        vec![Value::Integer(1)],
        vec![Some(Value::Integer(1)), Some(Value::String("a".into()))],
        &options,
    );
    let table = TableChangeSet {
        source_table: "users".into(),
        target_table: "clients".into(),
        changes: vec![insert],
    };
    let stmts = generate_table_sql(
        &table,
        Some("mydb"),
        &["id".into()],
        &["id".into(), "name".into()],
        &[],
        |n| quote_ident_sql(n, '`'),
        my_ph,
    )
    .unwrap();
    assert_eq!(
        stmts[0].sql,
        "INSERT INTO `mydb`.`clients` (`id`, `name`) VALUES (?, ?)"
    );
}

#[test]
fn qualified_target_generator_uses_driver_relation_and_parameter_placeholders() {
    let options = SyncOptions::default();
    let insert = RowChange::insert(
        vec![Value::Integer(7)],
        vec![Some(Value::Integer(7)), Some(Value::String("Ada".into()))],
        &options,
    );
    let table = TableChangeSet {
        source_table: "users".into(),
        target_table: "users".into(),
        changes: vec![insert],
    };
    let statements = generate_table_sql_with_qualified_table_and_policy(
        &table,
        "[archive].[sales].[users]",
        &["id".into()],
        &["id".into(), "name".into()],
        &["int".into(), "nvarchar(32)".into()],
        |name| quote_ident_sql(name, '['),
        |index, _| Ok(format!("@P{index}")),
        ConflictPolicy::Abort,
        |_, value, _| Ok(format_literal(value)),
    )
    .unwrap();
    assert_eq!(
        statements[0].sql,
        "INSERT INTO [archive].[sales].[users] ([id], [name]) VALUES (@P1, @P2)"
    );
    assert_eq!(statements[0].parameters.len(), 2);
}

#[test]
fn qualify_relation_sql_mysql_uses_database() {
    assert_eq!(
        qualify_relation_sql("mysql", Some("mydb"), None, "users", '`'),
        "`mydb`.`users`"
    );
}

#[test]
fn qualify_relation_sql_postgres_uses_schema() {
    assert_eq!(
        qualify_relation_sql("postgresql", Some("ignored"), Some("public"), "users", '"'),
        r#""public"."users""#
    );
}

#[test]
fn schema_qualified_target_table() {
    let options = SyncOptions::default();
    let insert = RowChange::insert(
        vec![Value::Integer(1)],
        vec![Some(Value::Integer(1)), Some(Value::String("a".into()))],
        &options,
    );
    let table = TableChangeSet {
        source_table: "users".into(),
        target_table: "clients".into(),
        changes: vec![insert],
    };
    let stmts = generate_table_sql(
        &table,
        Some("public"),
        &["id".into()],
        &["id".into(), "name".into()],
        &[],
        q,
        pg_ph,
    )
    .unwrap();
    assert_eq!(
        stmts[0].sql,
        r#"INSERT INTO "public"."clients" ("id", "name") VALUES ($1, $2)"#
    );
}

#[test]
fn null_pk_uses_is_null() {
    let mut options = SyncOptions::default();
    options.delete = true;
    let mut del = RowChange::delete(vec![Value::Null], vec![None], &options);
    del.selected = true;
    let table = TableChangeSet {
        source_table: "t".into(),
        target_table: "t".into(),
        changes: vec![del],
    };
    let stmts = generate_table_sql(&table, None, &["id".into()], &["id".into()], &[], q, pg_ph)
        .unwrap();
    assert_eq!(stmts[0].sql, r#"DELETE FROM "t" WHERE "id" IS NULL"#);
    assert!(stmts[0].parameters.is_empty());
}

#[test]
fn update_expected_target_is_null_safe_and_bound() {
    let options = SyncOptions::default();
    let update = RowChange::update(
        vec![Value::Integer(1)],
        vec![Some(Value::Integer(1)), Some(Value::String("new".into()))],
        vec![Some(Value::Integer(1)), None],
        vec!["name".into()],
        &options,
    );
    let table = TableChangeSet {
        source_table: "t".into(),
        target_table: "t".into(),
        changes: vec![update],
    };
    let stmts = generate_table_sql(
        &table,
        None,
        &["id".into()],
        &["id".into(), "name".into()],
        &[],
        q,
        pg_ph,
    )
    .unwrap();
    assert_eq!(
        stmts[0].sql,
        r#"UPDATE "t" SET "name" = $1 WHERE "id" = $2 AND ("name" = $3 OR ("name" IS NULL AND $4 IS NULL))"#
    );
    assert!(matches!(stmts[0].parameters[2], Value::Null));
    assert!(matches!(stmts[0].parameters[3], Value::Null));
    assert!(stmts[0].preview_sql.contains("'NULL'") == false);
    assert!(stmts[0].preview_sql.contains("NULL IS NULL"));
}

#[test]
fn skip_keeps_expected_predicates_but_force_removes_them() {
    let options = SyncOptions::default();
    let update = RowChange::update(
        vec![Value::Integer(1)],
        vec![Some(Value::Integer(1)), Some(Value::String("new".into()))],
        vec![Some(Value::Integer(1)), Some(Value::String("old".into()))],
        vec!["name".into()],
        &options,
    );
    let table = TableChangeSet {
        source_table: "t".into(),
        target_table: "t".into(),
        changes: vec![update],
    };
    let skip = generate_table_sql_with_preview_formatter_and_policy(
        &table,
        None,
        &["id".into()],
        &["id".into(), "name".into()],
        &[],
        q,
        pg_ph,
        ConflictPolicy::Skip,
        |_, value, _| Ok(format_literal(value)),
    )
    .unwrap();
    assert!(skip[0].sql.contains("\"name\" = $3"));
    assert_eq!(skip[0].parameters.len(), 4);

    let force = generate_table_sql_with_preview_formatter_and_policy(
        &table,
        None,
        &["id".into()],
        &["id".into(), "name".into()],
        &[],
        q,
        pg_ph,
        ConflictPolicy::Force,
        |_, value, _| Ok(format_literal(value)),
    )
    .unwrap();
    assert_eq!(
        force[0].sql,
        r#"UPDATE "t" SET "name" = $1 WHERE "id" = $2"#
    );
    assert_eq!(force[0].parameters.len(), 2);
    assert!(!force[0].preview_sql.contains("\"name\" = 'old'"));
}

#[test]
fn update_and_delete_reject_missing_or_mismatched_expected_target() {
    let options = SyncOptions::default();
    let mut update = RowChange::update(
        vec![Value::Integer(1)],
        vec![Some(Value::Integer(1)), Some(Value::String("new".into()))],
        vec![Some(Value::Integer(1))],
        vec!["name".into()],
        &options,
    );
    update.target_row = None;
    let table = TableChangeSet {
        source_table: "t".into(),
        target_table: "t".into(),
        changes: vec![update],
    };
    assert!(generate_table_sql(
        &table,
        None,
        &["id".into()],
        &["id".into(), "name".into()],
        &[],
        q,
        pg_ph,
    )
    .is_err());
}

#[test]
fn postgres_typed_placeholders_for_uuid_and_timestamptz() {
    let options = SyncOptions::default();
    let insert = RowChange::insert(
        vec![Value::Integer(1)],
        vec![
            Some(Value::Integer(1)),
            Some(Value::String("550e8400-e29b-41d4-a716-446655440000".into())),
            Some(Value::Timestamp("2024-01-15 10:30:00+00".into())),
        ],
        &options,
    );
    let table = TableChangeSet {
        source_table: "events".into(),
        target_table: "events".into(),
        changes: vec![insert],
    };
    let col_types = vec![
        "integer".into(),
        "uuid".into(),
        "timestamp with time zone".into(),
    ];
    let stmts = generate_table_sql(
        &table,
        None,
        &["id".into()],
        &["id".into(), "uid".into(), "created_at".into()],
        &col_types,
        q,
        postgres_typed_placeholder,
    )
    .unwrap();
    assert_eq!(
        stmts[0].sql,
        r#"INSERT INTO "events" ("id", "uid", "created_at") VALUES ($1, $2::uuid, $3::timestamptz)"#
    );
    assert!(stmts[0].preview_sql.contains("::uuid"));
    assert!(stmts[0].preview_sql.contains("::timestamptz"));
}

#[test]
fn postgres_typed_placeholder_casts_numeric_text_values() {
    assert_eq!(
        postgres_typed_placeholder(1, Some("numeric(10,2)")),
        "$1::numeric"
    );
    assert_eq!(
        postgres_typed_placeholder(2, Some("decimal")),
        "$2::numeric"
    );
}

#[test]
fn format_literal_covers_value_kinds() {
    assert_eq!(format_literal(&None), "NULL");
    assert_eq!(format_literal(&Some(Value::Bool(true))), "TRUE");
    assert_eq!(format_literal(&Some(Value::Bool(false))), "FALSE");
    assert_eq!(format_literal(&Some(Value::Float(1.5))), "1.5");
    assert_eq!(
        format_literal(&Some(Value::String("o'reilly".into()))),
        "'o''reilly'"
    );
    assert!(format_literal(&Some(Value::Bytes(vec![0, 255, 254])))
        .contains("__DATAZEN_BINARY_LITERAL_REQUIRED__"));
    assert!(format_literal(&Some(Value::Timestamp("t".into()))).contains("'t'"));
    assert!(format_literal(&Some(Value::Json(serde_json::json!({"a":1})))).contains('{'));
    assert_eq!(quote_ident_sql("na\"me", '"'), r#""na""me""#);
    assert_eq!(quote_ident_sql("na]me", '['), "[na]]me]");
}
#[test]
fn test_tester_binary_preview_never_replaces_bytes_with_unicode() {
    let bytes = vec![0, 255, 254];
    let table = TableChangeSet {
        source_table: "source".into(),
        target_table: "target".into(),
        changes: vec![RowChange::insert(
            vec![Value::Integer(1)],
            vec![Some(Value::Integer(1)), Some(Value::Bytes(bytes.clone()))],
            &opts(),
        )],
    };
    let statements = generate_table_sql(
        &table,
        None,
        &["id".into()],
        &["id".into(), "payload".into()],
        &["INT".into(), "BINARY".into()],
        |name| format!("\"{name}\""),
        |_, _| "?".into(),
    )
    .unwrap();
    assert!(matches!(&statements[0].parameters[1], Value::Bytes(actual) if actual == &bytes));
    assert!(
        !statements[0].preview_sql.contains('�'),
        "binary SQL preview is lossy: {:?}",
        statements[0].preview_sql
    );
}
