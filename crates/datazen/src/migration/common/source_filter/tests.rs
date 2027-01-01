use super::*;
use crate::migration::{
    data_sync::{DataSyncError, SyncFilterLogic, SyncSourceFilter},
    data_transfer::{FilterLogic, SourceFilter, TransferError},
};
use datazen_driver_api::{ConnectionConfig, DatabaseDriver};
use datazen_driver_sqlite::SqliteDriver;

fn fixture_filter() -> serde_json::Value {
    serde_json::json!({
        "filters": [
            {"column":"id","operator":"in","value":[9007199254740993_i64]},
            {"column":"note","operator":"eq","value":"O'Brien"}
        ],
        "logic": "or"
    })
}

#[test]
fn domains_keep_legacy_payload_shapes_and_reject_unknown_fields() {
    let connector: FilterLogic = SyncFilterLogic::Or;
    let condition = FilterCondition {
        column: "payload".into(),
        operator: FilterOperator::Eq,
        value: Value::Bytes(vec![0, 255]),
        connector: None,
    };
    let expected = serde_json::json!({
        "filters":[{"column":"payload","operator":"eq","value":{
            "$datazenType":"bytes","encoding":"base64","value":"AP8="
        }}],
        "logic":"or"
    });
    assert_eq!(
        SourceFilter::new(vec![condition.clone()], connector)
            .unwrap()
            .0,
        expected
    );
    assert_eq!(
        SyncSourceFilter::new(vec![condition], connector).unwrap().0,
        expected
    );

    let unknown = serde_json::json!({"filters":[{"column":"id","operator":"eq","value":1,"unknown":true}]});
    assert!(SourceFilter(unknown.clone()).is_empty().is_err());
    assert!(SyncSourceFilter(unknown).is_empty().is_err());

    let scoped = serde_json::json!({"recordset":{"limit":3}});
    assert!(SourceFilter(scoped.clone()).is_empty().is_err());
    assert_eq!(SyncSourceFilter(scoped).is_empty(), Ok(false));
}

#[test]
fn domains_keep_parameter_errors_and_unsupported_operator_contracts() {
    let condition = serde_json::json!({
        "filters":[{"column":"id","operator":"contains","value":"abc"}]
    });
    let transfer = SourceFilter(condition.clone())
        .build_where('"', 1, |_, _| panic!("unsupported operator must not bind"))
        .unwrap_err();
    let sync = SyncSourceFilter(condition)
        .build_where('"', 1, |_, _| panic!("unsupported operator must not bind"))
        .unwrap_err();
    assert_eq!(
        transfer.to_string(),
        "source filter does not support the 'contains' operator"
    );
    assert_eq!(
        sync,
        DataSyncError::Validation(
            "sync source filter does not support the 'contains' operator".into()
        )
    );

    let transfer = SourceFilter(fixture_filter())
        .build_where('"', 4, |_, _| {
            Err(TransferError::unsupported("placeholder failed"))
        })
        .unwrap_err();
    assert_eq!(transfer, TransferError::unsupported("placeholder failed"));
    let sync = SyncSourceFilter(fixture_filter())
        .build_where('"', 4, |_, _| {
            Err(DataSyncError::conflict("placeholder failed"))
        })
        .unwrap_err();
    assert_eq!(sync, DataSyncError::conflict("placeholder failed"));
}

