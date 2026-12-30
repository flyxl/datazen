use datazen_ui_api::ports::TransferPort;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use datazen_driver_api::{ConnectionConfig, Value};
use datazen_ui_api::{
    native_database_transfer::{
        Applied, Outcome, PlanRequest, Reply, Request, Reviewed, TableMapping,
    },
    native_transfer::{
        MigrationOperation, NativeSqlFileMode as Mode, NativeSqlFileWriteMode as WriteMode,
        NativeSqlScope, TransferChoice, TransferEndpoint, TransferSide,
    },
    AdapterDelivery, AdapterJob, DesktopAdapter,
};

use crate::{
    live::{host_registry, LiveAdapter},
    store::{test_support::sqlite_config, FileConnectionRepository},
};

use super::ConnectionService;

struct Fixture {
    _adapter: LiveAdapter,
    port: Box<dyn DesktopAdapter>,
    source: TransferEndpoint,
    target: TransferEndpoint,
    target_config: ConnectionConfig,
    database: tempfile::TempDir,
    rt: tokio::runtime::Runtime,
    epoch: u32,
}

impl Fixture {
    fn new(target_read_only: bool) -> Self {
        let database = tempfile::tempdir().unwrap();
        let source = database.path().join("source.sqlite");
        let target = database.path().join("target.sqlite");
        std::fs::File::create(&source).unwrap();
        std::fs::File::create(&target).unwrap();
        let source = sqlite_config("source", Some(source.to_str().unwrap().into()));
        let target = sqlite_config("target", Some(target.to_str().unwrap().into()));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let repo = Arc::new(
            FileConnectionRepository::open(&database.path().join("connections.json")).unwrap(),
        );
        rt.block_on(async {
            let service = ConnectionService::new(repo.clone());
            let driver = host_registry().get(&"sqlite".into()).await.unwrap();
            let opened = driver.connect(&source).await.unwrap();
            for sql in [
                "CREATE TABLE alpha (id INTEGER PRIMARY KEY, memo TEXT)",
                "INSERT INTO alpha VALUES (1, 'a'), (2, 'b')",
                "CREATE TABLE beta (id INTEGER PRIMARY KEY, memo TEXT)",
                "INSERT INTO beta VALUES (3, 'c')",
            ] {
                driver.execute(&opened, sql).await.unwrap();
            }
            driver.disconnect(opened).await.unwrap();
            let mut config = source;
            config.read_only = true;
            service
                .save(&crate::host_connection_scope(), config)
                .await
                .unwrap();
            let mut config = target.clone();
            config.read_only = target_read_only;
            service
                .save(&crate::host_connection_scope(), config)
                .await
                .unwrap();
        });
        let adapter = LiveAdapter::with_data_dir(repo, database.path());
        let mut port = adapter.open_native_transfer_window_port().unwrap();
        assert!(port.supports_native_database_transfer());
        let source = catalog(port.as_mut(), "source", TransferSide::Source);
        let target_scope = catalog(port.as_mut(), "target", TransferSide::Target);
        Self {
            _adapter: adapter,
            port,
            source,
            target: target_scope,
            target_config: target,
            rt,
            database,
            epoch: 1,
        }
    }

    fn request(&self, mode: Mode, write_mode: WriteMode, create_new: bool) -> PlanRequest {
        PlanRequest {
            source: self.source.clone(),
            target: self.target.clone(),
            tables: ["alpha", "beta"]
                .into_iter()
                .map(|name| TableMapping {
                    source_table: name.into(),
                    target_table: format!("target_{name}"),
                    create_new,
                    columns: None,
                    target_type_overrides: Vec::new(),
                    ddl_override: None,
                    source_selection: Default::default(),
                })
                .collect(),
            mode,
            write_mode,
            batch_size: 1,
            stop_on_error: true,
            use_target_default_collation: false,
        }
    }

    fn start(&mut self, request: Request) {
        self.epoch += 1;
        assert!(self.port.begin_job(AdapterJob::NativeDatabaseTransfer {
            epoch: self.epoch,
            request
        }));
    }

