use super::*;

#[test]
fn native_table_count_uses_only_valid_fresh_driver_evidence() {
    use datazen_driver_api::CountStrategy::{Estimated, Exact, Unsupported};
    use NativeTableRowCount as Count;

    assert_eq!(
        native_table_row_count(Some(0), Some(Exact)),
        Count::Exact(0)
    );
    assert_eq!(
        native_table_row_count(Some(5_000_000_001), Some(Exact)),
        Count::Exact(5_000_000_001),
    );
    assert_eq!(
        native_table_row_count(Some(7), Some(Estimated)),
        Count::Estimated(7),
    );
    for (value, kind) in [
        (Some(8), Some(Unsupported)),
        (Some(-1), Some(Estimated)),
        (None, Some(Exact)),
        (Some(8), None),
        (None, None),
    ] {
        assert_eq!(native_table_row_count(value, kind), Count::Unknown);
    }
}

#[test]
fn native_table_read_carries_the_scoped_driver_column_types() {
    let root = tempfile::tempdir().expect("disposable SQLite database");
    let mut adapter = opened_adapter(root.path());
    for (generation, table, names, types) in [
        (2, "users", &["id", "name"][..], &["INTEGER", "TEXT"][..]),
        (
            3,
            "orders",
            &["id", "user_id", "note"][..],
            &["INTEGER", "INTEGER", "TEXT"][..],
        ),
    ] {
        assert!(adapter.begin_job(AdapterJob::ReadTable {
            generation,
            table: table.into(),
            page: 0,
            page_size: 25,
            sort: None,
            filter: None,
            structured: vec![],
        }));
        let read = poll_native_read(&mut adapter).expect("the scoped table read succeeds");
        assert_eq!(read.page.table, table);
        assert_eq!(
            read.page
                .columns
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            names
        );
        assert_eq!(
            read.column_types
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            types
        );
    }
}

#[test]
fn row_count_modes_persist_and_change_the_real_sqlite_read_job() {
    use datazen_ui_api::types::RowCountMode::{Auto, Estimated, Exact, None as DoNotCount};

    let root = tempfile::tempdir().expect("disposable settings and database");
    let path = root.path().join("settings.json");
    let initial = serde_json::json!({
        "rowCountMode": "future-mode",
        "rowCountEstimateThreshold": 100,
        "defaultTableSort": "primaryKeyAsc",
        "ui": {"language": "en", "tablePageSize": 25},
        "unrelated": ["keep"],
    });
    std::fs::write(&path, initial.to_string()).unwrap();
    let before = std::fs::read(&path).unwrap();
    let mut adapter = opened_adapter(root.path());
    assert_eq!(adapter.read_native_row_count_mode().unwrap(), Auto);
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let database_before = std::fs::read(root.path().join("live.db")).unwrap();

    let read_job = |generation, page| AdapterJob::ReadTable {
        generation,
        table: "users".into(),
        page,
        page_size: 25,
        sort: None,
        filter: None,
        structured: vec![],
    };
    adapter.write_native_row_count_mode(DoNotCount).unwrap();
    assert!(adapter.begin_job(read_job(2, 0)));
    // Already enqueued reads retain the mode snapshotted at enqueue.
    adapter.write_native_row_count_mode(Exact).unwrap();
    let rows_only = poll_native_read(&mut adapter).unwrap();
    assert_eq!(rows_only.row_count, NativeTableRowCount::Unknown);
    assert!(
        rows_only.bounded_offset,
        "SQLite's first page can continue by offset"
    );
    assert_eq!(rows_only.page.rows.len(), 25);
    assert_eq!(rows_only.page.rows[0][1], "user-00");
    assert!(adapter.begin_job(read_job(3, 1)));
    let exact = poll_native_read(&mut adapter).unwrap();
    assert_eq!(exact.row_count, NativeTableRowCount::Exact(60));
    assert_eq!(exact.page.rows[0][1], "user-25");

    adapter.write_native_row_count_mode(Estimated).unwrap();
    assert!(adapter.begin_job(read_job(4, 2)));
    let fallback = poll_native_read(&mut adapter).unwrap();
    assert_eq!(
        fallback.row_count,
        NativeTableRowCount::Exact(60),
        "SQLite cannot estimate"
    );
    assert_eq!(fallback.page.rows.len(), 10);
    let mut expected = initial;
    expected["rowCountMode"] = serde_json::json!("estimated");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap(),
        expected,
    );
    assert_eq!(
        std::fs::read(root.path().join("live.db")).unwrap(),
        database_before
    );

    drop(adapter);
    let repo = Arc::new(
        FileConnectionRepository::open(&root.path().join("connections.json")).unwrap(),
    );
    let mut reopened = LiveAdapter::with_data_dir(repo, root.path());
    assert_eq!(reopened.read_native_row_count_mode().unwrap(), Estimated);
    let corrupt = b"{not valid JSON";
    std::fs::write(&path, corrupt).unwrap();
    assert!(reopened.write_native_row_count_mode(Auto).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), corrupt);
    assert_eq!(reopened.read_native_row_count_mode().unwrap(), Estimated);
}