#[tokio::test]
async fn both_domains_bind_identical_filter_conditions_against_real_sqlite() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("filter.sqlite");
    std::fs::File::create(&path).unwrap();
    let config: ConnectionConfig = serde_json::from_value(serde_json::json!({
        "id":"shared-filter-fixture","name":"shared filter fixture","databaseType":"sqlite",
        "database": path,
    }))
    .unwrap();
    let driver = SqliteDriver::new();
    let handle = driver.connect(&config).await.unwrap();
    driver
        .execute(
            &handle,
            "CREATE TABLE fixture (id BIGINT PRIMARY KEY NOT NULL, note TEXT)",
        )
        .await
        .unwrap();
    driver
        .execute(
            &handle,
            "INSERT INTO fixture VALUES (9007199254740992,'skip'), (9007199254740993,'selected'), (9007199254740994,'O''Brien')",
        )
        .await
        .unwrap();
    let schema = driver
        .get_table_schema(&handle, "fixture", "main", None)
        .await
        .unwrap();
    let transfer = SourceFilter(fixture_filter());
    let sync = SyncSourceFilter(fixture_filter());
    transfer.validate(&schema).unwrap();
    sync.validate(&schema).unwrap();
    let column_type = |column: &str| {
        schema
            .columns
            .iter()
            .find(|c| c.name == column)
            .map(|c| c.data_type.clone())
    };
    let (transfer_sql, transfer_params) = transfer
        .build_where_typed('"', 1, column_type, |_, _| Ok("?".into()))
        .unwrap();
    let (sync_sql, sync_params) = sync
        .build_where_typed('"', 1, column_type, |_, _| Ok("?".into()))
        .unwrap();
    assert_eq!(transfer_sql, sync_sql);
    assert_eq!(
        transfer_sql.as_deref(),
        Some(r#"WHERE ("id" IN (?)) OR ("note" = ?)"#)
    );
    assert_eq!(transfer_params, sync_params);
    assert_eq!(
        sync_params,
        vec![
            Value::Integer(9_007_199_254_740_993),
            Value::String("O'Brien".into())
        ]
    );

    for (predicate, params) in [(transfer_sql, transfer_params), (sync_sql, sync_params)] {
        let query = format!("SELECT id FROM fixture {} ORDER BY id", predicate.unwrap());
        let rows = driver
            .query_with_params(&handle, &query, &params)
            .await
            .unwrap()
            .rows;
        assert_eq!(
            rows,
            vec![
                vec![Some(Value::Integer(9_007_199_254_740_993))],
                vec![Some(Value::Integer(9_007_199_254_740_994))],
            ],
        );
    }
    assert_eq!(
        driver
            .query(&handle, "SELECT id FROM fixture")
            .await
            .unwrap()
            .rows
            .len(),
        3
    );
    driver.disconnect(handle).await.unwrap();
}

/// Shared filter contract against either real server. All caller-supplied
/// database names must first pass the disposable-fixture guard.
async fn assert_remote_condition_roundtrip(
    driver: &dyn DatabaseDriver,
    handle: &datazen_driver_api::ConnectionHandle,
    database: &str,
    schema_name: Option<&str>,
    relation: &str,
) {
    // The table name is a fixed test identifier, never user input.
    driver
        .execute(
            handle,
            &format!(
                "CREATE TABLE {relation} (id BIGINT PRIMARY KEY NOT NULL, note VARCHAR(64))"
            ),
        )
        .await
        .unwrap();
    driver.execute(handle, &format!(
        "INSERT INTO {relation} VALUES (9007199254740992,'skip'), (9007199254740993,'selected'), (9007199254740994,'O''Brien')"
    )).await.unwrap();
    let schema = driver
        .get_table_schema(handle, "dz_source_filter_fixture", database, schema_name)
        .await
        .unwrap();
    let transfer = SourceFilter(fixture_filter());
    let sync = SyncSourceFilter(fixture_filter());
    transfer.validate(&schema).unwrap();
    sync.validate(&schema).unwrap();
    let column_type = |column: &str| {
        schema
            .columns
            .iter()
            .find(|c| c.name == column)
            .map(|c| c.data_type.clone())
    };
    let (transfer_sql, transfer_params) = transfer
        .build_where_typed(driver.quote_char(), 1, column_type, |index, kind| {
            driver
                .parameter_placeholder(index, kind)
                .map_err(|e| TransferError::unsupported(e.to_string()))
        })
        .unwrap();
    let (sync_sql, sync_params) = sync
        .build_where_typed(driver.quote_char(), 1, column_type, |index, kind| {
            driver
                .parameter_placeholder(index, kind)
                .map_err(|e| DataSyncError::incompatible(e.to_string()))
        })
        .unwrap();
    assert_eq!(transfer_sql, sync_sql);
    assert_eq!(transfer_params, sync_params);
    assert_eq!(
        sync_params,
        vec![
            Value::Integer(9_007_199_254_740_993),
            Value::String("O'Brien".into())
        ]
    );
    for (predicate, params) in [(transfer_sql, transfer_params), (sync_sql, sync_params)] {
        let sql = predicate.unwrap();
        assert!(!sql.contains("O'Brien") && !sql.contains("9007199254740993"));
        let query = format!("SELECT id FROM {relation} {sql} ORDER BY id");
        let rows = driver
            .query_with_params(handle, &query, &params)
            .await
            .unwrap()
            .rows;
        assert_eq!(
            rows,
            vec![
                // Both live server drivers deliberately preserve integers
                // outside JS-safe range as their exact decimal string.
                vec![Some(Value::String("9007199254740993".into()))],
                vec![Some(Value::String("9007199254740994".into()))],
            ],
        );
    }
    assert_eq!(
        driver
            .query(handle, &format!("SELECT id FROM {relation}"))
            .await
            .unwrap()
            .rows
            .len(),
        3
    );
    driver
        .execute(handle, &format!("DROP TABLE {relation}"))
        .await
        .unwrap();
}