    fn reply(&mut self) -> Result<Reply, String> {
        let AdapterDelivery::NativeDatabaseTransfer { epoch, result } = answer(self.port.as_mut())
        else {
            panic!("unexpected delivery")
        };
        assert_eq!(epoch, self.epoch);
        result
    }

    fn review(&mut self, request: PlanRequest) -> Reviewed {
        self.start(Request::Review(request));
        let Reply::Reviewed(review) = self.reply().unwrap() else {
            panic!("expected review")
        };
        review
    }

    fn apply(&mut self, review: &Reviewed, confirm: bool) -> Result<Applied, String> {
        self.start(Request::Execute {
            token: review.token.clone(),
            confirm_destructive: confirm,
        });
        match self.reply()? {
            Reply::Applied(result) => Ok(result),
            Reply::Reviewed(_) => panic!("expected execution"),
        }
    }

    fn target_execute(&self, statement: &str) {
        self.rt.block_on(async {
            let driver = host_registry().get(&"sqlite".into()).await.unwrap();
            let target = driver.connect(&self.target_config).await.unwrap();
            driver.execute(&target, statement).await.unwrap();
            driver.disconnect(target).await.unwrap();
        })
    }

    fn target_rows(&self, statement: &str) -> Vec<Vec<Option<Value>>> {
        self.rt.block_on(async {
            let driver = host_registry().get(&"sqlite".into()).await.unwrap();
            let target = driver.connect(&self.target_config).await.unwrap();
            let result = driver.query(&target, statement).await.unwrap();
            driver.disconnect(target).await.unwrap();
            result.rows
        })
    }
}

fn answer(port: &mut dyn DesktopAdapter) -> AdapterDelivery {
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        if let Some(delivery) = port.poll_jobs().pop() {
            return delivery;
        }
        assert!(
            Instant::now() < deadline,
            "the detached transfer worker did not respond"
        );
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn catalog(port: &mut dyn DesktopAdapter, id: &str, side: TransferSide) -> TransferEndpoint {
    let catalog = read_catalog(port, id, side, None).unwrap();
    endpoint(catalog)
}

fn read_catalog(
    port: &mut dyn DesktopAdapter,
    id: &str,
    side: TransferSide,
    requested_scope: Option<NativeSqlScope>,
) -> Result<datazen_ui_api::native_transfer::TransferCatalog, String> {
    assert!(port.begin_job(AdapterJob::ReadNativeTransfer {
        epoch: 1,
        side,
        choice: TransferChoice {
            requested_scope,
            connection_id: id.into(),
            table: None
        },
        allow_sql: true,
    }));
    let AdapterDelivery::NativeTransferRead { result, .. } = answer(port) else {
        panic!("expected catalog")
    };
    result
}

fn endpoint(catalog: datazen_ui_api::native_transfer::TransferCatalog) -> TransferEndpoint {
    TransferEndpoint {
        explicit_scope: catalog.choice.requested_scope.is_some(),
        connection_id: catalog.choice.connection_id,
        table: catalog.choice.table.unwrap_or_default(),
        identity: catalog.identity,
        sql_scope: catalog.sql_scope,
    }
}

fn begin_transfer_request(port: &mut dyn DesktopAdapter, epoch: &mut u32, request: Request) {
    *epoch += 1;
    assert!(port.begin_job(AdapterJob::NativeDatabaseTransfer {
        epoch: *epoch,
        request,
    }));
}

fn receive_transfer_reply(port: &mut dyn DesktopAdapter, epoch: u32) -> Result<Reply, String> {
    let AdapterDelivery::NativeDatabaseTransfer {
        epoch: reply_epoch,
        result,
    } = answer(port)
    else {
        panic!("expected transfer delivery")
    };
    assert_eq!(reply_epoch, epoch);
    result
}

fn request_transfer(
    port: &mut dyn DesktopAdapter,
    epoch: &mut u32,
    request: Request,
) -> Result<Reply, String> {
    begin_transfer_request(port, epoch, request);
    receive_transfer_reply(port, *epoch)
}

fn postgres_rows(port: u16, database: &str, statement: &str) -> Vec<Vec<Option<Value>>> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let config: ConnectionConfig = serde_json::from_value(serde_json::json!({
            "id": "transfer-test-observer",
            "name": "transfer-test-observer",
            "databaseType": "postgresql",
            "database": database,
            "schema": "staging",
            "host": "127.0.0.1",
            "port": port,
            "username": "datazen_e2e",
            "readOnly": true
        }))
        .unwrap();
        let driver = host_registry().get(&"postgresql".into()).await.unwrap();
        let handle = driver.connect(&config).await.unwrap();
        let result = driver.query(&handle, statement).await.unwrap();
        driver.disconnect(handle).await.unwrap();
        result.rows
    })
}