#[test]
fn read_jobs_serve_real_pages_sorts_and_filters_from_sqlite() {
    let dir = temp_dir("read");
    let mut adapter = opened_adapter(&dir);

    // Page 2 of 25: the second half of the 60 fixture rows, in id order
    // (the read's default order).
    assert!(adapter.begin_job(AdapterJob::ReadTable {
        generation: 2,
        table: "users".into(),
        page: 1,
        page_size: 25,
        sort: None,
        filter: None,
        structured: vec![],
    }));
    let page = poll_read(&mut adapter).expect("the read answers");
    assert_eq!(page.table, "users");
    assert_eq!(page.columns, vec!["id".to_string(), "name".to_string()]);
    assert_eq!(page.rows.len(), 25, "the second page is full");
    assert_eq!(page.rows[0][1], "user-25", "page 2 starts at row 25");
    assert_eq!(page.rows[24][1], "user-49", "page 2 ends at row 49");
    assert_eq!(page.total_rows, 60, "the count is exact");

    // A descending sort is served by SQL: the last page's first row is
    // the highest id.
    assert!(adapter.begin_job(AdapterJob::ReadTable {
        generation: 3,
        table: "users".into(),
        page: 1,
        page_size: 25,
        sort: Some(ColumnSort {
            column: "id".into(),
            descending: true
        }),
        filter: None,
        structured: vec![],
    }));
    let page = poll_read(&mut adapter).expect("the sorted read answers");
    assert_eq!(
        page.rows[0][1], "user-34",
        "descending id: page 2 starts at 34"
    );
    assert_eq!(
        page.rows[24][1], "user-10",
        "descending id: page 2 ends at 10"
    );

    // A contains filter is served by SQL too: only the matching rows.
    assert!(adapter.begin_job(AdapterJob::ReadTable {
        generation: 4,
        table: "users".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: Some(ColumnFilter {
            column: "name".into(),
            contains: "user-5".into()
        }),
        structured: vec![],
    }));
    let page = poll_read(&mut adapter).expect("the filtered read answers");
    let names: Vec<&str> = page.rows.iter().map(|row| row[1].as_str()).collect();
    assert_eq!(
        names,
        vec![
            "user-50", "user-51", "user-52", "user-53", "user-54", "user-55", "user-56",
            "user-57", "user-58", "user-59"
        ],
        "the fixture's user-5x decade (user-05 does not contain 'user-5'), in id order"
    );
    assert_eq!(page.total_rows, 10, "the count follows the filter");

    // An unknown table is a failure, not an empty page.
    assert!(adapter.begin_job(AdapterJob::ReadTable {
        generation: 5,
        table: "nope".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        structured: vec![],
    }));
    let error = poll_read(&mut adapter).expect_err("an unknown table fails");
    assert!(!error.is_empty(), "the failure carries a sentence: {error}");
}

