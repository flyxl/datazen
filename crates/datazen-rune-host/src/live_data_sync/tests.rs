use super::*;
use crate::{live::LiveAdapter, store::FileConnectionRepository};
use datazen_driver_api::ConnectionConfig;
use datazen_ui_api::ports::TransferPort;
use datazen_ui_api::{
    native_data_sync::TableMappingStatus,
    native_transfer::{NativeSqlScope, TransferChoice, TransferEndpoint, TransferSide},
    AdapterDelivery, AdapterJob, DesktopAdapter,
};
use serde_json::json;

fn answer(port: &mut dyn DesktopAdapter) -> AdapterDelivery {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        for reply in port.poll_jobs() {
            // Apply can publish progress in the same poll as its final reply.
            match reply {
                AdapterDelivery::NativeDataSyncJobProgress { epoch, .. } => assert_eq!(epoch, 2),
                other => return other,
            }
        }
        assert!(
            Instant::now() < deadline,
            "the detached Sync worker did not respond"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn endpoint(
    port: &mut dyn DesktopAdapter,
    side: TransferSide,
    id: &str,
    allow_sql: bool,
    requested_scope: Option<NativeSqlScope>,
) -> TransferEndpoint {
    assert!(port.begin_job(AdapterJob::ReadNativeTransfer {
        epoch: 1,
        side,
        choice: TransferChoice {
            requested_scope,
            connection_id: id.into(),
            table: Some("records".into()),
        },
        allow_sql,
    }));
    let AdapterDelivery::NativeTransferRead {
        epoch: 1, result, ..
    } = answer(port)
    else {
        panic!("unexpected catalog reply");
    };
    let catalog = result.unwrap();
    TransferEndpoint {
        explicit_scope: catalog.choice.requested_scope.is_some(),
        connection_id: catalog.choice.connection_id,
        table: catalog.choice.table.unwrap(),
        identity: catalog.identity,
        sql_scope: catalog.sql_scope,
    }
}

fn request(port: &mut dyn DesktopAdapter, request: Request) -> Result<Response, String> {
    assert!(port.begin_job(AdapterJob::NativeDataSync { epoch: 2, request }));
    let AdapterDelivery::NativeDataSync { epoch: 2, result } = answer(port) else {
        panic!("unexpected Data Sync reply");
    };
    result
}

#[test]
fn formal_detached_sync_compares_exact_rows_and_previews_selected_changes_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let source_path = dir.path().join("source.sqlite");
    let target_path = dir.path().join("target.sqlite");
    let repo =
        Arc::new(FileConnectionRepository::open(&dir.path().join("connections.json")).unwrap());
    let service = ConnectionService::new(repo.clone());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let driver = crate::live::host_registry()
            .get(&"sqlite".into())
            .await
            .unwrap();
        for (id, path, inserts) in [
            (
                "source",
                &source_path,
                "INSERT INTO records VALUES (1, 'same'), (2, 'changed'), (3, 'café')",
            ),
            (
                "target",
                &target_path,
                "INSERT INTO records VALUES (1, 'same'), (2, 'old'), (4, 'delete')",
            ),
        ] {
            std::fs::File::create(path).unwrap();
            let mut config: ConnectionConfig = serde_json::from_value(json!({
                "id": id, "name": id, "databaseType": "sqlite", "database": path,
            }))
            .unwrap();
            let handle = driver.connect(&config).await.unwrap();
            driver
                .execute(
                    &handle,
                    "CREATE TABLE records (id INTEGER PRIMARY KEY, note TEXT NOT NULL)",
                )
                .await
                .unwrap();
            driver.execute(&handle, inserts).await.unwrap();
            driver
                .execute(&handle, "CREATE TABLE blocked (id INTEGER, note TEXT)")
                .await
                .unwrap();
            let only = if id == "source" {
                "source_only"
            } else {
                "target_only"
            };
            driver
                .execute(
                    &handle,
                    &format!("CREATE TABLE {only} (id INTEGER PRIMARY KEY)"),
                )
                .await
                .unwrap();
            driver.disconnect(handle).await.unwrap();
            config.read_only = true;
            service
                .save(&crate::host_connection_scope(), config)
                .await
                .unwrap();
        }
    });
    let source_before = std::fs::read(&source_path).unwrap();
    let target_before = std::fs::read(&target_path).unwrap();
    let adapter = LiveAdapter::with_data_dir(repo, dir.path());
    let mut port = adapter.open_native_sync_window_port().unwrap();
    let mut other = adapter.open_native_sync_window_port().unwrap();
    let mut schema = adapter.open_native_schema_window_port().unwrap();
    assert!(port.supports_native_data_sync());
    assert!(!schema.begin_job(AdapterJob::NativeDataSync {
        epoch: 2,
        request: Request::Discard
    }));
    let source = endpoint(port.as_mut(), TransferSide::Source, "source", false, None);
    let target = endpoint(port.as_mut(), TransferSide::Target, "target", false, None);
    let tables = vec![
        TablePair {
            source_table: "records".into(),
            target_table: "records".into(),
        },
        TablePair {
            source_table: "blocked".into(),
            target_table: "blocked".into(),
        },
    ];
    let Response::InspectedMappings(inspected) = request(
        port.as_mut(),
        Request::InspectMappings {
            source: source.clone(),
            target: target.clone(),
            tables: tables.clone(),
            include_unmapped: false,
        },
    )
    .unwrap() else {
        panic!("unexpected mapping verdicts");
    };
    assert_eq!(
        inspected.iter().map(|row| &row.table).collect::<Vec<_>>(),
        tables.iter().collect::<Vec<_>>()
    );
    assert_eq!(inspected[0].status, TableMappingStatus::Matched);
    assert_eq!(inspected[1].status, TableMappingStatus::Incompatible);
    assert!(inspected[0].incompatible_reason.is_none());
    assert!(inspected[1]
        .incompatible_reason
        .as_deref()
        .is_some_and(|reason| reason.contains("PRIMARY KEY")));
    let Response::InspectedMappings(automatic) = request(
        port.as_mut(),
        Request::InspectMappings {
            source: source.clone(),
            target: target.clone(),
            tables: tables.clone(),
            include_unmapped: true,
        },
    )
    .unwrap() else {
        panic!("expected automatic catalog verdicts")
    };
    assert_eq!(&automatic[..2], inspected.as_slice());
    assert_eq!(
        automatic[2..]
            .iter()
            .map(|row| (
                row.table.source_table.as_str(),
                row.table.target_table.as_str(),
                row.status
            ))
            .collect::<Vec<_>>(),
        [
            ("source_only", "", TableMappingStatus::UnmappedSource),
            ("", "target_only", TableMappingStatus::UnmappedTarget),
        ]
    );
    for invalid in [
        vec![],
        vec![tables[0].clone(); 2],
        vec![tables[0].clone(); 129],
        vec![automatic[2].table.clone()],
        vec![automatic[3].table.clone()],
    ] {
        assert!(request(
            port.as_mut(),
            Request::InspectMappings {
                source: source.clone(),
                target: target.clone(),
                tables: invalid,
                include_unmapped: true,
            },
        )
        .unwrap_err()
        .contains("distinct table pairs"));
    }
    assert!(request(
        port.as_mut(),
        Request::InspectTable {
            source: source.clone(),
            target: target.clone(),
            table: automatic[2].table.clone(),
        },
    )
    .is_err());
    let compare = Request::Compare {
        source: source.clone(),
        target,
        tables: vec![TablePair {
            source_table: "records".into(),
            target_table: "records".into(),
        }],
        scopes: Default::default(),
        options: profile::SyncOptions {
            delete: true,
            ..Default::default()
        },
    };
    let Response::Compared(comparison) = request(port.as_mut(), compare.clone()).unwrap() else {
        panic!("unexpected comparison reply");
    };
    assert_eq!(
        comparison.apply_unavailable.as_deref(),
        Some("SQLite Data Sync is read-only.")
    );
    let table = &comparison.tables[0];
    assert_eq!(
        (table.inserts, table.updates, table.deletes, table.unchanged),
        (1, 1, 1, 1)
    );
    assert_eq!(comparison.default_rows.len(), 2);
    let delete = Request::Page {
        plan: comparison.plan.clone(),
        table: "records".into(),
        offset: 0,
        filter: Some(Operation::Delete),
    };
    assert!(request(other.as_mut(), delete.clone()).is_err());
    let Response::Page(page) = request(port.as_mut(), delete).unwrap() else {
        panic!("unexpected comparison page");
    };
    assert_eq!(page.total, 1);
    assert_eq!(page.rows[0].change.key, vec![json!(4)]);
    assert_eq!(
        page.rows[0].change.target_row.as_ref().unwrap()[1],
        Some(json!("delete"))
    );
    assert!(!page.rows[0].change.selected);
    for invalid in [vec![], vec![comparison.default_rows[0]; 2], vec![usize::MAX]] {
        assert!(request(
            port.as_mut(),
            Request::Preview {
                plan: comparison.plan.clone(),
                rows: invalid,
            },
        )
        .is_err());
    }
    let Response::Page(insert_page) = request(
        port.as_mut(),
        Request::Page {
            plan: comparison.plan.clone(),
            table: "records".into(),
            offset: 0,
            filter: Some(Operation::Insert),
        },
    )
    .unwrap() else {
        panic!("expected sparse insert page");
    };
    assert_eq!(insert_page.total, 1);
    let Response::Preview(sparse) = request(
        port.as_mut(),
        Request::Preview {
            plan: comparison.plan.clone(),
            rows: vec![insert_page.rows[0].id],
        },
    )
    .unwrap() else {
        panic!("expected sparse SQL preview");
    };
    assert_eq!((sparse.inserts, sparse.updates, sparse.deletes), (1, 0, 0));
    assert_eq!(sparse.statements.len(), 1);
    assert!(sparse.statements[0].contains("INSERT"));
    assert!(sparse.statements[0].contains("café"));
    let Response::Preview(preview) = request(
        port.as_mut(),
        Request::Preview {
            plan: comparison.plan.clone(),
            rows: comparison.default_rows.clone(),
        },
    )
    .unwrap() else {
        panic!("unexpected Data Sync SQL preview reply");
    };
    assert_eq!(
        (preview.inserts, preview.updates, preview.deletes),
        (1, 1, 0)
    );
    assert_eq!(preview.statements.len(), 2);
    assert!(preview.statements[0].contains("UPDATE"));
    assert!(preview.statements[1].contains("INSERT"));
    assert!(preview.statements[1].contains("café"));
    let apply = Request::Apply {
        review: preview.review,
        confirm_delete: true,
    };
    assert!(request(other.as_mut(), apply.clone()).is_err());
    assert!(request(port.as_mut(), apply)
        .unwrap_err()
        .contains("read-only"));
    assert!(request(
        port.as_mut(),
        Request::Preview {
            plan: comparison.plan.clone(),
            rows: vec![usize::MAX],
        }
    )
    .is_err());
    assert!(matches!(
        request(port.as_mut(), Request::Discard),
        Ok(Response::Discarded)
    ));
    assert!(request(
        port.as_mut(),
        Request::Preview {
            plan: comparison.plan,
            rows: comparison.default_rows
        }
    )
    .is_err());
    use datazen_ui_api::{
        native_transfer_scope::{Bound, Condition, Predicate, Recordset, SourceSelection},
        FilterConnector, FilterOperator,
    };

    let Request::Compare {
        target,
        tables,
        options,
        ..
    } = &compare
    else {
        unreachable!()
    };
    let Response::Inspected(metadata) = request(
        port.as_mut(),
        Request::InspectTable {
            source: source.clone(),
            target: target.clone(),
            table: tables[0].clone(),
        },
    )
    .unwrap() else {
        panic!("unexpected table metadata");
    };
    assert_eq!(metadata.primary_keys, ["id"]);
    assert_eq!(metadata.columns, ["id", "note"]);
    let scoped_compare = |selection: SourceSelection| Request::Compare {
        source: source.clone(),
        target: target.clone(),
        tables: tables.clone(),
        scopes: [("records".into(), selection)].into(),
        options: options.clone(),
    };
    let row_filter = SourceSelection {
        predicate: Some(Predicate {
            logic: FilterConnector::And,
            filters: vec![Condition {
                column: "note".into(),
                operator: FilterOperator::Ne,
                value: json!("delete"),
            }],
        }),
        recordset: None,
    };
    let range = SourceSelection {
        recordset: Some(Recordset {
            order_by: Some("id".into()),
            end: Some(Bound {
                value: json!(3),
                inclusive: false,
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    let limited = SourceSelection {
        recordset: Some(Recordset {
            limit: Some(3),
            ..Default::default()
        }),
        ..Default::default()
    };
    for (selection, inserts) in [(row_filter, 1), (range, 0), (limited, 1)] {
        let Response::Compared(scoped) = request(port.as_mut(), scoped_compare(selection)).unwrap()
        else {
            panic!("unexpected scoped comparison");
        };
        let table = &scoped.tables[0];
        assert_eq!(
            (table.inserts, table.updates, table.deletes, table.unchanged),
            (inserts, 1, 0, 1)
        );
        let Response::Preview(preview) = request(
            port.as_mut(),
            Request::Preview {
                plan: scoped.plan,
                rows: scoped.default_rows,
            },
        )
        .unwrap() else {
            panic!("unexpected scoped preview");
        };
        assert_eq!(preview.deletes, 0);
        assert!(preview
            .statements
            .iter()
            .all(|statement| !statement.starts_with("DELETE")));
    }
    let note_is = |value: &str| SourceSelection {
        predicate: Some(Predicate {
            logic: FilterConnector::And,
            filters: vec![Condition {
                column: "note".into(),
                operator: FilterOperator::Eq,
                value: json!(value),
            }],
        }),
        recordset: None,
    };
    for (value, inserts, updates, deletes) in [
        ("changed", 0, 1, 0), // The existing target has a different predicate value.
        ("old", 0, 0, 0),     // The source key still exists outside the filter.
        ("delete", 0, 0, 1),  // The matching target key is genuinely absent in source.
    ] {
        let Response::Compared(scoped) =
            request(port.as_mut(), scoped_compare(note_is(value))).unwrap()
        else {
            panic!("unexpected scoped comparison for {value}");
        };
        let table = &scoped.tables[0];
        assert_eq!(
            (table.inserts, table.updates, table.deletes),
            (inserts, updates, deletes),
            "{value}"
        );
    }
    let invalid = SourceSelection {
        recordset: Some(Recordset {
            order_by: Some("note".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    assert!(request(port.as_mut(), scoped_compare(invalid))
        .unwrap_err()
        .contains("invalid"));
    let Request::Compare {
        target,
        tables,
        options,
        ..
    } = compare
    else {
        unreachable!()
    };
    let mut changed = source;
    changed.identity = "changed-file".into();
    assert!(request(
        port.as_mut(),
        Request::Compare {
            source: changed,
            target,
            tables,
            scopes: Default::default(),
            options
        }
    )
    .unwrap_err()
    .contains("identity"));
    assert_eq!(std::fs::read(source_path).unwrap(), source_before);
    assert_eq!(std::fs::read(target_path).unwrap(), target_before);
}

#[test]
#[ignore = "requires an isolated local PostgreSQL Data Sync fixture"]
fn postgres_sync_apply_reads_the_explicit_source_database_and_schema() {
    postgres_scope_case(false);
}

#[test]
#[ignore = "requires a fresh isolated local PostgreSQL Data Sync fixture"]
fn postgres_sync_applies_only_a_sparse_reviewed_selection() {
    postgres_scope_case(true);
}

fn postgres_scope_case(only_insert: bool) {
    let port = std::env::var("DATAZEN_SYNC_SCOPE_TEST_PG_PORT")
        .expect("isolated fixture port")
        .parse::<u16>()
        .expect("TCP port");
    let dir = tempfile::tempdir().unwrap();
    let repo =
        Arc::new(FileConnectionRepository::open(&dir.path().join("connections.json")).unwrap());
    let service = ConnectionService::new(repo.clone());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let driver = crate::live::host_registry().get(&"postgresql".into()).await.unwrap();
        for (id, schema, read_only) in [
            ("source", "public", true),
            ("readonly", "qa_target", true),
            ("target", "qa_target", false),
        ] {
            let config: ConnectionConfig = serde_json::from_value(json!({
                "id": id, "name": id, "databaseType": "postgresql", "database": "datazen_sync_default",
                "schema": schema, "host": "127.0.0.1", "port": port, "username": "datazen_e2e",
                "password": std::env::var("DATAZEN_SYNC_SCOPE_TEST_PG_PASSWORD").ok(),
                "readOnly": read_only
            })).unwrap();
            let handle = driver.connect(&config).await.unwrap();
            let marker = driver.query(&handle, "SELECT marker FROM public.rune_e2e_fixture").await.unwrap();
            assert_eq!(marker.rows, [vec![Some(datazen_driver_api::Value::String("datazen-sync-scope-fixture".into()))]]);
            driver.disconnect(handle).await.unwrap();
            service.save(&crate::host_connection_scope(), config).await.unwrap();
        }
    });

    let adapter = LiveAdapter::with_data_dir(repo, dir.path());
    let mut port = adapter.open_native_sync_window_port().unwrap();
    let scope = NativeSqlScope {
        engine: "postgresql".into(),
        database: "datazen_sync_actual".into(),
        schema: Some("qa_source".into()),
    };
    assert!(port.begin_job(AdapterJob::ReadNativeTransfer {
        epoch: 1,
        side: TransferSide::Target,
        choice: TransferChoice {
            requested_scope: Some(NativeSqlScope {
                engine: "mysql".into(),
                ..scope.clone()
            }),
            connection_id: "target".into(),
            table: None,
        },
        allow_sql: true,
    }));
    assert!(matches!(
        answer(port.as_mut()),
        AdapterDelivery::NativeTransferRead { result: Err(_), .. }
    ));
    let source = endpoint(
        port.as_mut(),
        TransferSide::Source,
        "source",
        true,
        Some(scope),
    );
    let destination = NativeSqlScope {
        engine: "postgresql".into(),
        database: "datazen_sync_destination".into(),
        schema: Some("qa_selected_target".into()),
    };
    let preview_for = |port: &mut dyn DesktopAdapter, target_id, read_only: bool| {
        let target = endpoint(
            port,
            TransferSide::Target,
            target_id,
            true,
            Some(destination.clone()),
        );
        assert_eq!(target.sql_scope.as_ref(), Some(&destination));
        let table = TablePair {
            source_table: "records".into(),
            target_table: "records".into(),
        };
        let Response::InspectedMappings(inspected) = request(
            port,
            Request::InspectMappings {
                source: source.clone(),
                target: target.clone(),
                tables: vec![table.clone()],
                include_unmapped: false,
            },
        )
        .unwrap() else {
            panic!("expected mapping verdict");
        };
        assert_eq!(inspected.len(), 1);
        assert_eq!(inspected[0].table, table);
        assert_eq!(inspected[0].status, TableMappingStatus::Matched);
        assert!(inspected[0].incompatible_reason.is_none());
        let Response::Inspected(metadata) = request(
            port,
            Request::InspectTable {
                source: source.clone(),
                target: target.clone(),
                table: table.clone(),
            },
        )
        .unwrap() else {
            panic!("expected scoped editor metadata");
        };
        assert_eq!(metadata.table, table);
        assert_eq!(metadata.primary_keys, ["id"]);
        assert!(metadata.columns.contains(&"id".to_owned()));
        let Response::Compared(comparison) = request(
            port,
            Request::Compare {
                source: source.clone(),
                target,
                tables: vec![TablePair {
                    source_table: "records".into(),
                    target_table: "records".into(),
                }],
                scopes: Default::default(),
                options: profile::SyncOptions::default(),
            },
        )
        .unwrap() else {
            panic!("expected a comparison");
        };
        if read_only {
            assert!(comparison
                .apply_unavailable
                .as_deref()
                .is_some_and(|reason| reason.contains("read-only")));
        } else {
            assert_eq!(comparison.apply_unavailable, None);
        }
        let table = &comparison.tables[0];
        assert_eq!((table.inserts, table.updates), (1, 1));
        let rows = if only_insert {
            let Response::Page(page) = request(
                port,
                Request::Page {
                    plan: comparison.plan.clone(),
                    table: "records".into(),
                    offset: 0,
                    filter: Some(Operation::Insert),
                },
            )
            .unwrap() else {
                panic!("expected exact insert page");
            };
            assert_eq!(page.total, 1);
            vec![page.rows[0].id]
        } else {
            comparison.default_rows
        };
        let Response::Preview(preview) = request(
            port,
            Request::Preview {
                plan: comparison.plan,
                rows,
            },
        )
        .unwrap() else {
            panic!("expected a preview");
        };
        assert!(preview
            .statements
            .iter()
            .any(|sql| sql.contains("scoped-insert")));
        assert!(preview.statements.iter().all(|sql| !sql.contains("decoy")));
        if only_insert {
            assert_eq!((preview.inserts, preview.updates, preview.deletes), (1, 0, 0));
            assert_eq!(preview.statements.len(), 1);
            assert!(!preview.statements[0].contains("scoped-update"));
        }
        preview
    };
    let read_only = preview_for(port.as_mut(), "readonly", true);
    assert!(read_only.apply_unavailable.is_some());
    assert!(request(
        port.as_mut(),
        Request::Apply {
            review: read_only.review,
            confirm_delete: false,
        }
    )
    .unwrap_err()
    .contains("read-only"));
    let preview = preview_for(port.as_mut(), "target", false);
    let Response::Applied(applied) = request(
        port.as_mut(),
        Request::Apply {
            review: preview.review,
            confirm_delete: false,
        },
    )
    .unwrap() else {
        panic!("expected an apply result");
    };
    assert_eq!(
        applied.outcome,
        datazen_ui_api::DataSyncExecutionOutcome::Committed,
        "{applied:?}"
    );
    assert_eq!(
        (applied.inserted, applied.updated, applied.deleted),
        if only_insert { (1, 0, 0) } else { (1, 1, 0) }
    );
}

#[test]
fn dropping_an_idle_fixture_finishes_job_store_initialization_and_releases_ownership() {
    let dir = tempfile::tempdir().unwrap();
    let repository =
        Arc::new(FileConnectionRepository::open(&dir.path().join("connections.json")).unwrap());
    drop(LiveAdapter::with_data_dir(repository, dir.path()));

    let mut lock = jobs_lock(dir.path()).expect("fixture job lock");
    let _owner = lock
        .try_write()
        .expect("idle worker released the job store");
    let db = dir.path().join("rune-data-sync-jobs.sqlite");
    assert!(db.metadata().is_ok_and(|meta| meta.len() > 0));
}
