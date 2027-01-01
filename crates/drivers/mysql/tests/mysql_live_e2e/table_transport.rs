use super::Fixture;
use datazen_driver_api::{DatabaseDriver, SqlTarget, Value};
use datazen_driver_mysql::MysqlDriver;
use serde_json::json;

#[tokio::test]
async fn mysql_legacy_table_transport_preserves_dynamic_command_result() {
    check_transport(false).await;
}

#[tokio::test]
async fn mysql_typed_table_transport_preserves_scope_and_protocol_values() {
    check_transport(true).await;
}

async fn check_transport(typed: bool) {
    let mut f = Fixture::open().await;
    let other = std::env::var("TEST_MYSQL_DATABASE_B").expect("fixture second database");
    assert!(other.starts_with("dz_fixture_mysql_") && f.database != other);
    let table = format!("dz_typed_transport_{}", uuid::Uuid::new_v4().simple());
    sqlx::raw_sql(&format!(
        "SET SESSION sql_mode='ALLOW_INVALID_DATES';
         CREATE TABLE {table}(id INT PRIMARY KEY);
         INSERT INTO {table} VALUES (99);
         CREATE TABLE {other}.{table}(
            id INT PRIMARY KEY, doc JSON, body BLOB, json_null JSON, sql_null JSON,
            day DATE, stamp DATETIME(6), amount DECIMAL(55,15), signed_id BIGINT,
            unsigned_id BIGINT UNSIGNED, duration TIME(6));
         INSERT INTO {other}.{table} VALUES
            (1,CAST('[65,67]' AS JSON),X'4143',CAST('null' AS JSON),NULL,
             '0000-00-00','0000-00-00 00:00:00',
             123456789012345678901234567890.001234567890123,-9223372036854775808,
             18446744073709551615,'-27:12:13.123456'),
            (2,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL);"
    ))
    .execute(&mut f.oracle)
    .await
    .expect("two real catalogs with different rows and identical table names");

    type ExactRow = (String, String, String, String, String, String, String);
    let exact: ExactRow = sqlx::query_as(&format!(
        "SELECT CAST(doc AS CHAR), HEX(body), CAST(day AS CHAR), CAST(amount AS CHAR),
                CAST(signed_id AS CHAR), CAST(unsigned_id AS CHAR), CAST(duration AS CHAR)
         FROM {other}.{table} WHERE id = 1"
    ))
    .fetch_one(&mut f.oracle)
    .await
    .expect("independent column value oracle");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&exact.0).unwrap(),
        json!([65, 67])
    );
    assert_eq!(exact.1, "4143");
    assert_eq!(exact.2, "0000-00-00");

    let driver = MysqlDriver::new(false);
    assert!(MysqlDriver::new(true).inline_table_query().is_none());
    let target = SqlTarget::new(Some(&other), None);
    let sql = format!("SELECT * FROM {table} ORDER BY id;");
    for fixed in [false, true] {
        let handle = if fixed {
            driver.connect_fixed_session(&f.cfg).await.unwrap()
        } else {
            driver.connect(&f.cfg).await.unwrap()
        };
        let before = driver
            .query(&handle, "SELECT CONNECTION_ID(), DATABASE()")
            .await
            .unwrap();
        let before_scope = before.rows.first().expect("original checkout");
        assert_eq!(before_scope[1], Some(Value::String(f.database.clone())));

        let legacy = driver
            .execute_command(&handle, "query", json!({"sql": sql, "database": other}))
            .await
            .expect("targeted dynamic command");
        let rows = legacy.data["results"][0]["rows"].as_array().unwrap();
        assert_eq!(
            rows[0],
            json!([
                1,
                [65, 67],
                [65, 67],
                null,
                null,
                exact.2,
                "0000-00-00 00:00:00",
                exact.3,
                exact.4,
                exact.5,
                exact.6
            ]),
        );
        assert_eq!(
            rows[1],
            json!([2, null, null, null, null, null, null, null, null, null, null])
        );

        let schema = driver
            .get_table_schema(&handle, &table, &other, None)
            .await
            .unwrap();
        let command = driver
            .execute_command(
                &handle,
                "get_table_schema",
                json!({"table": table, "database": other}),
            )
            .await
            .expect("unchanged schema command");
        assert_eq!(command.data["schema"], json!(schema));
        if fixed {
            assert!(command.data["resolvedTarget"].is_object());
        }

        if typed {
            let direct = driver
                .inline_table_query()
                .expect("genuine MySQL capability")
                .query_table_at(&handle, &sql, target)
                .await
                .expect("typed reads use the same database and checkout");
            let row = &direct.results[0].rows[0];
            assert_eq!(row[0], Some(Value::Integer(1)));
            assert_eq!(row[1], Some(Value::Json(json!([65, 67]))));
            assert_eq!(row[2], Some(Value::Bytes(vec![65, 67])));
            assert_eq!(row[3], Some(Value::Json(serde_json::Value::Null)));
            assert_eq!(row[4], Some(Value::Null));
            assert_eq!(row[5], Some(Value::String(exact.2.clone())));
            assert_eq!(row[6], Some(Value::String("0000-00-00 00:00:00".into())));
            assert_eq!(row[7], Some(Value::String(exact.3.clone())));
            assert_eq!(row[8], Some(Value::String(exact.4.clone())));
            assert_eq!(row[9], Some(Value::String(exact.5.clone())));
            assert_eq!(row[10], Some(Value::String(exact.6.clone())));
            assert_eq!(direct.results[0].rows[1][1..], vec![Some(Value::Null); 10]);
        }

        let after = driver
            .query(&handle, "SELECT CONNECTION_ID(), DATABASE()")
            .await
            .unwrap();
        assert_eq!(after.rows[0][1], before_scope[1]);
        if fixed {
            assert_eq!(
                &after.rows[0], before_scope,
                "retained backend must not be replaced"
            );
        }
        let home = driver
            .query(&handle, &format!("SELECT id FROM {table}"))
            .await
            .unwrap();
        assert_eq!(home.rows, [vec![Some(Value::Integer(99))]]);
        driver.disconnect(handle).await.unwrap();
    }
}
