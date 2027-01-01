use super::*;
use crate::migration::data_sync::filter_validation::resolve_key_contracts;
use datazen_driver_api::{ConnectionConfig, DatabaseDriver};
use datazen_driver_postgres::{PgSyncAdapter, PostgresDriver};
use serde_json::json;

#[tokio::test]
#[ignore = "requires a fresh marker-verified loopback TEST_PG_* fixture"]
async fn typed_filter_is_reused_for_real_pg_pages_and_preserves_deferred_errors() {
    let required = |name| std::env::var(name).expect("disposable PG fixture");
    let host = required("TEST_PG_HOST");
    let database = required("TEST_PG_DATABASE");
    assert_eq!(host, "127.0.0.1");
    assert!(database == "datazen_e2e" || database.starts_with("dz_fixture_"));
    let config: ConnectionConfig = serde_json::from_value(json!({
        "id":"keyset-payload-fixture","name":"keyset-payload-fixture",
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
    let table = "dz_keyset_payload_fixture";
    driver.execute(&handle, "CREATE TABLE public.dz_keyset_payload_fixture (id BIGINT PRIMARY KEY, note TEXT NOT NULL)").await.unwrap();
    driver
        .execute(
            &handle,
            "INSERT INTO public.dz_keyset_payload_fixture VALUES
      (9007199254740992,'keep'),(9007199254740993,'keep'),(9007199254740994,'keep'),
      (9007199254740995,'other'),(9007199254740996,'other'),(9007199254740997,'keep')",
        )
        .await
        .unwrap();
    let schema = driver
        .get_table_schema(&handle, table, &database, Some("public"))
        .await
        .unwrap();
    let columns: Vec<_> = schema.columns.iter().map(|c| c.name.clone()).collect();
    let keys = vec!["id".to_owned()];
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
    let reader = |filter: SyncSourceFilter, limit| {
        DriverKeysetSource::new(
            Arc::clone(&driver),
            handle.clone(),
            table.into(),
            Some(database.clone()),
            Some("public".into()),
            columns.clone(),
            keys.clone(),
            driver.quote_char(),
            "postgresql",
            Arc::clone(&adapter),
            contracts.clone(),
            Some(filter),
            types.clone(),
            limit,
        )
        .unwrap()
    };

    let big = 9_007_199_254_740_993_i64;
    let filter = SyncSourceFilter(json!({
        "logic":"or","filters":[
            {"column":"note","operator":"eq","value":"keep"},
            {"column":"id","operator":"in","value":[big+2,big+3]}
        ],
        "recordset":{"orderBy":"id","start":{"value":big},"end":{"value":big+3},"limit":3}
    }));
    let mut page_source = reader(filter, Some(3));
    let payload_address = |source: &DriverKeysetSource| {
        source.sync_filter.as_ref().unwrap().as_ref().unwrap() as *const _ as usize
    };
    let address = payload_address(&page_source);
    let mut key: Option<Vec<Value>> = None;
    for expected in big..big + 3 {
        let rows = page_source.next_page(key.as_deref(), 1).await.unwrap();
        assert_eq!(rows.len(), 1);
        let value = rows[0][0].clone().unwrap();
        assert_eq!(value, Value::String(expected.to_string()));
        key = Some(vec![value]);
        assert_eq!(payload_address(&page_source), address);
    }
    assert!(page_source
        .next_page(key.as_deref(), 1)
        .await
        .unwrap()
        .is_empty());
    // Exact lookup is intentionally independent of the row filter and limit.
    assert_eq!(
        page_source
            .read_key(&[Value::Integer(big + 3)])
            .await
            .unwrap()
            .unwrap()[0],
        Some(Value::String((big + 3).to_string()))
    );

    let bad = SyncSourceFilter(json!({"filters":[null]}));
    let expected = bad.build_where('"', 1, |_, _| Ok("?".into())).unwrap_err();
    let mut invalid = reader(bad.clone(), None);
    assert_eq!(
        invalid.next_page(Some(&[]), 1).await.unwrap_err(),
        DataSyncError::validation("key value count does not match normalized key contract")
    );
    assert_eq!(invalid.next_page(None, 1).await.unwrap_err(), expected);
    assert_eq!(invalid.next_page(None, 1).await.unwrap_err(), expected);
    assert!(invalid
        .read_key(&[Value::Integer(big)])
        .await
        .unwrap()
        .is_some());
    let mut zero_limit = reader(bad, Some(0));
    assert!(zero_limit.next_page(None, 1).await.unwrap().is_empty());
    assert_eq!(
        driver
            .query(&handle, "SELECT id FROM public.dz_keyset_payload_fixture")
            .await
            .unwrap()
            .rows
            .len(),
        6
    );
    driver
        .execute(&handle, "DROP TABLE public.dz_keyset_payload_fixture")
        .await
        .unwrap();
    driver.disconnect(handle).await.unwrap();
}
