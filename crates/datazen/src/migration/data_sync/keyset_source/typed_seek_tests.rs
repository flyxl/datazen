use super::*;
use crate::migration::data_sync::filter_validation::resolve_key_contracts;
use datazen_driver_api::ConnectionConfig;
use datazen_driver_postgres::{PgSyncAdapter, PostgresDriver};
use serde_json::json;

#[tokio::test]
#[ignore = "requires a fresh marker-verified loopback TEST_PG_* fixture"]
async fn real_pg_typed_seek_paginates_and_looks_up_exact_composite_keys() {
    let required = |name| std::env::var(name).expect("disposable PG fixture");
    let host = required("TEST_PG_HOST");
    let database = required("TEST_PG_DATABASE");
    assert_eq!(host, "127.0.0.1");
    assert!(database == "datazen_e2e" || database.starts_with("dz_fixture_"));
    let config: ConnectionConfig = serde_json::from_value(json!({
        "id":"typed-seek-fixture","name":"typed-seek-fixture",
        "databaseType":"postgresql","host":host,
        "port":required("TEST_PG_PORT").parse::<u16>().unwrap(),
        "username":required("TEST_PG_USER"),"password":required("TEST_PG_PASSWORD"),
        "database":database,"schema":"public","sslMode":"disable",
        "connectionTimeout":5,"maxPoolSize":1
    }))
    .unwrap();
    let driver = Arc::new(PostgresDriver::new()) as Arc<dyn DatabaseDriver>;
    let handle = driver
        .connect(&config)
        .await
        .expect("open isolated PG fixture");
    assert_eq!(
        driver
            .query(&handle, "SELECT marker FROM public.rune_e2e_fixture")
            .await
            .unwrap()
            .rows,
        vec![vec![Some(Value::String("datazen-rune-disposable".into()))]]
    );
    let table = "dz_typed_seek_fixture";
    driver
        .execute(
            &handle,
            "CREATE TABLE public.dz_typed_seek_fixture (
        tenant BIGINT NOT NULL, amount NUMERIC(30,6) NOT NULL, event_at TIMESTAMPTZ(3) NOT NULL,
        PRIMARY KEY(tenant, amount, event_at), note TEXT NOT NULL)",
        )
        .await
        .unwrap();
    driver
        .execute(
            &handle,
            "INSERT INTO public.dz_typed_seek_fixture VALUES
        (1,1.000001,'2026-01-01T00:00:00.001Z','ordinary-first'),
        (1,1.000001,'2026-01-01T00:00:00.002Z','ordinary-later'),
        (1,1.000002,'2026-01-01T00:00:00.001Z','ordinary-decimal'),
        (9007199254740993,9007199254740993.000001,'2026-01-01T00:00:00.001Z','large-first'),
        (9007199254740993,9007199254740993.000001,'2026-01-01T00:00:00.002Z','large-later'),
        (9007199254740993,9007199254740993.000002,'2026-01-01T00:00:00.001Z','large-decimal'),
        (9007199254740994,1.000001,'2026-01-01T00:00:00.001Z','next-tenant')",
        )
        .await
        .unwrap();

    let schema = driver
        .get_table_schema(&handle, table, &database, Some("public"))
        .await
        .unwrap();
    let columns: Vec<_> = schema.columns.iter().map(|c| c.name.clone()).collect();
    let keys = vec![
        "tenant".to_owned(),
        "amount".to_owned(),
        "event_at".to_owned(),
    ];
    let types: HashMap<_, _> = schema
        .columns
        .iter()
        .map(|c| (c.name.clone(), c.data_type.clone()))
        .collect();
    let adapter = Arc::new(PgSyncAdapter) as Arc<dyn SyncSourceAdapter>;
    let (contracts, _) = resolve_key_contracts(
        &keys,
        adapter.as_ref(),
        adapter.as_ref(),
        &schema,
        &schema,
        table,
        table,
    )
    .unwrap();
    let indexes = keys
        .iter()
        .map(|key| columns.iter().position(|column| column == key).unwrap())
        .collect::<Vec<_>>();
    let note_index = columns.iter().position(|column| column == "note").unwrap();
    let mut source = DriverKeysetSource::new(
        Arc::clone(&driver),
        handle.clone(),
        table.into(),
        Some(database.clone()),
        Some("public".into()),
        columns,
        keys,
        driver.quote_char(),
        "postgresql",
        adapter,
        contracts,
        None,
        types,
        None,
    )
    .unwrap();

    let mut key: Option<Vec<Value>> = None;
    let mut last_normalized = None;
    for expected in [
        "ordinary-first",
        "ordinary-later",
        "ordinary-decimal",
        "large-first",
        "large-later",
        "large-decimal",
        "next-tenant",
    ] {
        let rows = source.next_page(key.as_deref(), 1).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0][note_index], Some(Value::String(expected.into())));
        let actual_key = extract_key(&rows[0], &indexes).unwrap();
        let normalized = source.normalize_key(&actual_key).unwrap();
        if let Some(previous) = last_normalized {
            assert!(previous < normalized);
        }
        last_normalized = Some(normalized);
        assert_eq!(
            source.read_key(&actual_key).await.unwrap(),
            Some(rows[0].clone())
        );
        if expected == "large-first" {
            assert_eq!(actual_key[0], Value::String("9007199254740993".into()));
            assert_eq!(
                actual_key[1],
                Value::String("9007199254740993.000001".into())
            );
        }
        key = Some(actual_key);
    }
    assert!(source
        .next_page(key.as_deref(), 1)
        .await
        .unwrap()
        .is_empty());
    assert_eq!(
        driver
            .query(&handle, "SELECT tenant FROM public.dz_typed_seek_fixture")
            .await
            .unwrap()
            .rows
            .len(),
        7
    );
    driver
        .execute(&handle, "DROP TABLE public.dz_typed_seek_fixture")
        .await
        .unwrap();
    driver.disconnect(handle).await.unwrap();
}