#[test]
#[ignore = "requires an isolated PostgreSQL fixture with the transfer scope marker"]
fn postgres_transfer_writes_only_to_selected_target_database() {
    let pg_port = std::env::var("DATAZEN_TRANSFER_SCOPE_TEST_PG_PORT")
        .unwrap()
        .parse::<u16>()
        .unwrap();
    let root = tempfile::tempdir().unwrap();
    let repo =
        Arc::new(FileConnectionRepository::open(&root.path().join("connections.json")).unwrap());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let service = ConnectionService::new(repo.clone());
        let driver = host_registry().get(&"postgresql".into()).await.unwrap();
        for (id, database, schema, read_only) in [
            ("source", "transfer_source", "public", true),
            ("target", "transfer_default", "staging", false),
            ("readonly", "transfer_default", "staging", true),
        ] {
            let config: ConnectionConfig = serde_json::from_value(serde_json::json!({
                "id": id, "name": id, "databaseType": "postgresql", "database": database,
                "schema": schema, "host": "127.0.0.1", "port": pg_port, "username": "datazen_e2e",
                "readOnly": read_only
            }))
            .unwrap();
            let handle = driver.connect(&config).await.unwrap();
            let marker = driver
                .query(&handle, "SELECT marker FROM public.rune_e2e_fixture")
                .await
                .unwrap();
            assert_eq!(
                marker.rows,
                [vec![Some(Value::String(
                    "datazen-transfer-target-fixture".into()
                ))]]
            );
            if id == "target" {
                for sql in [
                    "CREATE SCHEMA IF NOT EXISTS staging",
                    "DROP TABLE IF EXISTS staging.records CASCADE",
                    "CREATE TABLE staging.records (id integer PRIMARY KEY, payload text NOT NULL)",
                    "INSERT INTO staging.records VALUES (77, 'default-decoy')",
                ] {
                    driver.execute(&handle, sql).await.unwrap();
                }
            }
            driver.disconnect(handle).await.unwrap();
            service
                .save(&crate::host_connection_scope(), config)
                .await
                .unwrap();
        }
        let source: ConnectionConfig = serde_json::from_value(serde_json::json!({
            "id": "fixture-source",
            "name": "fixture-source",
            "databaseType": "postgresql",
            "database": "transfer_source",
            "schema": "public",
            "host": "127.0.0.1",
            "port": pg_port,
            "username": "datazen_e2e",
            "readOnly": false
        }))
        .unwrap();
        let source_handle = driver.connect(&source).await.unwrap();
        for sql in [
            "DROP TABLE IF EXISTS public.records CASCADE",
            "DROP TABLE IF EXISTS public.cancel_records CASCADE",
            "CREATE TABLE public.records (id integer PRIMARY KEY, payload text NOT NULL)",
            "INSERT INTO public.records VALUES (1, 'success-row')",
            "CREATE TABLE public.cancel_records (id integer PRIMARY KEY, payload text NOT NULL)",
            "INSERT INTO public.cancel_records VALUES (1, 'cancel-row')",
        ] {
            driver.execute(&source_handle, sql).await.unwrap();
        }
        driver.disconnect(source_handle).await.unwrap();

        let target: ConnectionConfig = serde_json::from_value(serde_json::json!({
            "id": "fixture-target",
            "name": "fixture-target",
            "databaseType": "postgresql",
            "database": "transfer_selected",
            "schema": "staging",
            "host": "127.0.0.1",
            "port": pg_port,
            "username": "datazen_e2e",
            "readOnly": false
        }))
        .unwrap();
        let target_handle = driver.connect(&target).await.unwrap();
        for sql in [
            "DROP TABLE IF EXISTS staging.records CASCADE",
            "DROP TABLE IF EXISTS staging.cancel_records CASCADE",
            "DROP FUNCTION IF EXISTS public.datazen_transfer_cancel_delay()",
            "CREATE TABLE staging.records (id integer PRIMARY KEY, payload text NOT NULL)",
            "CREATE TABLE staging.cancel_records (id integer PRIMARY KEY, payload text NOT NULL)",
            "CREATE FUNCTION public.datazen_transfer_cancel_delay() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_sleep(2); RETURN NEW; END $$",
            "CREATE TRIGGER datazen_transfer_cancel_delay BEFORE INSERT ON staging.cancel_records FOR EACH ROW EXECUTE FUNCTION public.datazen_transfer_cancel_delay()",
        ] {
            driver.execute(&target_handle, sql).await.unwrap();
        }
        driver.disconnect(target_handle).await.unwrap();
    });
    let adapter = LiveAdapter::with_data_dir(repo, root.path());
    let mut port = adapter.open_native_transfer_window_port().unwrap();
    let source = catalog(port.as_mut(), "source", TransferSide::Source);
    let initial = read_catalog(port.as_mut(), "target", TransferSide::Target, None).unwrap();
    assert!(initial
        .scope_databases
        .iter()
        .any(|database| database == "transfer_selected"));
    assert!(initial.scope_schemas.is_empty());
    let selected = NativeSqlScope {
        engine: "postgresql".into(),
        database: "transfer_selected".into(),
        schema: None,
    };
    let unrelated_schema = NativeSqlScope {
        schema: Some("public".into()),
        ..selected.clone()
    };
    assert!(read_catalog(
        port.as_mut(),
        "target",
        TransferSide::Target,
        Some(unrelated_schema)
    )
    .is_err());
    let readonly = endpoint(
        read_catalog(
            port.as_mut(),
            "readonly",
            TransferSide::Target,
            Some(selected.clone()),
        )
        .unwrap(),
    );
    let target = endpoint(
        read_catalog(
            port.as_mut(),
            "target",
            TransferSide::Target,
            Some(selected),
        )
        .unwrap(),
    );
    let scope = target.sql_scope.as_ref().unwrap();
    assert_eq!(scope.database, "transfer_selected");
    assert_eq!(scope.schema.as_deref(), Some("staging"));
    let mut epoch = 1_u32;
    let plan = |target, source_table: &str, target_table: &str| PlanRequest {
        source: source.clone(),
        target,
        tables: vec![TableMapping {
            source_table: source_table.into(),
            target_table: target_table.into(),
            create_new: false,
            columns: None,
            target_type_overrides: Vec::new(),
            ddl_override: None,
            source_selection: Default::default(),
        }],
        mode: Mode::Data,
        write_mode: WriteMode::Insert,
        batch_size: 1,
        stop_on_error: true,
        use_target_default_collation: false,
    };
    assert!(request_transfer(
        port.as_mut(),
        &mut epoch,
        Request::Review(plan(readonly, "records", "records")),
    )
    .unwrap_err()
    .contains("read-only"));
    let Reply::Reviewed(review) = request_transfer(
        port.as_mut(),
        &mut epoch,
        Request::Review(plan(target.clone(), "records", "records")),
    )
    .unwrap() else {
        panic!("expected reviewed transfer");
    };
    let Reply::Applied(result) = request_transfer(
        port.as_mut(),
        &mut epoch,
        Request::Execute {
            token: review.token,
            confirm_destructive: false,
        },
    )
    .unwrap() else {
        panic!("expected executed transfer");
    };
    assert_eq!(result.rows_inserted, 1, "{result:?}");
    let job = result.job.expect("persisted transfer job details");
    assert_eq!(
        job.state,
        datazen_ui_api::native_database_transfer::TransferJobState::Succeeded
    );
    assert_eq!(job.progress.committed, 1);
    assert_eq!(job.commit_boundaries.len(), 1);
    assert_eq!(job.commit_boundaries[0].stage_id, "data");
    assert!(job.commit_boundaries[0].batch_id.is_some());
    assert!(job.commit_boundaries[0]
        .evidence
        .iter()
        .any(|evidence| evidence == "rows=1"));
    assert_eq!(
        postgres_rows(
            pg_port,
            "transfer_selected",
            "SELECT id, payload FROM staging.records ORDER BY id",
        ),
        [vec![
            Some(Value::Integer(1)),
            Some(Value::String("success-row".into()))
        ]],
    );
    assert_eq!(
        postgres_rows(
            pg_port,
            "transfer_default",
            "SELECT id, payload FROM staging.records ORDER BY id",
        ),
        [vec![
            Some(Value::Integer(77)),
            Some(Value::String("default-decoy".into()))
        ]],
    );

    let Reply::Reviewed(failed_review) = request_transfer(
        port.as_mut(),
        &mut epoch,
        Request::Review(plan(target.clone(), "records", "records")),
    )
    .unwrap() else {
        panic!("expected duplicate-key review");
    };
    let Reply::Applied(failed) = request_transfer(
        port.as_mut(),
        &mut epoch,
        Request::Execute {
            token: failed_review.token,
            confirm_destructive: false,
        },
    )
    .unwrap() else {
        panic!("expected failed transfer job result");
    };
    let failed_job = failed.job.expect("persisted failed transfer job details");
    assert_eq!(
        failed_job.state,
        datazen_ui_api::native_database_transfer::TransferJobState::Failed
    );
    assert_eq!(failed_job.progress.committed, 0);
    assert!(failed_job.commit_boundaries.is_empty());
    assert_eq!(
        postgres_rows(
            pg_port,
            "transfer_selected",
            "SELECT id, payload FROM staging.records ORDER BY id",
        ),
        [vec![
            Some(Value::Integer(1)),
            Some(Value::String("success-row".into()))
        ]],
    );

    let Reply::Reviewed(cancel_review) = request_transfer(
        port.as_mut(),
        &mut epoch,
        Request::Review(plan(target, "cancel_records", "cancel_records")),
    )
    .unwrap() else {
        panic!("expected cancellation review");
    };
    begin_transfer_request(
        port.as_mut(),
        &mut epoch,
        Request::Execute {
            token: cancel_review.token,
            confirm_destructive: false,
        },
    );
    let wait_deadline = Instant::now() + Duration::from_secs(10);
    let mut write_active = false;
    while Instant::now() < wait_deadline {
        // Plan validation also queries cancel_records. Only the BEFORE INSERT
        // trigger sleeps, so wait for that write before requesting cancellation.
        let active = postgres_rows(
            pg_port,
            "transfer_selected",
            "SELECT 1::integer FROM pg_stat_activity
             WHERE pid <> pg_backend_pid() AND datname = 'transfer_selected'
               AND state = 'active' AND wait_event = 'PgSleep'
               AND query ILIKE '%INSERT%cancel_records%'
             LIMIT 1",
        );
        if !active.is_empty() {
            write_active = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        write_active,
        "the isolated target trigger did not become active"
    );
    assert!(port.cancel_native_database_transfer());
    let Reply::Applied(cancelled) = receive_transfer_reply(port.as_mut(), epoch).unwrap() else {
        panic!("expected cancelled transfer result");
    };
    let cancelled_job = cancelled
        .job
        .expect("persisted cancelled transfer job details");
    assert_eq!(
        cancelled_job.state,
        datazen_ui_api::native_database_transfer::TransferJobState::Cancelled
    );
    assert!(cancelled_job.cancel_requested);
    assert_eq!(cancelled_job.effect_outcome, "notStarted");
    assert_eq!(cancelled_job.progress.read, 1);
    assert_eq!(cancelled_job.progress.attempted, 1);
    assert_eq!(cancelled_job.progress.committed, 0);
    assert!(cancelled_job.commit_boundaries.is_empty());
    assert_eq!(
        cancelled_job.recovery_verdict.as_deref(),
        Some("notExecuted")
    );
    assert_eq!(
        cancelled_job.recovery_reason.as_deref(),
        Some("noCommittedWrites")
    );
    assert!(postgres_rows(
        pg_port,
        "transfer_selected",
        "SELECT id FROM staging.cancel_records ORDER BY id",
    )
    .is_empty());
    assert_eq!(
        postgres_rows(
            pg_port,
            "transfer_source",
            "SELECT id, payload FROM public.cancel_records ORDER BY id",
        ),
        [vec![
            Some(Value::Integer(1)),
            Some(Value::String("cancel-row".into()))
        ]],
    );
}

