use super::*;
use crate::migration::data_transfer::recordset::SourceScope;
use crate::migration::data_transfer::resume::fingerprint::{
    build_page_for_context, build_snapshot_offset_page, last_cursor, validate_page,
};
use crate::migration::data_transfer::resume::resumable_primary_key;
use datazen_driver_api::sql_identifiers::quote_ident_sql;
use datazen_driver_api::{LegacySqlDialect, SqlDialect};

pub(super) fn required(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("live fixture field {name} is missing"))
}

pub(super) fn config(prefix: &str, driver: &str, role: &str) -> ConnectionConfig {
    let host = required(&format!("{prefix}HOST"));
    assert_eq!(host, "127.0.0.1");
    let database = required(&format!("{prefix}DATABASE"));
    if driver == "mysql" {
        assert!(database.starts_with("dz_fixture_mysql_"));
    } else {
        assert_eq!(database, "datazen_e2e");
    }
    serde_json::from_value(serde_json::json!({
        "id":format!("snapshot-cursor-{role}-{}",uuid::Uuid::new_v4()),
        "name":"Disposable transfer snapshot cursor",
        "databaseType":driver,
        "host":host,
        "port":required(&format!("{prefix}PORT")).parse::<u16>().unwrap(),
        "database":database,
        "username":required(&format!("{prefix}USER")),
        "password":required(&format!("{prefix}PASSWORD")),
        "sslMode":"disable",
        "connectionTimeout":5,
        "maxPoolSize":1
    }))
    .unwrap()
}

fn row(seq: i64, label: &str) -> Vec<Option<Value>> {
    vec![
        Some(Value::Integer(7)),
        Some(Value::Integer(seq)),
        Some(Value::String(label.into())),
    ]
}

