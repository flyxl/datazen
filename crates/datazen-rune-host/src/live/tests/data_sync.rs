use super::*;

#[test]
fn the_sync_structure_reads_serve_the_job_filled_cache_and_refuse_the_rest() {
    let dir = temp_dir("sync-teardown");
    let mut adapter = opened_adapter(&dir);

    // Before any job: a cache miss is an honest sentence, never a
    // synchronous fetch.
    let missing = adapter
        .table_columns("orders")
        .expect_err("the cache is empty");
    assert!(
        missing.contains("not loaded"),
        "the sentence names the cache: {missing}"
    );

    // One structure job fills the worker-maintained cache; the sync
    // reads answer from it afterwards.
    assert!(adapter.begin_job(AdapterJob::ReadStructure {
        generation: 2,
        table: "orders".into(),
    }));
    poll_structure(&mut adapter, "orders").expect("the structure reads");
    let columns = adapter
        .table_columns("orders")
        .expect("the cache serves the read");
    assert_eq!(columns.len(), 3, "{columns:?}");
    assert!(
        adapter.table_indexes("orders").is_ok(),
        "the same cache serves the indexes"
    );

    // The DDL read is part of the structure job; its sync path refuses.
    let ddl = adapter
        .table_ddl("orders")
        .expect_err("the sync DDL path refuses");
    assert!(
        ddl.contains("structure job"),
        "the sentence names the job: {ddl}"
    );
}

#[test]
fn sync_copies_a_table_and_compare_finds_the_missing_column() {
    let dir = temp_dir("sync");
    let store_path = dir.join("connections.json");
    // Source: the fixture database (users with 60 rows, orders with an
    // FK, events).
    let source_db = dir.join("live.db");
    create_sqlite_file(&source_db);
    let source_path = source_db.to_string_lossy().into_owned();
    // Target: a second real database. Its users table has the source's
    // shape (the sync's landing zone); its orders table is an older
    // shape — no note column — for the compare to find.
    let target_db = dir.join("target.db");
    std::fs::File::create(&target_db).expect("the empty target file");
    let target_path = target_db.to_string_lossy().into_owned();
    {
        let driver = crate::live::test_support::sqlite_driver();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("the fixture runtime starts");
        let value = target_path.clone();
        runtime.block_on(async move {
            let config = sqlite_config("target", Some(value.clone()));
            let handle = driver.connect(&config).await.expect("the target opens");
            driver
                .execute(
                    &handle,
                    "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)",
                )
                .await
                .expect("the target users table is created");
            driver
                .execute(
                    &handle,
                    "CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER)",
                )
                .await
                .expect("the target orders table is created without the note column");
        });
    }

    // Both connections in the store; the adapter over them.
    let repository = Arc::new(FileConnectionRepository::open(&store_path).unwrap());
    let service = ConnectionService::new(repository.clone());
    futures_executor::block_on(service.save(
        &crate::host_connection_scope(),
        sqlite_config("source", Some(source_path.clone())),
    ))
    .unwrap();
    futures_executor::block_on(service.save(
        &crate::host_connection_scope(),
        sqlite_config("target", Some(target_path.clone())),
    ))
    .unwrap();
    let adapter = LiveAdapter::with_data_dir(repository, &dir);

    let host_runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the host runtime starts");

    // The compare: the note column is missing on the target.
    let comparison = host_runtime
        .block_on(async {
            adapter
                .compare_table("source", "orders", "target", "orders")
                .await
        })
        .expect("the compare answers");
    assert!(
        comparison
            .missing_on_target
            .iter()
            .any(|column| column.name == "note"),
        "the missing column is found: {:?}",
        comparison.missing_on_target
    );

    // The sync: 60 rows land in the same-shape target table through the
    // read and execution use cases.
    let landed = host_runtime
        .block_on(async {
            let (runtime, _, _) = crate::backend::assemble_runtime(
                Arc::new(host_registry()),
                Arc::new(FileConnectionRepository::open(&store_path).unwrap()),
                &dir,
            );
            adapter
                .sync_table(&runtime, "source", "users", "target")
                .await
        })
        .expect("the sync lands");
    assert_eq!(landed, 60, "every source row landed");

    // The target really has the rows.
    {
        let driver = crate::live::test_support::sqlite_driver();
        let value = target_path.clone();
        host_runtime.block_on(async move {
            let config = sqlite_config("target", Some(value.clone()));
            let handle = driver.connect(&config).await.expect("the target reopens");
            let result = driver
                .query(&handle, "SELECT COUNT(*) FROM users")
                .await
                .expect("the count answers");
            let count = result
                .rows
                .first()
                .and_then(|row| row.first())
                .and_then(|cell| cell.as_ref())
                .map(|cell| match cell {
                    Cell::Integer(value) => *value,
                    _ => 0,
                })
                .unwrap_or(0);
            assert_eq!(count, 60, "the target has the data");
        });
    }
}