#[test]
fn native_default_table_order_cold_read_refresh_and_manual_sort_use_real_sqlite() {
    let root = tempfile::tempdir().expect("disposable profile");
    let settings = root.path().join("settings.json");
    let saved = br#"{"defaultTableSort":"primaryKeyDesc","unrelated":true}"#;
    std::fs::write(&settings, saved).expect("preseed the existing React-compatible preference");
    let mut adapter = opened_adapter(root.path());
    let read = |adapter: &mut LiveAdapter, generation, page, sort| {
        assert!(adapter.begin_job(AdapterJob::ReadTable {
            generation,
            table: "users".into(),
            page,
            page_size: 2,
            sort,
            filter: None,
            structured: vec![],
        }));
        poll_read(adapter).expect("real SQLite table read")
    };
    assert_eq!(read(&mut adapter, 2, 0, None).rows[0][1], "user-59");
    assert_eq!(read(&mut adapter, 3, 1, None).rows[0][1], "user-57");
    assert_eq!(read(&mut adapter, 4, 1, None).rows[0][1], "user-57");
    let authored = ColumnSort {
        column: "name".into(),
        descending: false,
    };
    let manual = read(&mut adapter, 5, 0, Some(authored.clone()));
    assert_eq!(manual.rows[0][1], "user-00");
    assert_eq!(manual.sort, Some(authored));
    assert!(
        read(&mut adapter, 6, 0, None).sort.is_none(),
        "an inherited default is not a UI manual-sort arrow"
    );
    assert_eq!(std::fs::read(&settings).unwrap(), saved);

    let default_root = tempfile::tempdir().expect("independent default profile");
    let mut default_adapter = opened_adapter(default_root.path());
    assert_eq!(read(&mut default_adapter, 2, 0, None).rows[0][1], "user-00");
    assert!(!default_root.path().join("settings.json").exists());
}