#[test]
fn database_transfer_creates_and_copies_multiple_tables_through_detached_port() {
    let mut work = Fixture::new(false);
    let source_file = work.database.path().join("source.sqlite");
    let source_before = std::fs::read(&source_file).unwrap();
    let structure = work.review(work.request(Mode::Structure, WriteMode::Insert, true));
    assert_eq!(structure.statements.len(), 2);
    assert!(structure.tables.is_empty());
    assert!(work
        .target_rows("SELECT name FROM sqlite_schema")
        .is_empty());
    let result = work.apply(&structure, false).unwrap();
    let structure_run_id = result.history_run_id.expect("saved structure run");
    assert_eq!(result.rows_inserted, 0);
    assert!(result
        .tables
        .iter()
        .all(|table| table.confirmed_data_rows.is_none()));
    assert!(result
        .tables
        .iter()
        .all(|table| table.outcome == Outcome::Committed));
    assert!(work.target_rows("SELECT * FROM target_alpha").is_empty());
    assert!(work.target_rows("SELECT * FROM target_beta").is_empty());
    assert!(work.apply(&structure, false).is_err());

    let mut both = work.request(Mode::StructureAndData, WriteMode::Insert, true);
    both.tables[0].target_table = "other_alpha".into();
    both.tables[1].target_table = "other_beta".into();
    both.tables[0].columns = Some(vec![
        ("id".into(), "copied_id".into()),
        ("memo".into(), "text".into()),
    ]);
    let review = work.review(both);
    assert_eq!(review.statements.len(), 2);
    assert_eq!(review.tables.len(), 2);
    let result = work.apply(&review, false).unwrap();
    assert_eq!(result.rows_inserted, 3);
    let mut confirmed: Vec<_> = result
        .tables
        .iter()
        .map(|table| (table.target.as_str(), table.confirmed_data_rows))
        .collect();
    confirmed.sort_unstable();
    assert_eq!(
        confirmed,
        [("other_alpha", Some(2)), ("other_beta", Some(1))]
    );
    assert!(result
        .tables
        .iter()
        .all(|table| table.outcome == Outcome::Committed));
    assert_eq!(
        work.target_rows("SELECT copied_id, text FROM other_alpha ORDER BY copied_id"),
        [
            vec![Some(Value::Integer(1)), Some(Value::String("a".into()))],
            vec![Some(Value::Integer(2)), Some(Value::String("b".into()))],
        ]
    );
    assert_eq!(
        work.target_rows("SELECT id FROM other_beta"),
        [vec![Some(Value::Integer(3))]]
    );
    assert_eq!(std::fs::read(&source_file).unwrap(), source_before);

    assert!(work.port.begin_job(AdapterJob::ReadNativeMigrationHistory {
        epoch: 50,
        operation: MigrationOperation::DataTransfer
    }));
    let AdapterDelivery::NativeMigrationHistoryRead {
        result: Ok(rows), ..
    } = answer(work.port.as_mut())
    else {
        panic!("expected transfer history")
    };
    assert_eq!(rows.len(), 2);
    let data_run_id = result.history_run_id.expect("saved structure and data run");
    assert_ne!(data_run_id, structure_run_id);
    assert!(rows.iter().any(|row| row.id == structure_run_id));
    assert!(rows.iter().any(|row| row.id == data_run_id));
    assert!(rows.iter().all(|row| row.selected_count == 2
        && row.committed_count == 2
        && row.outcome == "success"));
}

