use super::*;
use datazen_ui_api::native_transfer::{NativeSqlFileMode, NativeSqlFileWriteMode, TransferChoice, TransferSide};
use datazen_ui_api::ports::TransferPort;
use datazen_ui_api::{AdapterDelivery, AdapterJob, DesktopAdapter};

#[test]
fn native_migration_targets_reflect_registered_driver_capabilities() {
    let engines = crate::live::live_transfer::engines();
    assert!(engines.is_file("sqlite"));
    assert!(engines.valid_file_scope(Some("main"), None));
    assert!(engines.supports_server("postgresql"));
    assert!(engines.supports_server("mysql"));
    assert!(!engines.supports_server("redis"));
    assert!(datazen_driver_api::server_transfer_supported(
        "postgresql",
        "mysql"
    ));
    assert!(datazen_driver_api::server_transfer_supported(
        "mysql",
        "postgresql"
    ));
    assert!(datazen_driver_api::reverse_validation_required(
        "mysql",
        "postgresql"
    ));
    assert!(!datazen_driver_api::reverse_validation_required(
        "postgresql",
        "mysql"
    ));
    assert!(datazen_driver_api::driver_supports_index_changes("mariadb"));
    assert!(!datazen_driver_api::driver_supports_index_changes(
        "unknown"
    ));
    assert!(datazen_driver_api::validate_transfer_truncate("sqlite").is_err());
    assert!(datazen_driver_api::validate_transfer_truncate("mysql").is_ok());
}

