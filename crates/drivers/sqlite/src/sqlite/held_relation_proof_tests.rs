//! Real held-connection evidence for a future relation-source capability.
//! These tests do not advertise Fixed/Confirmed resources or enable writes.
//! In particular, they never route a writable fixture through the physically
//! read-only retained-main admission used by reports.
use super::{read_executor::ReadExecutor, schema, tests::test_config, SqliteDriver};
use datazen_driver_api::{
    schema_metadata::RelationRef,
    schema_objects::{quote_ident, sql_string},
    DatabaseDriver, Value,
};
use sqlx::{sqlite::SqliteConnectOptions, Connection, Row, SqliteConnection};
use std::path::PathBuf;

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn relation(database: &str, name: &str) -> RelationRef {
    RelationRef {
        database: database.to_owned(),
        schema: None,
        name: name.to_owned(),
    }
}

async fn physical(connection: &mut SqliteConnection) -> usize {
    connection
        .lock_handle()
        .await
        .unwrap()
        .as_raw_handle()
        .as_ptr() as usize
}

/// Use built-in PRAGMA syntax (not an interceptable table-valued function),
/// one literal catalog name and one literal relation name, on the held
/// executor. This is a test oracle, not a production origin resolver.
async fn object_kind(executor: &mut ReadExecutor<'_>, source: &RelationRef) -> Option<String> {
    assert!(source.schema.is_none());
    let query = format!(
        "PRAGMA {}.table_list({})",
        quote_ident("sqlite", &source.database),
        sql_string(&source.name),
    );
    let rows = executor.fetch_all(sqlx::query(&query)).await.unwrap();
    if rows.is_empty() {
        return None;
    }
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.try_get::<String, _>("schema").unwrap(), source.database);
    assert_eq!(row.try_get::<String, _>("name").unwrap(), source.name);
    Some(row.try_get("type").unwrap())
}

async fn databases(executor: &mut ReadExecutor<'_>) -> Vec<String> {
    executor
        .fetch_all(sqlx::query("PRAGMA database_list"))
        .await
        .unwrap()
        .iter()
        .map(|row| row.try_get("name").unwrap())
        .collect()
}

async fn actual_rows(
    executor: &mut ReadExecutor<'_>,
    authored_sql: &str,
) -> Vec<Vec<Option<Value>>> {
    let result = SqliteDriver::query_multi_on(executor, authored_sql, None, true)
        .await
        .unwrap();
    assert_eq!(result.results.len(), 1);
    assert_eq!(
        result.results[0]
            .columns
            .iter()
            .map(|column| column.name.as_str())
            .collect::<Vec<_>>(),
        ["id", "payload"]
    );
    result.results.into_iter().next().unwrap().rows
}

fn rows(payload: &str) -> Vec<Vec<Option<Value>>> {
    vec![vec![
        Some(Value::Integer(1)),
        Some(Value::String(payload.to_owned())),
    ]]
}