#[test]
fn database_transfer_applies_a_typed_override_and_rejects_a_column_clause() {
    use datazen_ui_api::native_database_transfer::TargetTypeOverride;

    let mut work = Fixture::new(false);
    let mut request = work.request(Mode::StructureAndData, WriteMode::Insert, true);
    request.tables.truncate(1);
    request.tables[0].columns = Some(vec![
        ("id".into(), "id".into()),
        ("memo".into(), "memo".into()),
    ]);
    request.tables[0].target_type_overrides = vec![TargetTypeOverride {
        source_column: "memo".into(),
        native_type: "TEXT NOT NULL".into(),
    }];
    work.start(Request::Review(request.clone()));
    assert!(work
        .reply()
        .unwrap_err()
        .contains("built-in target data type"));
    assert!(work
        .target_rows("SELECT name FROM sqlite_schema")
        .is_empty());
    request.tables[0].target_type_overrides[0].native_type = "varchar(42)".into();
    let review = work.review(request);
    assert!(review.statements[0].sql.contains("VARCHAR(42)"));
    let result = work.apply(&review, false).unwrap();
    assert_eq!(result.rows_inserted, 2);
    assert_eq!(
        work.target_rows("SELECT type FROM pragma_table_info('target_alpha') WHERE name = 'memo'"),
        [vec![Some(Value::String("VARCHAR(42)".into()))]],
    );
}

