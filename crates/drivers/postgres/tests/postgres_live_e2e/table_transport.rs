//! Establish the real PostgreSQL baseline before opting table browsing into
//! typed transport. JSON artifacts are observations, not an oracle for type.

use super::{string, Fixture};
use datazen_driver_api::{DatabaseDriver, DriverError, SqlTarget, TableSchema, Value};
use datazen_driver_postgres::PostgresDriver;
use serde_json::json;
use sqlx::{Row, ValueRef};

#[tokio::test]
async fn table_transport_baseline_keeps_database_types_and_reveals_wire_ambiguity() {
    let mut fixture = Fixture::open().await;
    let database = fixture.config.database.clone().expect("fixture database");
    let tag = uuid::Uuid::new_v4().simple().to_string();
    let schema = format!("Dot.Tables_{tag}");
    let decoy = format!("dot_decoy_{tag}");
    let table = "transport_probe";
    let qualified = format!("\"{schema}\".{table}");
    sqlx::raw_sql(&format!(
        r#"CREATE SCHEMA "{schema}"; CREATE SCHEMA "{decoy}";
        CREATE TABLE {qualified} (
            label text NOT NULL, json_array jsonb, bytes bytea, json_string jsonb,
            json_null jsonb, sql_null text, undecodable_ints integer[],
            exact_amount numeric, big_integer bigint, nonfinite double precision,
            empty_text text
        );
        INSERT INTO {qualified} VALUES (
            'intended namespace', '[65,67]', decode('4143', 'hex'), '"literal"',
            'null', NULL, ARRAY[1,2], '1234567890123456789012.1200',
            9223372036854775807, 'Infinity', ''
        );
        CREATE TABLE "{decoy}".{table} (label text);
        INSERT INTO "{decoy}".{table} VALUES ('wrong namespace'), ('wrong count');"#,
    ))
    .execute(&mut fixture.oracle)
    .await
    .expect("seed exact and colliding relations on the disposable fixture");

    let expected = sqlx::query(&format!(
        "SELECT sql_null, undecodable_ints, exact_amount::text, big_integer::text FROM {qualified}",
    ))
    .fetch_one(&mut fixture.oracle)
    .await
    .expect("independent PostgreSQL type and precision oracle");
    assert!(expected.try_get_raw("sql_null").unwrap().is_null());
    assert!(!expected.try_get_raw("undecodable_ints").unwrap().is_null());
    let exact: String = expected.get("exact_amount");
    let large: String = expected.get("big_integer");

    let driver = PostgresDriver::new();
    let handle = driver
        .connect(&fixture.config)
        .await
        .expect("connect fixture");
    let target = SqlTarget::new(Some(&database), Some(&schema));
    let schema_result = driver
        .get_table_schema(&handle, table, &database, Some(&schema))
        .await
        .expect("typed schema");
    let schema_command = driver
        .execute_command(
            &handle,
            "get_table_schema",
            json!({"table": table, "database": database, "schema": schema}),
        )
        .await
        .expect("legacy schema command");
    let legacy_schema: TableSchema =
        serde_json::from_value(schema_command.data["schema"].clone()).unwrap();
    assert_eq!(legacy_schema, schema_result);
    assert_eq!(schema_result.columns.len(), 11);

    let sql = format!("SELECT COUNT(*) FROM {table};\nSELECT * FROM {table}");
    let batch = driver
        .query_multi_at(&handle, &sql, None, target)
        .await
        .expect("typed target batch");
    assert_eq!(batch.results.len(), 2);
    assert_eq!(batch.results[0].rows, [vec![Some(Value::Integer(1))]]);
    assert_eq!(batch.results[1].rows.len(), 1);
    let cells = &batch.results[1].rows[0];
    assert_eq!(
        cells,
        &vec![
            string("intended namespace"),
            Some(Value::Json(json!([65, 67]))),
            Some(Value::Bytes(vec![65, 67])),
            Some(Value::Json(json!("literal"))),
            Some(Value::Json(json!(null))),
            None,
            None,
            string(exact),
            string(large),
            Some(Value::Float(f64::INFINITY)),
            string(""),
        ]
    );

    let inline = driver
        .inline_table_query()
        .expect("PostgreSQL native table capability");
    let direct = inline
        .query_table_at(&handle, &sql, target)
        .await
        .expect("in-process target batch");
    assert_eq!(direct.results[0].rows, batch.results[0].rows);
    assert_eq!(direct.results[1].columns, batch.results[1].columns);
    let mut expected_inline = cells.clone();
    expected_inline[5] = Some(Value::Null);
    expected_inline[9] = None;
    assert_eq!(direct.results[1].rows, [expected_inline]);

    let wire = driver
        .execute_command(
            &handle,
            "query",
            json!({"sql": sql, "database": database, "schema": schema}),
        )
        .await
        .expect("legacy target batch");
    let wire_cells = &wire.data["results"][1]["rows"][0];
    assert_eq!(wire.data["results"][0]["rows"], json!([[1]]));
    assert_eq!(
        wire_cells[1], wire_cells[2],
        "wire conflates JSON array and BYTEA"
    );
    assert_eq!(
        wire_cells[4], wire_cells[5],
        "wire conflates JSON null and SQL NULL"
    );
    assert_eq!(wire_cells[5], wire_cells[9], "wire hides a non-finite REAL");
    // The native artifact decoder's compound-value fallback uses this same
    // untagged DTO. Neither source can be recovered from the wire array.
    let read_back: Vec<Option<Value>> = serde_json::from_value(wire_cells.clone()).unwrap();
    assert_eq!(read_back[1], Some(Value::Bytes(vec![65, 67])));
    assert_eq!(read_back[2], Some(Value::Bytes(vec![65, 67])));
    assert_eq!(read_back[3], string("literal"));
    assert_eq!(read_back[7], cells[7]);
    assert_eq!(read_back[8], cells[8]);

    let missing = format!("missing_{tag}");
    let typed_error = driver
        .query_multi_at(
            &handle,
            &sql,
            None,
            SqlTarget::new(Some(&database), Some(&missing)),
        )
        .await
        .expect_err("missing schema must never read the colliding table");
    let legacy_error = driver
        .execute_command(
            &handle,
            "query",
            json!({"sql": sql, "database": database, "schema": missing}),
        )
        .await
        .expect_err("legacy query must refuse the same target");
    assert!(matches!(typed_error, DriverError::QueryFailed(_)));
    assert_eq!(typed_error.to_string(), legacy_error.to_string());
    let inline_error = inline
        .query_table_at(
            &handle,
            &sql,
            SqlTarget::new(Some(&database), Some(&missing)),
        )
        .await
        .expect_err("inline query must refuse the same target");
    assert_eq!(inline_error.to_string(), legacy_error.to_string());
    driver.disconnect(handle).await.unwrap();

    let fixed = driver
        .connect_fixed_session(&fixture.config)
        .await
        .expect("retained PostgreSQL session");
    driver
        .execute(&fixed, "CREATE TEMP TABLE transport_fixed (id integer)")
        .await
        .expect("create relation visible only in that fixed session");
    let fixed_schema = driver
        .execute_command(
            &fixed,
            "get_table_schema",
            json!({"relationSql": "pg_temp.transport_fixed", "database": database}),
        )
        .await
        .expect("fixed session keeps the original catalog command");
    assert_eq!(
        fixed_schema.data["resolvedTarget"]["table"],
        "transport_fixed"
    );
    assert_eq!(fixed_schema.data["resolvedTarget"]["sessionScoped"], true);
    driver.disconnect(fixed).await.unwrap();

    sqlx::raw_sql(&format!(
        "DROP SCHEMA \"{schema}\" CASCADE; DROP SCHEMA \"{decoy}\" CASCADE;",
    ))
    .execute(&mut fixture.oracle)
    .await
    .expect("remove disposable fixture relations");
}