#[tokio::test]
async fn same_held_sqlite_executor_reads_exact_relation_schema_and_rows_without_claiming_write() {
    let scratch = Scratch(
        std::env::temp_dir().join(format!("datazen-held-relation-{}", uuid::Uuid::new_v4())),
    );
    std::fs::create_dir(&scratch.0).unwrap();
    let main_path = scratch.0.join("main.sqlite");
    let aux_path = scratch.0.join("attached.sqlite");
    // The ordinary driver opens existing files; its SQLite open flags also
    // apply to ATTACH. Seed both disposable database files, not either table.
    for path in [&main_path, &aux_path] {
        SqliteConnection::connect_with(
            &SqliteConnectOptions::new()
                .filename(path)
                .create_if_missing(true),
        )
        .await
        .unwrap()
        .close()
        .await
        .unwrap();
    }
    let driver = SqliteDriver::new();
    let handle = driver
        .connect(&test_config(main_path.to_str().unwrap()))
        .await
        .unwrap();
    let pool = {
        let pools = driver.pools.read().await;
        SqliteDriver::get_pool(&pools, &handle).unwrap().clone()
    };
    let mut held = pool.acquire().await.unwrap();
    let pointer = physical(&mut held).await;
    assert_eq!(pool.num_idle(), 0);
    assert!(
        pool.try_acquire().is_none(),
        "the only physical connection is held"
    );
    for sql in [
        "CREATE TABLE main.customers (id INTEGER PRIMARY KEY, payload TEXT)",
        "INSERT INTO main.customers VALUES (1,'main-original')",
        "CREATE VIEW main.customer_view AS SELECT * FROM main.customers",
        "CREATE TABLE main.without_key (id INTEGER, payload TEXT)",
        "CREATE VIRTUAL TABLE main.search USING fts5(payload)",
        "CREATE TABLE main.pragma_table_list (id INTEGER)",
    ] {
        sqlx::query(sql).execute(&mut *held).await.unwrap();
    }
    let quoted = "main.表\"'); --";
    sqlx::query(&format!(
        "CREATE TABLE main.{} (id INTEGER PRIMARY KEY, payload TEXT)",
        quote_ident("sqlite", quoted)
    ))
    .execute(&mut *held)
    .await
    .unwrap();
    sqlx::query(&format!(
        "INSERT INTO main.{} VALUES (1,'quoted-original')",
        quote_ident("sqlite", quoted)
    ))
    .execute(&mut *held)
    .await
    .unwrap();
    sqlx::query("ATTACH DATABASE ? AS aux")
        .bind(aux_path.to_str().unwrap())
        .execute(&mut *held)
        .await
        .unwrap();
    for sql in [
        "CREATE TABLE aux.customers (id INTEGER PRIMARY KEY, payload TEXT, aux_only TEXT)",
        "INSERT INTO aux.customers(id,payload) VALUES (1,'aux-decoy')",
        "CREATE TEMP TABLE customers (id INTEGER PRIMARY KEY, payload TEXT, temp_only TEXT)",
        "INSERT INTO temp.customers(id,payload) VALUES (1,'temp-decoy')",
    ] {
        sqlx::query(sql).execute(&mut *held).await.unwrap();
    }

    // A separate physical SQLite connection to the identical file cannot see
    // this session's TEMP/ATTACH state. A same path or pool id is not proof.
    {
        let mut independent = SqliteConnection::connect_with(
            &SqliteConnectOptions::new()
                .filename(&main_path)
                .read_only(true),
        )
        .await
        .unwrap();
        assert_ne!(physical(&mut independent).await, pointer);
        let mut executor = ReadExecutor::Retained(&mut independent);
        assert_eq!(
            actual_rows(&mut executor, "SELECT id,payload FROM customers").await,
            rows("main-original")
        );
        assert_eq!(
            object_kind(&mut executor, &relation("temp", "customers")).await,
            None
        );
        independent.close().await.unwrap();
    }

    // All actual schema and statement reads below borrow one physical handle
    // in one snapshot. No pool checkout, reconnect, target rewrite or result
    // mapping probe outside this held connection is involved.
    let mut tx = held.begin().await.unwrap();
    assert_eq!(physical(&mut tx).await, pointer);
    {
        let mut executor = ReadExecutor::Retained(&mut tx);
        let main = relation("main", "customers");
        let temp = relation("temp", "customers");
        let aux = relation("aux", "customers");
        let attached = databases(&mut executor).await;
        assert!(
            attached.contains(&"main".to_owned())
                && attached.contains(&"temp".to_owned())
                && attached.contains(&"aux".to_owned())
        );
        assert_eq!(
            object_kind(&mut executor, &main).await.as_deref(),
            Some("table")
        );
        assert_eq!(
            object_kind(&mut executor, &temp).await.as_deref(),
            Some("table")
        );
        assert_eq!(
            object_kind(&mut executor, &aux).await.as_deref(),
            Some("table")
        );
        assert_eq!(
            object_kind(&mut executor, &relation("main", "customer_view"))
                .await
                .as_deref(),
            Some("view")
        );
        assert_eq!(
            object_kind(&mut executor, &relation("main", "search"))
                .await
                .as_deref(),
            Some("virtual")
        );
        assert_eq!(
            object_kind(&mut executor, &relation("main", "missing")).await,
            None
        );

        let exact = schema::get_table_schema_on(
            &driver,
            &mut executor,
            &main.name,
            &schema::ReadCatalog::resolve(&main.database),
        )
        .await
        .unwrap();
        assert_eq!(exact.effective_primary_keys(), ["id"]);
        assert_eq!(
            exact
                .columns
                .iter()
                .map(|column| column.name.as_str())
                .collect::<Vec<_>>(),
            ["id", "payload"]
        );
        let attached_schema = schema::get_table_schema_on(
            &driver,
            &mut executor,
            &aux.name,
            &schema::ReadCatalog::resolve(&aux.database),
        )
        .await
        .unwrap();
        assert!(attached_schema
            .columns
            .iter()
            .any(|column| column.name == "aux_only"));
        let no_keys = schema::get_table_schema_on(
            &driver,
            &mut executor,
            "without_key",
            &schema::ReadCatalog::resolve("main"),
        )
        .await
        .unwrap();
        assert!(no_keys.effective_primary_keys().is_empty());

        assert_eq!(
            actual_rows(&mut executor, "SELECT id,payload FROM main.customers").await,
            rows("main-original")
        );
        assert_eq!(
            actual_rows(&mut executor, "SELECT id,payload FROM aux.customers").await,
            rows("aux-decoy")
        );
        // Unqualified SQL actually resolves to TEMP, so a main-only metadata
        // proof must refuse to attest it, even though main has the same PK.
        assert_eq!(
            actual_rows(&mut executor, "SELECT id,payload FROM customers").await,
            rows("temp-decoy")
        );
        let unusual = relation("main", quoted);
        assert_eq!(
            object_kind(&mut executor, &unusual).await.as_deref(),
            Some("table")
        );
        let schema = schema::get_table_schema_on(
            &driver,
            &mut executor,
            &unusual.name,
            &schema::ReadCatalog::resolve(&unusual.database),
        )
        .await
        .unwrap();
        assert_eq!(schema.effective_primary_keys(), ["id"]);
        let query = format!(
            "SELECT id,payload FROM main.{}",
            quote_ident("sqlite", &unusual.name)
        );
        assert_eq!(
            actual_rows(&mut executor, &query).await,
            rows("quoted-original")
        );
    }
    assert_eq!(physical(&mut tx).await, pointer);
    tx.rollback().await.unwrap();

    // A real context change on the very same physical handle is observable;
    // a future lease cannot keep using the prior attached-relation evidence.
    sqlx::query("DETACH DATABASE aux")
        .execute(&mut *held)
        .await
        .unwrap();
    {
        let mut executor = ReadExecutor::Retained(&mut held);
        assert!(!databases(&mut executor).await.contains(&"aux".to_owned()));
        assert_eq!(
            actual_rows(&mut executor, "SELECT id,payload FROM main.customers").await,
            rows("main-original")
        );
    }
    assert_eq!(physical(&mut held).await, pointer);
    drop(held);
    driver.disconnect(handle.clone()).await.unwrap();
    assert!(pool.is_closed());
    assert!(driver
        .query(&handle, "SELECT id FROM main.customers")
        .await
        .is_err());

    // Independent readback after close proves the capability experiment only
    // read the fixture's exact main row, not either decoy and no write-back.
    let mut reader = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(&main_path)
            .read_only(true),
    )
    .await
    .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT payload FROM main.customers")
            .fetch_one(&mut reader)
            .await
            .unwrap(),
        "main-original"
    );
    reader.close().await.unwrap();
}