#[test]
fn database_transfer_reviews_the_exact_edited_create_before_any_write() {
    let mut work = Fixture::new(false);
    let generated = work.request(Mode::StructureAndData, WriteMode::Insert, true);
    let original = work.review(generated.clone());

    for invalid in [
        "",
        "CREATE TEMP TABLE target_alpha (id INT, memo TEXT)",
        "CREATE TABLE temp.target_alpha (id INT, memo TEXT)",
        "CREATE TABLE target_beta (id INT, memo TEXT)",
        "CREATE TABLE target_alpha (id INT, memo TEXT); DROP TABLE target_beta;",
        "CREATE TABLE target_alpha (id INT, memo TEXT) AS SELECT id, memo FROM elsewhere",
        "CREATE TABLE target_alpha (id INT, memo TEXT REFERENCES other_table)",
    ] {
        let mut changed = generated.clone();
        changed.tables[0].ddl_override = Some(invalid.into());
        work.start(Request::Review(changed));
        assert!(
            work.reply().unwrap_err().contains("one CREATE TABLE"),
            "{invalid}"
        );
        assert!(work
            .target_rows("SELECT name FROM sqlite_schema")
            .is_empty());
    }
    // A failed review retires any earlier approval for the generated SQL.
    assert!(work
        .apply(&original, false)
        .unwrap_err()
        .contains("Review the transfer"));
    let mut changed = generated;
    changed.tables[0].ddl_override = Some(
        "CREATE TABLE target_alpha (id INTEGER PRIMARY KEY, memo VARCHAR(42),          marker TEXT DEFAULT 'reviewed', CHECK (memo <> 'blocked'));"
            .into(),
    );
    let cancelled = work.review(changed.clone());
    work.port.discard_native_transfer_confirmation();
    assert!(work
        .apply(&cancelled, false)
        .unwrap_err()
        .contains("Review the transfer"));
    assert!(work
        .target_rows("SELECT name FROM sqlite_schema")
        .is_empty());

    let reviewed = work.review(changed);
    assert_eq!(reviewed.generated_scope, original.generated_scope);
    let sql = reviewed
        .statements
        .iter()
        .find(|statement| statement.source == "alpha")
        .unwrap();
    assert!(sql.sql.contains("marker TEXT DEFAULT 'reviewed'"));
    let result = work.apply(&reviewed, false).unwrap();
    assert_eq!(result.rows_inserted, 3);
    assert_eq!(
        work.target_rows("SELECT marker FROM target_alpha ORDER BY id"),
        [
            vec![Some(Value::String("reviewed".into()))],
            vec![Some(Value::String("reviewed".into()))],
        ],
    );
    assert_eq!(
        work.target_rows(
            "SELECT count(*) FROM pragma_table_info('target_beta') WHERE name = 'marker'"
        ),
        [vec![Some(Value::Integer(0))]],
    );
}

