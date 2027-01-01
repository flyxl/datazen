use super::*;

#[test]
fn formal_schema_diff_finds_missing_column_and_reviewed_transfer_copies_exact_rows() {
    use datazen_ui_api::{
        native_database_transfer::{Outcome, PlanRequest, Reply, Request, TableMapping},
        native_schema_deploy::{SchemaEndpoint, SchemaEndpoints},
        native_transfer::{
            NativeSqlFileMode, NativeSqlFileWriteMode, TransferCatalog, TransferChoice,
            TransferEndpoint, TransferSide,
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

    fn choice(id: &str) -> TransferChoice {
        TransferChoice {
            requested_scope: None,
            connection_id: id.into(),
            table: None,
        }
    }

    fn check_catalog(catalog: &TransferCatalog, id: &str) {
        assert_eq!(catalog.choice.connection_id, id);
        assert_eq!(catalog.choice.table.as_ref(), catalog.tables.first());
        assert!(
            catalog.sql_scope.is_none(),
            "the local file uses its verified identity"
        );
        assert!(!catalog.identity.is_empty());
        assert!(catalog.tables.iter().any(|table| table == "users"));
        assert!(catalog.tables.iter().any(|table| table == "orders"));
    }

    fn transfer_endpoint(
        port: &mut dyn DesktopAdapter,
        id: &str,
        side: TransferSide,
    ) -> TransferEndpoint {
        // Even local SQLite selects a database through the Transfer wizard's
        // generic catalog lane. The selected tables belong to the later plan.
        assert!(port.begin_job(AdapterJob::ReadNativeTransfer {
            epoch: 1,
            side,
            choice: choice(id),
            allow_sql: true,
        }));
        let AdapterDelivery::NativeTransferRead { result, .. } = reply(
            port,
            |reply| matches!(reply, AdapterDelivery::NativeTransferRead { epoch: 1, side: actual, .. } if *actual == side),
        ) else {
            unreachable!();
        };
        let catalog = result.expect("read the real endpoint catalog");
        check_catalog(&catalog, id);
        TransferEndpoint {
            explicit_scope: catalog.choice.requested_scope.is_some(),
            connection_id: catalog.choice.connection_id,
            table: catalog.choice.table.unwrap_or_default(),
            identity: catalog.identity,
            sql_scope: catalog.sql_scope,
        }
    }

    fn schema_endpoint(
        port: &mut dyn DesktopAdapter,
        id: &str,
        side: TransferSide,
    ) -> SchemaEndpoint {
        assert!(port.begin_job(AdapterJob::ReadFileSchemaCatalog {
            epoch: 1,
            side,
            choice: choice(id),
            expected_file: None,
        }));
        let AdapterDelivery::FileSchemaCatalogRead { result, .. } = reply(
            port,
            |reply| matches!(reply, AdapterDelivery::FileSchemaCatalogRead { epoch: 1, side: actual, .. } if *actual == side),
        ) else {
            unreachable!();
        };
        let catalog = result.expect("Schema Diff independently verifies the real file");
        check_catalog(&catalog, id);
        SchemaEndpoint {
            explicit_scope: catalog.choice.requested_scope.is_some(),
            connection_id: catalog.choice.connection_id,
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
    assert!(transfer.supports_native_database_transfer());
    let source = transfer_endpoint(transfer.as_mut(), "source", TransferSide::Source);
    let target = transfer_endpoint(transfer.as_mut(), "target", TransferSide::Target);
    let endpoints = SchemaEndpoints {
        source: schema_endpoint(schema.as_mut(), "source", TransferSide::Source),
        target: schema_endpoint(schema.as_mut(), "target", TransferSide::Target),
    };
    assert_eq!(endpoints.source.identity, source.identity);
    assert_eq!(endpoints.target.identity, target.identity);
    assert_ne!(
        source.identity, target.identity,
        "source and target are distinct real files"
    );
    assert!(
        schema.begin_job(AdapterJob::CompareNativeUnifiedSchemaTable {
            epoch: 2,
            endpoints,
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
