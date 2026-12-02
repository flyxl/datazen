use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use datazen_driver_api::{ConnectionConfig, Value};
use datazen_ui_api::{
    AdapterDelivery, AdapterJob, DesktopAdapter,
    native_database_transfer::{
        Applied, Outcome, PlanRequest, Reply, Request, Reviewed, TableMapping,
    },
    native_transfer::{
        MigrationOperation, NativeSqlFileMode as Mode, NativeSqlFileWriteMode as WriteMode,
        TransferChoice, TransferEndpoint, TransferSide,
    },
};

use crate::{
    live::{LiveAdapter, host_registry},
    store::{FileConnectionRepository, test_support::sqlite_config},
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
    assert!(port.begin_job(AdapterJob::ReadNativeTransfer {
        epoch: 1,
        side,
        choice: TransferChoice {
            connection_id: id.into(),
            table: None
        },
        allow_sql: true,
    }));
    let AdapterDelivery::NativeTransferRead {
        result: Ok(catalog),
        ..
    } = answer(port)
    else {
        panic!("expected catalog")
    };
    TransferEndpoint {
        connection_id: catalog.choice.connection_id,
        table: catalog.choice.table.unwrap_or_default(),
        identity: catalog.identity,
        sql_scope: catalog.sql_scope,
    }
}

#[test]
fn database_transfer_creates_and_copies_multiple_tables_through_detached_port() {
    let mut work = Fixture::new(false);
    let source_file = work.database.path().join("source.sqlite");
    let source_before = std::fs::read(&source_file).unwrap();
    let structure = work.review(work.request(Mode::Structure, WriteMode::Insert, true));
    assert_eq!(structure.statements.len(), 2);
    assert!(structure.tables.is_empty());
    assert!(
        work.target_rows("SELECT name FROM sqlite_schema")
            .is_empty()
    );
    let result = work.apply(&structure, false).unwrap();
    assert!(result.history_saved);
    assert_eq!(result.rows_inserted, 0);
    assert!(
        result
            .tables
            .iter()
            .all(|table| table.outcome == Outcome::Committed)
    );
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
    assert!(
        result
            .tables
            .iter()
            .all(|table| table.outcome == Outcome::Committed)
    );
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
    assert!(
        work.reply()
            .unwrap_err()
            .contains("built-in target data type")
    );
    assert!(
        work.target_rows("SELECT name FROM sqlite_schema")
            .is_empty()
    );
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
        assert!(work.reply().unwrap_err().contains("one CREATE TABLE"), "{invalid}");
        assert!(work.target_rows("SELECT name FROM sqlite_schema").is_empty());
    }
    // A failed review retires any earlier approval for the generated SQL.
    assert!(work.apply(&original, false).unwrap_err().contains("Review the transfer"));
    let mut changed = generated;
    changed.tables[0].ddl_override = Some(
        "CREATE TABLE target_alpha (id INTEGER PRIMARY KEY, memo VARCHAR(42),          marker TEXT DEFAULT 'reviewed', CHECK (memo <> 'blocked'));"
            .into(),
    );
    let cancelled = work.review(changed.clone());
    work.port.discard_native_transfer_confirmation();
    assert!(work.apply(&cancelled, false).unwrap_err().contains("Review the transfer"));
    assert!(work.target_rows("SELECT name FROM sqlite_schema").is_empty());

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
        work.target_rows("SELECT count(*) FROM pragma_table_info('target_beta') WHERE name = 'marker'"),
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
    assert!(
        work.apply(&reviewed, false)
            .unwrap_err()
            .contains("changed")
    );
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
            assert!(
                result
                    .tables
                    .iter()
                    .all(|table| table.outcome == Outcome::NotStarted)
            );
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
    let review =
        work.review(work.request(Mode::StructureAndData, WriteMode::DropCreateInsert, false));
    assert!(review.destructive);
    assert!(
        review
            .statements
            .iter()
            .any(|statement| statement.sql.starts_with("DROP TABLE"))
    );
    assert!(work.apply(&review, false).unwrap_err().contains("Confirm"));
    assert_eq!(
        work.target_rows("SELECT old_value FROM target_alpha"),
        [vec![Some(Value::String("original".into()))]]
    );
    let applied = work.apply(&review, true).unwrap();
    assert!(
        applied
            .tables
            .iter()
            .all(|table| table.outcome == Outcome::Committed)
    );
    assert_eq!(applied.rows_inserted, 3);
}