#[test]
fn database_transfer_rechecks_stale_review_and_honors_cancel_and_rollback() {
    let mut work = Fixture::new(false);
    work.target_execute("CREATE TABLE target_alpha (id INTEGER PRIMARY KEY, memo TEXT)");
    work.target_execute("CREATE TABLE target_beta (id INTEGER PRIMARY KEY, memo TEXT)");
    work.target_execute("INSERT INTO target_alpha VALUES (2, 'existing')");
    let mut request = work.request(Mode::Data, WriteMode::Insert, false);
    let reviewed = work.review(request.clone());
    work.target_execute("ALTER TABLE target_beta ADD COLUMN new_column TEXT");
    assert!(work
        .apply(&reviewed, false)
        .unwrap_err()
        .contains("changed"));
    assert!(work.apply(&reviewed, false).is_err());
    assert!(work.target_rows("SELECT id FROM target_beta").is_empty());

    let reviewed = work.review(request.clone());
    work.start(Request::Execute {
        token: reviewed.token,
        confirm_destructive: false,
    });
    assert!(work.port.cancel_native_database_transfer());
    match work.reply() {
        Err(error) => assert!(error.contains("cancelled")),
        Ok(Reply::Applied(result)) => {
            assert!(result.cancelled);
            assert!(result
                .tables
                .iter()
                .all(|table| table.outcome == Outcome::NotStarted));
        }
        other => panic!("unexpected cancellation outcome {other:?}"),
    };
    assert!(work.target_rows("SELECT id FROM target_beta").is_empty());

    let reviewed = work.review(request.clone());
    let stopped = work.apply(&reviewed, false).unwrap();
    assert_eq!(stopped.tables[0].outcome, Outcome::RolledBack);
    assert_eq!(stopped.tables[1].outcome, Outcome::NotStarted);
    assert_eq!(
        work.target_rows("SELECT id FROM target_alpha"),
        [vec![Some(Value::Integer(2))]]
    );
    request.stop_on_error = false;
    let reviewed = work.review(request);
    let continued = work.apply(&reviewed, false).unwrap();
    assert_eq!(continued.tables[0].outcome, Outcome::RolledBack);
    assert_eq!(continued.tables[1].outcome, Outcome::Committed);
    assert_eq!(
        work.target_rows("SELECT id FROM target_beta"),
        [vec![Some(Value::Integer(3))]]
    );
}