fn required(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("disposable fixture requires {name}"))
}

#[tokio::test]
#[ignore = "requires a fresh marker-verified loopback TEST_PG_* fixture"]
async fn both_domains_bind_identical_filter_conditions_against_real_postgres() {
    use datazen_driver_postgres::PostgresDriver;
    let host = required("TEST_PG_HOST");
    let port: u16 = required("TEST_PG_PORT").parse().unwrap();
    let database = required("TEST_PG_DATABASE");
    assert_eq!(host, "127.0.0.1");
    assert_ne!(port, 0);
    assert!(database == "datazen_e2e" || database.starts_with("dz_fixture_"));
    let config: ConnectionConfig = serde_json::from_value(serde_json::json!({
        "id":"shared-pg-filter-fixture", "name":"disposable PostgreSQL filter fixture",
        "databaseType":"postgresql","host":host,"port":port,
        "username":required("TEST_PG_USER"),"password":required("TEST_PG_PASSWORD"),
        "database":database,"schema":"public","sslMode":"disable","connectionTimeout":5,"maxPoolSize":1
    })).unwrap();
    let driver = PostgresDriver::new();
    let handle = driver
        .connect(&config)
        .await
        .unwrap_or_else(|_| panic!("could not open disposable PostgreSQL fixture"));
    let marker = driver
        .query(&handle, "SELECT marker FROM public.rune_e2e_fixture")
        .await
        .unwrap_or_else(|_| panic!("missing disposable PostgreSQL marker"));
    assert_eq!(
        marker.rows,
        vec![vec![Some(Value::String("datazen-rune-disposable".into()))]]
    );
    assert_remote_condition_roundtrip(
        &driver,
        &handle,
        &database,
        Some("public"),
        "public.dz_source_filter_fixture",
    )
    .await;
    driver.disconnect(handle).await.unwrap();
}

#[tokio::test]
#[ignore = "requires a fresh marker-verified loopback TEST_MYSQL_* Oracle MySQL fixture"]
async fn both_domains_bind_identical_filter_conditions_against_real_mysql() {
    use datazen_driver_mysql::MysqlDriver;
    let host = required("TEST_MYSQL_HOST");
    let port: u16 = required("TEST_MYSQL_PORT").parse().unwrap();
    let database = required("TEST_MYSQL_DATABASE");
    assert_eq!(host, "127.0.0.1");
    assert_ne!(port, 0);
    assert!(database.starts_with("dz_fixture_mysql_"));
    let expected_marker = required("DATAZEN_MYSQL_E2E_MARKER");
    let config: ConnectionConfig = serde_json::from_value(serde_json::json!({
        "id":"shared-mysql-filter-fixture", "name":"disposable MySQL filter fixture",
        "databaseType":"mysql","host":host,"port":port,
        "username":required("TEST_MYSQL_USER"),"password":required("TEST_MYSQL_PASSWORD"),
        "database":database,"sslMode":"disable","connectionTimeout":5,"maxPoolSize":1
    }))
    .unwrap();
    let driver = MysqlDriver::new(false);
    let handle = driver
        .connect(&config)
        .await
        .unwrap_or_else(|_| panic!("could not open disposable MySQL fixture"));
    let marker = driver
        .query(
            &handle,
            "SELECT @@version_comment, marker FROM rune_e2e_fixture",
        )
        .await
        .unwrap_or_else(|_| panic!("missing disposable MySQL marker"));
    assert!(
        matches!(marker.rows.as_slice(), [row] if matches!(row.as_slice(), [Some(Value::String(version)), Some(Value::String(marker))] if version.contains("MySQL") && !version.contains("MariaDB") && marker == &expected_marker))
    );
    assert_remote_condition_roundtrip(
        &driver,
        &handle,
        &database,
        None,
        "dz_source_filter_fixture",
    )
    .await;
    driver.disconnect(handle).await.unwrap();
}