#[test]
fn native_default_table_order_none_reads_keyless_sqlite_like_the_unordered_local_oracle() {
    let root = tempfile::tempdir().expect("disposable SQLite owned by this test");
    let database = root.path().join("sort-oracle.sqlite");
    std::fs::File::create(&database).expect("create only our fixture");
    let registry = host_registry();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("fixture runtime starts");
    let mut config = sqlite_config("local-none", Some(database.to_string_lossy().into_owned()));
    let (natural, ordered, descending) = runtime.block_on(async {
        let driver = registry.get(&"sqlite".into()).await.expect("linked SQLite");
        let seed = driver.connect(&config).await.expect("open fixture to seed");
        driver.execute(&seed, "CREATE TABLE keyless (label TEXT NOT NULL, payload TEXT NOT NULL)")
            .await.expect("real keyless table without indexes");
        driver.execute(
            &seed,
            "INSERT INTO keyless VALUES ('zulu','first'),('alpha','second'),('mike','third'),('bravo','fourth')",
        ).await.expect("deliberately nonalphabetical insertion");
        driver.disconnect(seed).await.expect("flush and close seeding connection");

        config.read_only = true;
        let oracle = driver.connect(&config).await.expect("independent read-only SQLite connection");
        let mut results = Vec::new();
        for sql in [
            "SELECT label, payload FROM keyless LIMIT 2 OFFSET 0",
            "SELECT label, payload FROM keyless LIMIT 2 OFFSET 2",
            "SELECT label, payload FROM keyless ORDER BY label ASC LIMIT 2 OFFSET 0",
            "SELECT label, payload FROM keyless ORDER BY label ASC LIMIT 2 OFFSET 2",
            "SELECT label, payload FROM keyless ORDER BY label DESC LIMIT 2 OFFSET 0",
        ] {
            let result = driver.query(&oracle, sql).await.expect("execute independent local SQL");
            results.push(result.rows.into_iter().map(|row| row.into_iter().map(|value| {
                match value {
                    Some(Cell::String(text)) => text,
                    other => panic!("expected a fixture TEXT cell, got {other:?}"),
                }
            }).collect::<Vec<_>>()).collect::<Vec<_>>());
        }
        driver.disconnect(oracle).await.expect("close independent SQLite connection");
        let [natural_first, natural_second, ordered_first, ordered_second, descending] =
            <[_; 5]>::try_from(results).expect("five direct SQL results");
        ([natural_first, natural_second], [ordered_first, ordered_second], descending)
    });
    // This is a constraint of the controlled SQLite fixture and plan,
    // not a product promise that unordered rows follow insertion order.
    assert_ne!(
        natural[0], ordered[0],
        "this fixture distinguishes unordered from fallback ASC"
    );
    let original_db = std::fs::read(&database).expect("freeze unchanged fixture bytes");

    let read_profile = |name: &str, value: Option<&[u8]>| {
        let dir = root.path().join(name);
        std::fs::create_dir(&dir).expect("separate disposable profile");
        let settings = dir.join("settings.json");
        if let Some(bytes) = value {
            std::fs::write(&settings, bytes)
                .expect("isolated persisted setting for this worker");
        }
        let connections = dir.join("connections.json");
        save_connection(&connections, config.clone());
        let mut host = LiveAdapter::with_data_dir(
            Arc::new(
                FileConnectionRepository::open(&connections).expect("read fixture profiles"),
            ),
            &dir,
        );
        assert!(host.begin_job(AdapterJob::OpenConnection {
            generation: 1,
            id: config.id.clone()
        }));
        poll_open(&mut host).expect("worker opens real SQLite");
        (host, settings)
    };
    let read = |host: &mut LiveAdapter, generation, page, sort: Option<ColumnSort>| {
        assert!(host.begin_job(AdapterJob::ReadTable {
            generation,
            table: "keyless".into(),
            page,
            page_size: 2,
            sort: sort.clone(),
            filter: None,
            structured: vec![],
        }));
        let actual = poll_read(host).expect("actual native ReadTable job");
        assert_eq!(actual.page, page);
        assert_eq!(actual.page_size, 2);
        assert_eq!(actual.total_rows, 4);
        assert!(actual.primary_key.is_empty());
        assert!(actual.read_only.is_some());
        assert_eq!(actual.sort, sort);
        actual.rows
    };

    let (mut legacy, absent_settings) = read_profile("stock", None);
    assert_eq!(read(&mut legacy, 2, 0, None), ordered[0]);
    assert_eq!(read(&mut legacy, 3, 1, None), ordered[1]);
    assert!(!absent_settings.exists());
    drop(legacy);

    let saved = br#"{"defaultTableSort":"none","unrelated":true}"#;
    let (mut none, saved_settings) = read_profile("none", Some(saved));
    assert_eq!(read(&mut none, 2, 0, None), natural[0]);
    assert_eq!(read(&mut none, 3, 1, None), natural[1]);
    assert_eq!(
        read(&mut none, 4, 1, None),
        natural[1],
        "repeat the same native page"
    );
    let manual = ColumnSort {
        column: "label".into(),
        descending: true,
    };
    assert_eq!(
        read(&mut none, 5, 0, Some(manual)),
        descending,
        "manual sort wins"
    );
    assert_eq!(
        read(&mut none, 6, 0, None),
        natural[0],
        "clear the manual sort"
    );
    drop(none);
    assert_eq!(std::fs::read(&saved_settings).unwrap(), saved);
    assert_eq!(
        std::fs::read(&database).unwrap(),
        original_db,
        "this journey is read-only"
    );
}

#[test]
fn native_default_table_sort_persists_typed_and_refuses_a_corrupt_document() {
    use datazen_ui_api::DefaultTableSort::{None as Unordered, PrimaryKeyAsc, PrimaryKeyDesc};
    let root = tempfile::tempdir().expect("disposable settings root");
    let path = root.path().join("settings.json");
    let current = br#"{"defaultTableSort":"future","ui":{"language":"en"},"other":[1,2]}"#;
    std::fs::write(&path, current).unwrap();
    let repo = Arc::new(
        FileConnectionRepository::open(&root.path().join("connections.json")).unwrap(),
    );
    let mut live = LiveAdapter::with_data_dir(repo.clone(), root.path());
    assert_eq!(
        live.read_native_default_table_sort().unwrap(),
        PrimaryKeyAsc
    );
    assert_eq!(std::fs::read(&path).unwrap(), current);
    for order in [PrimaryKeyDesc, Unordered, PrimaryKeyAsc] {
        live.write_native_default_table_sort(order)
            .expect("actual persisted change");
        assert_eq!(live.read_native_default_table_sort().unwrap(), order);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap())
                .unwrap(),
            serde_json::json!({"defaultTableSort":order.as_str(),"ui":{"language":"en"},"other":[1,2]})
        );
    }
    drop(live);
    let mut reopened = LiveAdapter::with_data_dir(repo, root.path());
    assert_eq!(
        reopened.read_native_default_table_sort().unwrap(),
        PrimaryKeyAsc
    );
    let corrupt = b"{replace nothing";
    std::fs::write(&path, corrupt).unwrap();
    assert!(reopened.write_native_default_table_sort(Unordered).is_err());
    assert_eq!(
        reopened.read_native_default_table_sort().unwrap(),
        PrimaryKeyAsc
    );
    assert_eq!(std::fs::read(&path).unwrap(), corrupt);
}