async fn prove_same_current_snapshot(
    driver: Arc<dyn DatabaseDriver>,
    prefix: &str,
    identity_sql: &str,
    schema_name: Option<&str>,
    marker: String,
) {
    let kind = driver.driver_type();
    let source_config = config(prefix, &kind, "source");
    let writer_config = config(prefix, &kind, "writer");
    let database = source_config.database.as_deref().unwrap();
    let source = driver
        .connect(&source_config)
        .await
        .expect("real private source");
    let writer = driver
        .connect(&writer_config)
        .await
        .expect("independent real writer");
    assert_ne!(source.id, writer.id);
    let marker_rows = driver
        .query(&source, "SELECT marker FROM rune_e2e_fixture")
        .await
        .unwrap()
        .rows;
    assert_eq!(marker_rows, vec![vec![Some(Value::String(marker))]]);
    let table = format!("dz_transfer_snapshot_{}", uuid::Uuid::new_v4().simple());
    let quote = driver.quote_char();
    let table_ref = quote_ident_sql(&table, quote);
    let ddl = if kind == "mysql" {
        " ENGINE=InnoDB"
    } else {
        ""
    };
    driver.execute(&writer, &format!(
        "CREATE TABLE {table_ref} (tenant INT NOT NULL, seq INT NOT NULL, label VARCHAR(32) NOT NULL, PRIMARY KEY(tenant,seq)){ddl}"
    )).await.unwrap();
    driver
        .execute(
            &writer,
            &format!(
        "INSERT INTO {table_ref} VALUES (7,1,'old1'),(7,2,'old2'),(7,3,'old3'),(8,1,'decoy')"
    ),
        )
        .await
        .unwrap();

    let schema = driver
        .get_table_schema(&source, &table, database, schema_name)
        .await
        .expect("real physical schema and ordered primary key");
    assert_eq!(
        schema.table_options.supports_consistent_snapshot,
        Some(true)
    );
    let keys = resumable_primary_key(&schema, None, &kind).unwrap();
    assert_eq!(keys, vec!["tenant".to_owned(), "seq".to_owned()]);
    assert!(driver.supports_offset());
    let projection = vec!["tenant".to_owned(), "seq".to_owned(), "label".to_owned()];
    let select_from = format!(
        "SELECT {} FROM {table_ref}",
        projection
            .iter()
            .map(|name| quote_ident_sql(name, quote))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let tenant_type = &schema
        .columns
        .iter()
        .find(|c| c.name == "tenant")
        .unwrap()
        .data_type;
    let filter_placeholder = LegacySqlDialect::new(driver.as_ref())
        .parameter_placeholder(1, Some(tenant_type))
        .unwrap();
    let scope = SourceScope {
        where_sql: Some(format!(
            "{} = {filter_placeholder}",
            quote_ident_sql("tenant", quote)
        )),
        recordset_sql: None,
        params: vec![Value::Integer(7)],
        count_params: vec![Value::Integer(7)],
    };
    let first_sql = build_page_for_context(
        driver.as_ref(),
        &select_from,
        &scope,
        &keys,
        None,
        2,
        quote,
        &schema,
    )
    .unwrap();
    let offset_sql =
        build_snapshot_offset_page(driver.as_ref(), &select_from, &scope, &keys, 1, 1, quote)
            .unwrap();

    let snapshot = driver
        .begin_read_snapshot(&source)
        .await
        .expect("real stable source snapshot");
    let identity = driver.query(&source, identity_sql).await.unwrap().rows;
    let writer_identity = driver.query(&writer, identity_sql).await.unwrap().rows;
    assert!(!identity.is_empty());
    assert_ne!(
        identity, writer_identity,
        "actual independent physical writer"
    );
    let first = driver
        .query_with_params(&source, &first_sql.0, &first_sql.1)
        .await
        .unwrap();
    validate_page(&first, &projection, 2).unwrap();
    assert_eq!(first.rows, vec![row(1, "old1"), row(2, "old2")]);
    let cursor = last_cursor(&first.rows, &[0, 1]).unwrap();
    assert_eq!(cursor, vec![Value::Integer(7), Value::Integer(2)]);
    let next_sql = build_page_for_context(
        driver.as_ref(),
        &select_from,
        &scope,
        &keys,
        Some(&cursor),
        2,
        quote,
        &schema,
    )
    .unwrap();

    let tx = driver.begin_transaction(&writer).await.unwrap();
    for sql in [
        format!("DELETE FROM {table_ref} WHERE tenant=7 AND seq=1"),
        format!("UPDATE {table_ref} SET label='new2' WHERE tenant=7 AND seq=2"),
        format!("UPDATE {table_ref} SET label='new3' WHERE tenant=7 AND seq=3"),
        format!("INSERT INTO {table_ref} VALUES(7,0,'new0')"),
    ] {
        assert_eq!(driver.execute(&writer, &sql).await.unwrap(), 1);
    }
    driver
        .commit(tx)
        .await
        .expect("independent writer really committed");
    let writer_result = driver
        .query_with_params(&writer, &offset_sql.0, &offset_sql.1)
        .await
        .unwrap();
    validate_page(&writer_result, &projection, 1).unwrap();
    assert_eq!(writer_result.rows, vec![row(2, "new2")]);

    let offset = driver
        .query_with_params(&source, &offset_sql.0, &offset_sql.1)
        .await
        .unwrap();
    validate_page(&offset, &projection, 1).unwrap();
    assert_eq!(offset.rows, vec![row(2, "old2")]);
    assert_eq!(last_cursor(&offset.rows, &[0, 1]).unwrap(), cursor);
    let rest = driver
        .query_with_params(&source, &next_sql.0, &next_sql.1)
        .await
        .unwrap();
    validate_page(&rest, &projection, 2).unwrap();
    assert_eq!(rest.rows, vec![row(3, "old3")]);
    assert_eq!(
        driver.query(&source, identity_sql).await.unwrap().rows,
        identity
    );
    driver
        .commit(snapshot)
        .await
        .expect("confirm source snapshot closed");

    let fresh = driver.begin_read_snapshot(&source).await.unwrap();
    let new_first = driver
        .query_with_params(&source, &first_sql.0, &first_sql.1)
        .await
        .unwrap();
    assert_eq!(new_first.rows, vec![row(0, "new0"), row(2, "new2")]);
    let new_offset = driver
        .query_with_params(&source, &offset_sql.0, &offset_sql.1)
        .await
        .unwrap();
    assert_eq!(new_offset.rows, vec![row(2, "new2")]);
    let new_rest = driver
        .query_with_params(&source, &next_sql.0, &next_sql.1)
        .await
        .unwrap();
    assert_eq!(new_rest.rows, vec![row(3, "new3")]);
    driver.commit(fresh).await.unwrap();
    let decoy = driver
        .query(
            &writer,
            &format!("SELECT label FROM {table_ref} WHERE tenant=8"),
        )
        .await
        .unwrap();
    assert_eq!(decoy.rows, vec![vec![Some(Value::String("decoy".into()))]]);
    driver
        .execute(&writer, &format!("DROP TABLE {table_ref}"))
        .await
        .unwrap();
    driver.disconnect(source).await.unwrap();
    driver.disconnect(writer).await.unwrap();
}

#[tokio::test]
#[ignore = "requires a fresh marked loopback PostgreSQL fixture; never use a user database"]
async fn postgres_real_bound_keyset_and_filtered_offset_share_current_snapshot() {
    prove_same_current_snapshot(
        Arc::new(datazen_driver_postgres::PostgresDriver::new()),
        "TEST_PG_",
        "SELECT pg_backend_pid()",
        Some("public"),
        "datazen-rune-disposable".into(),
    )
    .await;
}

#[tokio::test]
#[ignore = "requires a fresh marked loopback Oracle MySQL fixture; never use a user database"]
async fn mysql_real_bound_keyset_and_filtered_offset_share_current_snapshot() {
    let marker = required("DATAZEN_MYSQL_E2E_MARKER");
    prove_same_current_snapshot(
        Arc::new(datazen_driver_mysql::MysqlDriver::new(false)),
        "TEST_MYSQL_",
        "SELECT CONNECTION_ID()",
        None,
        marker,
    )
    .await;
}

pub(super) mod live_fixture;
mod direct_checkpoint;