#[test]
fn database_transfer_blocks_read_only_and_requires_destructive_consent() {
    let mut readonly = Fixture::new(true);
    readonly.start(Request::Review(readonly.request(
        Mode::Structure,
        WriteMode::Insert,
        true,
    )));
    assert!(readonly.reply().unwrap_err().contains("read-only"));

    let mut work = Fixture::new(false);
    work.target_execute("CREATE TABLE target_alpha (old_value TEXT)");
    work.target_execute("CREATE TABLE target_beta (old_value TEXT)");
    work.target_execute("INSERT INTO target_alpha VALUES ('original')");
    work.start(Request::Review(work.request(
        Mode::Data,
        WriteMode::TruncateInsert,
        false,
    )));
    assert!(work
        .reply()
        .unwrap_err()
        .contains("does not support Truncate"));
    assert_eq!(
        work.target_rows("SELECT old_value FROM target_alpha").len(),
        1
    );
    let review =
        work.review(work.request(Mode::StructureAndData, WriteMode::DropCreateInsert, false));
    assert!(review.destructive);
    assert!(review
        .statements
        .iter()
        .any(|statement| statement.sql.starts_with("DROP TABLE")));
    assert!(work.apply(&review, false).unwrap_err().contains("Confirm"));
    assert_eq!(
        work.target_rows("SELECT old_value FROM target_alpha"),
        [vec![Some(Value::String("original".into()))]]
    );
    let applied = work.apply(&review, true).unwrap();
    assert!(applied
        .tables
        .iter()
        .all(|table| table.outcome == Outcome::Committed));
    assert_eq!(applied.rows_inserted, 3);
}