#[test]
fn native_default_table_order_recognizes_only_exact_flat_persisted_values() {
    use NativeTableDefaultOrder as Order;
    for (document, expected) in [
        (serde_json::json!({}), Order::Driver),
        (
            serde_json::json!({"defaultTableSort": "primaryKeyAsc"}),
            Order::Driver,
        ),
        (
            serde_json::json!({"defaultTableSort": "primaryKeyDesc"}),
            Order::SinglePrimaryKeyDescending,
        ),
        (
            serde_json::json!({"defaultTableSort": "none"}),
            Order::Unordered,
        ),
        (
            serde_json::json!({"defaultTableSort": "inherit"}),
            Order::Driver,
        ),
        (
            serde_json::json!({"defaultTableSort": "None"}),
            Order::Driver,
        ),
        (serde_json::json!({"defaultTableSort": 1}), Order::Driver),
        (
            serde_json::json!({"ui": {"defaultTableSort": "none"}}),
            Order::Driver,
        ),
    ] {
        assert_eq!(native_table_default_order(&document), expected);
    }
}

#[test]
fn a_read_without_a_session_answers_a_sentence() {
    let dir = temp_dir("read-closed");
    let store_path = dir.join("connections.json");
    let mut adapter = LiveAdapter::new(Arc::new(
        FileConnectionRepository::open(&store_path).unwrap(),
    ));
    assert!(adapter.begin_job(AdapterJob::ReadTable {
        generation: 1,
        table: "users".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        structured: vec![],
    }));
    let error = poll_read(&mut adapter).expect_err("no session, no read");
    assert!(
        error.contains("session"),
        "the sentence names the state: {error}"
    );
}

#[test]
fn native_bare_name_read_refuses_a_catalog_collision_before_warming_schema() {
    use datazen_driver_api::{TableInfo, TableType};

    let scratch = tempfile::tempdir().expect("disposable SQLite database");
    let mut adapter = opened_adapter(scratch.path());
    let job = |generation| AdapterJob::ReadTable {
        generation,
        table: "users".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        structured: Vec::new(),
    };
    assert!(adapter.begin_job(job(2)));
    let baseline = poll_native_read(&mut adapter).expect("the unique real table opens");
    assert_eq!(baseline.page.rows[0][1], "user-00");
    let previous = adapter.cached("users").expect("the ordinary read warmed the schema");

    // Inject only the conflicting catalog fact, never a substitute driver or
    // opened target. A real bare-name dispatch must refuse before reading the
    // original SQLite table a second time.
    adapter.session.lock().unwrap().table_targets.remember(
        "other_namespace",
        &TableInfo {
            name: "users".into(),
            schema: Some("another".into()),
            table_type: TableType::Table,
            row_count: None,
        },
    );
    assert!(adapter.begin_job(job(3)));
    match poll_native_read(&mut adapter) {
        Err(error) => assert_eq!(error, "This table name is ambiguous across namespaces."),
        Ok(_) => panic!("an ambiguous bare name must not load a table"),
    };
    let current = adapter.cached("users").expect("the old scoped cache was not replaced");
    assert_eq!(current.primary_keys, previous.primary_keys);
    assert_eq!(
        current.columns.iter().map(|col| &col.name).collect::<Vec<_>>(),
        previous.columns.iter().map(|col| &col.name).collect::<Vec<_>>(),
    );
}
