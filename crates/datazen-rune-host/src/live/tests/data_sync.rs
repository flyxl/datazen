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
fn formal_schema_diff_finds_missing_column_and_reviewed_transfer_copies_exact_rows() {
    use datazen_ui_api::{
        native_database_transfer::{Outcome, PlanRequest, Reply, Request, TableMapping},
        native_schema_deploy::{SchemaEndpoint, SchemaEndpoints},
        native_transfer::{
            NativeSqlFileMode, NativeSqlFileWriteMode, TransferChoice, TransferEndpoint,
            TransferSide,
        },
        ports::TransferPort,
    };

    fn reply(
        port: &mut dyn DesktopAdapter,
        matches: impl Fn(&AdapterDelivery) -> bool,
    ) -> AdapterDelivery {
        let until = std::time::Instant::now() + Duration::from_secs(15);
        while std::time::Instant::now() < until {
            if let Some(reply) = port.poll_jobs().into_iter().find(&matches) {
                return reply;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the detached migration worker did not respond");
    }

    fn endpoint(port: &mut dyn DesktopAdapter, id: &str, side: TransferSide) -> TransferEndpoint {
        assert!(port.begin_job(AdapterJob::ReadNativeTransfer {
            epoch: 1,
            side,
            choice: TransferChoice {
                requested_scope: None,
                connection_id: id.into(),
                table: Some("users".into()),
            },
            allow_sql: false,
        }));
        let AdapterDelivery::NativeTransferRead { result, .. } = reply(
            port,
            |reply| matches!(reply, AdapterDelivery::NativeTransferRead { epoch: 1, side: actual, .. } if *actual == side),
        ) else {
            unreachable!();
        };
        let catalog = result.expect("read the real endpoint catalog");
        assert_eq!(catalog.choice.connection_id, id);
        assert_eq!(catalog.choice.table.as_deref(), Some("users"));
        TransferEndpoint {
            explicit_scope: false,
            connection_id: catalog.choice.connection_id,
            table: catalog.choice.table.unwrap(),
            identity: catalog.identity,
            sql_scope: catalog.sql_scope,
        }
    }

    fn users(database: &std::path::Path) -> Vec<(i64, String)> {
        let sqlite = rusqlite::Connection::open_with_flags(
            database,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let mut statement = sqlite
            .prepare("SELECT id, name FROM users ORDER BY id")
            .unwrap();
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    let dir = tempfile::tempdir().unwrap();
    let source_path = dir.path().join("source.sqlite");
    let target_path = dir.path().join("target.sqlite");
    let store_path = dir.path().join("connections.json");
    create_sqlite_file(&source_path);
    let target = rusqlite::Connection::open(&target_path).unwrap();
    target
        .execute_batch(
            "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT);
         CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER NOT NULL);",
        )
        .unwrap();
    drop(target);
    let mut source = sqlite_config("source", Some(source_path.to_str().unwrap().into()));
    source.read_only = true;
    save_connection(&store_path, source);
    save_connection(
        &store_path,
        sqlite_config("target", Some(target_path.to_str().unwrap().into())),
    );

    let source_before = std::fs::read(&source_path).unwrap();
    let target_before = std::fs::read(&target_path).unwrap();
    let adapter = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&store_path).unwrap()),
        dir.path(),
    );
    let mut transfer = adapter.open_native_transfer_window_port().unwrap();
    let mut schema = adapter.open_native_schema_window_port().unwrap();
    let source = endpoint(transfer.as_mut(), "source", TransferSide::Source);
    let target = endpoint(transfer.as_mut(), "target", TransferSide::Target);
    let schema_endpoint = |end: &TransferEndpoint| SchemaEndpoint {
        explicit_scope: end.explicit_scope,
        connection_id: end.connection_id.clone(),
        identity: end.identity.clone(),
        sql_scope: end.sql_scope.clone(),
    };
    assert!(
        schema.begin_job(AdapterJob::CompareNativeUnifiedSchemaTable {
            epoch: 2,
            endpoints: SchemaEndpoints {
                source: schema_endpoint(&source),
                target: schema_endpoint(&target),
            },
            source_table: "orders".into(),
            target_table: "orders".into(),
            target_exists: true,
        })
    );
    let AdapterDelivery::NativeSchemaCompared { result, .. } = reply(schema.as_mut(), |answer| {
        matches!(
            answer,
            AdapterDelivery::NativeSchemaCompared { epoch: 2, .. }
        )
    }) else {
        unreachable!();
    };
    assert_eq!(result.unwrap().missing_on_target, ["note"]);
    assert_eq!(std::fs::read(&source_path).unwrap(), source_before);
    assert_eq!(std::fs::read(&target_path).unwrap(), target_before);

    assert!(transfer.begin_job(AdapterJob::NativeDatabaseTransfer {
        epoch: 2,
        request: Request::Review(PlanRequest {
            source,
            target,
            tables: vec![TableMapping {
                source_table: "users".into(),
                target_table: "users".into(),
                create_new: false,
                columns: None,
                target_type_overrides: Vec::new(),
                ddl_override: None,
                source_selection: Default::default(),
            }],
            mode: NativeSqlFileMode::Data,
            write_mode: NativeSqlFileWriteMode::Insert,
            batch_size: 25,
            stop_on_error: true,
            use_target_default_collation: false,
        }),
    }));
    let AdapterDelivery::NativeDatabaseTransfer { result, .. } =
        reply(transfer.as_mut(), |answer| {
            matches!(
                answer,
                AdapterDelivery::NativeDatabaseTransfer { epoch: 2, .. }
            )
        })
    else {
        unreachable!();
    };
    let Reply::Reviewed(review) = result.expect("the real transfer preview answers") else {
        panic!("the transfer must be reviewed before execution");
    };
    assert!(!review.destructive);
    assert_eq!(std::fs::read(&target_path).unwrap(), target_before);

    assert!(transfer.begin_job(AdapterJob::NativeDatabaseTransfer {
        epoch: 3,
        request: Request::Execute {
            token: review.token,
            confirm_destructive: false,
        },
    }));
    let AdapterDelivery::NativeDatabaseTransfer { result, .. } =
        reply(transfer.as_mut(), |answer| {
            matches!(
                answer,
                AdapterDelivery::NativeDatabaseTransfer { epoch: 3, .. }
            )
        })
    else {
        unreachable!();
    };
    let Reply::Applied(applied) = result.expect("the confirmed transfer commits") else {
        panic!("missing real transfer result");
    };
    assert_eq!(applied.rows_inserted, 60);
    assert_eq!(applied.tables.len(), 1);
    assert_eq!(applied.tables[0].outcome, Outcome::Committed);
    assert_eq!(applied.tables[0].confirmed_data_rows, Some(60));
    let expected = users(&source_path);
    assert_eq!(expected.len(), 60);
    assert_eq!(users(&target_path), expected);
    assert_eq!(std::fs::read(&source_path).unwrap(), source_before);
}