fn answer(port: &mut dyn DesktopAdapter) -> AdapterDelivery {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(result) = port.poll_jobs().pop() {
            return result;
        }
        assert!(
            Instant::now() < deadline,
            "the worker returns its private reply"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn select_review(
    port: &mut dyn DesktopAdapter,
    epoch: u32,
    request: &NativeSqlFileTransferRequest,
) -> NativeSqlFileReview {
    assert!(port.begin_job(AdapterJob::ReviewNativeTransferSqlFile {
        epoch,
        request: request.clone(),
    }));
    match answer(port) {
        AdapterDelivery::NativeTransferSqlFileReviewed {
            epoch: owner,
            result,
        } => {
            assert_eq!(owner, epoch);
            result.expect("SQL generation can be reviewed without creating any output")
        }
        _ => panic!("unexpected job answer"),
    }
}

#[test]
fn native_sql_file_export_is_window_owned_reviewed_and_atomically_published() {
    use crate::live::LiveAdapter;
    use crate::store::FileConnectionRepository;
    use datazen_driver_api::ConnectionConfig;

    let scratch = tempfile::tempdir().unwrap();
    let source = scratch.path().join("source.sqlite");
    let destination = scratch.path().join("reviewed-output.sql");
    std::fs::File::create(&source).unwrap();
    std::fs::write(&destination, b"pre-existing destination").unwrap();
    let mut config: ConnectionConfig = serde_json::from_value(serde_json::json!({
        "id": "owned-source",
        "name": "Owned source",
        "databaseType": "sqlite",
        "database": source,
    }))
    .unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let driver = crate::live::host_registry()
            .get(&"sqlite".into())
            .await
            .unwrap();
        let handle = driver.connect(&config).await.unwrap();
        driver
            .execute(
                &handle,
                "CREATE TABLE records (id INTEGER PRIMARY KEY, note TEXT NOT NULL)",
            )
            .await
            .unwrap();
        driver
            .execute(
                &handle,
                "INSERT INTO records VALUES (1, 'O''Brien'), (2, 'café'), (3, 'filtered out'), (4, 'outside the range')",
            )
            .await
            .unwrap();
        driver
            .execute(&handle, "CREATE TABLE stats (id INTEGER PRIMARY KEY, title TEXT NOT NULL, amount REAL NOT NULL)")
            .await
            .unwrap();
        driver
            .execute(&handle, "INSERT INTO stats VALUES (10, 'Other table', 2.5)")
            .await
            .unwrap();
        driver
            .execute(&handle, "CREATE TABLE outside_scope (secret TEXT)")
            .await
            .unwrap();
        crate::store::test_support::finish_sqlite_fixture(driver.as_ref(), handle).await;
    });
    let write_config = config.clone();
    config.read_only = true;
    let source_before = std::fs::read(&source).unwrap();
    let repo =
        Arc::new(FileConnectionRepository::open(&scratch.path().join("connections.json")).unwrap());
    futures_executor::block_on(
        ConnectionService::new(repo.clone()).save(&crate::host_connection_scope(), config),
    )
    .unwrap();
    let adapter = LiveAdapter::with_data_dir(repo, scratch.path());
    let mut port = adapter.open_native_transfer_window_port().unwrap();
    assert!(port
        .native_transfer_sql_dialects()
        .iter()
        .any(|engine| engine == "sqlite"));
    assert!(port.begin_job(AdapterJob::ReadNativeTransfer {
        epoch: 1,
        side: TransferSide::Source,
        choice: TransferChoice {
            requested_scope: None,
            connection_id: "owned-source".into(),
            table: Some("records".into())
        },
        allow_sql: true,
    }));
    let AdapterDelivery::NativeTransferRead {
        result: Ok(catalog),
        ..
    } = answer(port.as_mut())
    else {
        panic!("the source catalog did not report an owned table");
    };
    let picked = port
        .register_native_transfer_sql_file(destination.clone())
        .unwrap();
    assert_eq!(picked.display_name, "reviewed-output.sql");
    let mut request = NativeSqlFileTransferRequest {
        source: TransferEndpoint {
            explicit_scope: false,
            connection_id: catalog.choice.connection_id,
            table: catalog.choice.table.unwrap(),
            identity: catalog.identity,
            sql_scope: catalog.sql_scope,
        },
        destination: picked,
        dialect: None,
        database: None,
        schema: None,
        encoding: NativeSqlFileEncoding::Utf8Bom,
        compression: NativeSqlFileCompression::None,
        mode: NativeSqlFileMode::StructureAndData,
        options: Default::default(),
        tables: vec![
            NativeSqlFileTableMapping {
                source_table: "records".into(),
                target_table: "copied_records".into(),
                columns: None,
                source_selection: datazen_ui_api::native_transfer_scope::SourceSelection {
                    predicate: Some(datazen_ui_api::native_transfer_scope::Predicate {
                        logic: datazen_ui_api::FilterConnector::And,
                        filters: vec![datazen_ui_api::native_transfer_scope::Condition {
                            column: "id".into(),
                            operator: datazen_ui_api::FilterOperator::Ne,
                            value: serde_json::json!(3),
                        }],
                    }),
                    recordset: Some(datazen_ui_api::native_transfer_scope::Recordset {
                        order_by: Some("id".into()),
                        limit: Some(2),
                        ..Default::default()
                    }),
                },
            },
            NativeSqlFileTableMapping {
                source_table: "stats".into(),
                target_table: "copied_stats".into(),
                columns: Some(vec![
                    ("id".into(), "id".into()),
                    ("title".into(), "display_title".into()),
                    ("amount".into(), "amount".into()),
                ]),
                source_selection: Default::default(),
            },
        ],
        reviewed_schema: None,
    };
    assert!(!port.begin_job(AdapterJob::RunNativeTransferSqlFile {
        epoch: 2,
        request: request.clone()
    }));
    let mut other = adapter.open_native_transfer_window_port().unwrap();
    assert!(!other.begin_job(AdapterJob::ReviewNativeTransferSqlFile {
        epoch: 2,
        request: request.clone()
    }));
    let mut sync = adapter.open_native_sync_window_port().unwrap();
    assert!(sync
        .register_native_transfer_sql_file(destination.clone())
        .is_err());

    let mut invalid = request.clone();
    invalid.options.batch_size = 0;
    assert!(port.begin_job(AdapterJob::ReviewNativeTransferSqlFile {
        epoch: 101,
        request: invalid,
    }));
    assert!(matches!(answer(port.as_mut()),
        AdapterDelivery::NativeTransferSqlFileReviewed { epoch: 101, result: Err(message) }
        if message.contains("batchSize")));
    let mut destructive = request.clone();
    destructive.options.write_mode = NativeSqlFileWriteMode::DropCreateInsert;
    assert!(port.begin_job(AdapterJob::ReviewNativeTransferSqlFile {
        epoch: 102,
        request: destructive,
    }));
    assert!(matches!(answer(port.as_mut()),
        AdapterDelivery::NativeTransferSqlFileReviewed { epoch: 102, result: Err(message) }
        if message.contains("Confirm")));

    let mut duplicate_target = request.clone();
    duplicate_target.tables[1].target_table = "COPIED_RECORDS".into();
    assert!(port.begin_job(AdapterJob::ReviewNativeTransferSqlFile {
        epoch: 103,
        request: duplicate_target,
    }));
    assert!(matches!(answer(port.as_mut()),
        AdapterDelivery::NativeTransferSqlFileReviewed { epoch: 103, result: Err(message) }
        if message.contains("different output table")));
    let mut missing_table = request.clone();
    missing_table.tables[1].source_table = "missing".into();
    assert!(port.begin_job(AdapterJob::ReviewNativeTransferSqlFile {
        epoch: 104,
        request: missing_table,
    }));
    assert!(matches!(answer(port.as_mut()),
        AdapterDelivery::NativeTransferSqlFileReviewed { epoch: 104, result: Err(message) }
        if message.contains("no longer available")));

    let mut empty_mapping = request.clone();
    empty_mapping.tables[1].columns = Some(Vec::new());
    assert!(port.begin_job(AdapterJob::ReviewNativeTransferSqlFile {
        epoch: 107,
        request: empty_mapping,
    }));
    assert!(matches!(answer(port.as_mut()),
        AdapterDelivery::NativeTransferSqlFileReviewed { epoch: 107, result: Err(message) }
        if message.contains("column mappings")));

    let reviewed = select_review(port.as_mut(), 3, &request);
    assert_eq!(reviewed.tables[0].source_selection.estimated_rows, Some(2));
    assert!(reviewed.tables[0]
        .source_selection
        .predicate
        .as_deref()
        .is_some_and(|sql| sql.contains('?')));
    assert!(reviewed.tables[0]
        .source_selection
        .recordset
        .as_deref()
        .is_some_and(|sql| sql.contains("LIMIT")));
    assert!(reviewed
        .statements
        .iter()
        .any(|ddl| ddl.contains("copied_records")));
    assert!(reviewed
        .statements
        .iter()
        .any(|ddl| ddl.contains("copied_stats")));
    let mut dismissed = request.clone();
    dismissed.reviewed_schema = Some(reviewed.fingerprint);
    port.discard_native_transfer_sql_file_review();
    assert!(!port.begin_job(AdapterJob::RunNativeTransferSqlFile {
        epoch: 4,
        request: dismissed
    }));
    assert_eq!(
        std::fs::read(&destination).unwrap(),
        b"pre-existing destination"
    );
    assert!(!scratch.path().join("migration-runs.json").exists());

    let reviewed = select_review(port.as_mut(), 5, &request);
    request.reviewed_schema = Some(reviewed.fingerprint);
    let mut replaced_columns = request.clone();
    replaced_columns.tables[1].columns.as_mut().unwrap().pop();
    assert!(!port.begin_job(AdapterJob::RunNativeTransferSqlFile {
        epoch: 6,
        request: replaced_columns
    }));
    let mut broadened = request.clone();
    broadened.tables[0].source_selection = Default::default();
    assert!(!port.begin_job(AdapterJob::RunNativeTransferSqlFile {
        epoch: 6,
        request: broadened,
    }));
    let mut omitted_table = request.clone();
    omitted_table.tables.pop();
    assert!(!port.begin_job(AdapterJob::RunNativeTransferSqlFile {
        epoch: 6,
        request: omitted_table
    }));
    assert!(port.begin_job(AdapterJob::RunNativeTransferSqlFile {
        epoch: 6,
        request: request.clone()
    }));
    assert!(!port.begin_job(AdapterJob::RunNativeTransferSqlFile {
        epoch: 7,
        request: request.clone()
    }));
    match answer(port.as_mut()) {
        AdapterDelivery::NativeTransferSqlFileFinished { epoch: 6, result } => {
            assert_eq!(result, Ok(3))
        }
        _ => panic!("the reviewed SQL worker did not finish"),
    }
    let output = std::fs::read(&destination).unwrap();
    let sql = std::str::from_utf8(output.strip_prefix(b"\xef\xbb\xbf").unwrap()).unwrap();
    assert!(sql.contains("CREATE TABLE") && sql.contains("copied_records"));
    assert!(!sql.contains("outside_scope"));
    let replay_path = scratch.path().join("replay.sqlite");
    std::fs::File::create(&replay_path).unwrap();
    let replay_config: ConnectionConfig = serde_json::from_value(serde_json::json!({
        "id": "replay",
        "name": "Replayed artifact",
        "databaseType": "sqlite",
        "database": replay_path,
    }))
    .unwrap();
    rt.block_on(async {
        let driver = crate::live::host_registry()
            .get(&"sqlite".into())
            .await
            .unwrap();
        let handle = driver.connect(&replay_config).await.unwrap();
        driver.execute(&handle, sql).await.unwrap();
        let result = driver
            .query(&handle, "SELECT note FROM copied_records ORDER BY id")
            .await
            .unwrap();
        let values: Vec<_> = result
            .rows
            .iter()
            .map(|row| match row.first() {
                Some(Some(datazen_driver_api::Value::String(value))) => Some(value.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(values, vec![Some("O'Brien"), Some("café")]);
        let stats = driver
            .query(&handle, "SELECT display_title, amount FROM copied_stats")
            .await
            .unwrap();
        assert_eq!(
            stats.rows,
            vec![vec![
                Some(datazen_driver_api::Value::String("Other table".into())),
                Some(datazen_driver_api::Value::Float(2.5)),
            ]]
        );
        driver.disconnect(handle).await.unwrap();
    });
    assert_eq!(std::fs::read(&source).unwrap(), source_before);
    let history: Vec<MigrationRunRecord> =
        serde_json::from_slice(&std::fs::read(scratch.path().join("migration-runs.json")).unwrap())
            .unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].status, "completed");
    assert!(history[0].target_connection_id.is_none());
    assert_eq!(history[0].selected_count, 2);
    assert_eq!(history[0].committed_count, 2);

    // The first table can be written to the shared staging file. A bad row
    // in the second table must still preserve the published destination.
    rt.block_on(async {
        let driver = crate::live::host_registry()
            .get(&"sqlite".into())
            .await
            .unwrap();
        let handle = driver.connect(&write_config).await.unwrap();
        driver
            .execute(&handle, "UPDATE stats SET amount = 1e999 WHERE id = 10")
            .await
            .unwrap();
        driver.disconnect(handle).await.unwrap();
    });
    request.reviewed_schema = None;
    let reviewed = select_review(port.as_mut(), 105, &request);
    request.reviewed_schema = Some(reviewed.fingerprint);
    assert!(port.begin_job(AdapterJob::RunNativeTransferSqlFile {
        epoch: 106,
        request: request.clone(),
    }));
    assert!(matches!(answer(port.as_mut()),
        AdapterDelivery::NativeTransferSqlFileFinished { epoch: 106, result: Err(message) }
        if message.contains("Could not generate") || message.contains("incomplete")));
    assert_eq!(std::fs::read(&destination).unwrap(), output);

    request.reviewed_schema = None;
    let reviewed = select_review(port.as_mut(), 8, &request);
    request.reviewed_schema = Some(reviewed.fingerprint);
    std::fs::write(&destination, b"destination changed after review").unwrap();
    assert!(port.begin_job(AdapterJob::RunNativeTransferSqlFile { epoch: 9, request }));
    assert!(matches!(answer(port.as_mut()),
        AdapterDelivery::NativeTransferSqlFileFinished { epoch: 9, result: Err(message) }
        if message.contains("changed")));
    assert_eq!(
        std::fs::read(&destination).unwrap(),
        b"destination changed after review"
    );
}
