use super::*;
use sqlx::{sqlite::SqliteJournalMode, ConnectOptions, Connection, SqliteConnection};
use std::{
    ffi::{c_char, c_void, CStr},
    path::PathBuf,
    sync::Mutex,
};

const RAW: &str = "Case.表\"Probe";
const QUOTED: &str = r#""Case.表""Probe""#;
const SOURCE: &str = r#"main."Case.表""Probe""#;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("datazen-sqlite-executor-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn options(&self) -> SqliteConnectOptions {
        SqliteConnectOptions::new().filename(self.0.join("fixture.sqlite"))
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(Duration::ZERO)
            .optimize_on_close(false, None)
    }

    async fn setup(&self) -> SqliteConnection {
        let mut conn = self.options().connect().await.unwrap();
        for ddl in [
            "CREATE TABLE parent (id INTEGER PRIMARY KEY)".into(),
            format!("CREATE TABLE {SOURCE} (a INTEGER REFERENCES parent(id), b TEXT, marker INTEGER,                 generated INTEGER GENERATED ALWAYS AS (marker + 1), PRIMARY KEY(b,a), CHECK(marker >= 0))"),
            format!("CREATE INDEX main.partial_marker ON {QUOTED}(marker) WHERE marker > 0"),
            format!("CREATE TABLE child (a INTEGER, b TEXT, FOREIGN KEY(b,a) REFERENCES {QUOTED}(b,a))"),
            format!("CREATE VIEW main.fixture_view AS SELECT marker FROM {QUOTED}"),
            format!("CREATE TRIGGER main.fixture_trigger AFTER INSERT ON {QUOTED} BEGIN SELECT 1; END"),
        ] {
            sqlx::query(&ddl).execute(&mut conn).await.unwrap();
        }
        conn
    }

    async fn driver_pool(&self) -> (SqliteDriver, ConnectionHandle, SqlitePool) {
        let pool = SqlitePoolOptions::new().max_connections(1)
            .connect_with(self.options().create_if_missing(false)).await.unwrap();
        let driver = SqliteDriver::new();
        let handle = ConnectionHandle { id: "fixture".into(), pool_id: "fixture".into() };
        driver.pools.write().await.insert(handle.pool_id.clone(), pool.clone());
        (driver, handle, pool)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

type Trace = Mutex<Vec<String>>;
unsafe extern "C" fn statement_trace(kind: u32, context: *mut c_void, _: *mut c_void, sql: *mut c_void) -> i32 {
    if kind == libsqlite3_sys::SQLITE_TRACE_STMT as u32 && !context.is_null() && !sql.is_null() {
        // SAFETY: the recorder owns a raw Arc while this callback is
        // registered, and SQLite supplies a NUL-terminated statement string.
        let trace = unsafe { &*context.cast::<Trace>() };
        let sql = unsafe { CStr::from_ptr(sql.cast::<c_char>()) };
        if let Ok(mut output) = trace.lock() {
            output.push(sql.to_string_lossy().into_owned());
        }
    }
    0
}

async fn record(pool: &SqlitePool, trace: &Arc<Trace>) -> *const Trace {
    let raw = Arc::into_raw(Arc::clone(trace));
    let mut conn = pool.acquire().await.unwrap();
    let mut locked = conn.lock_handle().await.unwrap();
    // SAFETY: acquired fixture connection is locked during registration;
    // the callback's dedicated raw Arc lasts until pool closes.
    let result = unsafe { libsqlite3_sys::sqlite3_trace_v2(
        locked.as_raw_handle().as_ptr(), libsqlite3_sys::SQLITE_TRACE_STMT as u32,
        Some(statement_trace), raw.cast_mut().cast(),
    ) };
    assert_eq!(result, libsqlite3_sys::SQLITE_OK);
    raw
}

#[tokio::test]
async fn default_schema_preserves_exact_reads_and_matches_retained_schema() {
    let fixture = Fixture::new();
    let mut retained = fixture.setup().await;
    let (driver, handle, pool) = fixture.driver_pool().await;
    let trace: Arc<Trace> = Arc::default();
    let raw = record(&pool, &trace).await;
    let default = driver.get_table_schema(&handle, RAW, "main", None).await.unwrap();
    let default_sql = std::mem::take(&mut *trace.lock().unwrap());
    let mut tx = retained.begin().await.unwrap();
    let exact = schema::get_table_schema_on(&driver, &mut read_executor::ReadExecutor::Retained(&mut tx),
        RAW, &schema::ReadCatalog::resolve("main")).await.unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(default, exact);
    assert_eq!(default.primary_keys, ["b", "a"]);
    assert!(default.indexes.iter().any(|index| index.name == "partial_marker"));
    assert_eq!(default.foreign_keys.len(), 1);
    for blocker in ["generated", "Partial index", "Trigger", "View", "foreign key referencing"] {
        assert!(default.table_options.migration_blockers.iter().any(|reported| reported.contains(blocker)),
            "missing expected blocker: {blocker}");
    }

    // Eight fixed reads, two per index, one incoming-FK lookup per catalog table.
    assert_eq!(default_sql.len(), 8 + 2 * default.indexes.len() + 3, "{default_sql:?}");
    assert!(default_sql[0].contains("sqlite_master"));
    assert!(default_sql[1].contains("table_xinfo"));
    assert!(default_sql[2].contains("index_list"));
    assert!(default_sql.iter().all(|sql| !["pragma_table_list", "BEGIN", "ROLLBACK", "COMMIT"]
        .iter().any(|extra| sql.contains(extra))));
    assert!(driver.get_table_schema(&handle, "missing", "main", None).await.unwrap().columns.is_empty());
    assert!(driver.get_table_schema(&handle, RAW, "main", Some("public")).await.is_err());

    driver.disconnect(handle).await.unwrap();
    pool.close().await;
    // SAFETY: the traced pool is fully closed; SQLite can no longer call it.
    drop(unsafe { Arc::from_raw(raw) });
    retained.close().await.unwrap();
}

fn normalized(mut result: MultiQueryResult) -> serde_json::Value {
    result.total_time_ms = 0;
    for statement in &mut result.results {
        statement.execution_time_ms = 0;
    }
    serde_json::to_value(result).unwrap()
}

#[tokio::test]
async fn default_batch_preserves_framing_limits_failure_and_verified_nulls() {
    let fixture = Fixture::new();
    let mut retained = fixture.setup().await;
    let (driver, handle, _) = fixture.driver_pool().await;
    sqlx::query("CREATE TABLE typed (absent TEXT, empty_text TEXT, zero INTEGER, blob BLOB)")
        .execute(&mut retained).await.unwrap();
    sqlx::query("INSERT INTO typed VALUES (NULL, '', 0, x'ff')").execute(&mut retained).await.unwrap();
    let sql = "SELECT absent, empty_text, zero, blob FROM typed; SELECT 'one;two' AS literal";
    for track in [false, true] {
        let mut tx = retained.begin().await.unwrap();
        let default = driver.query_multi_with_null_provenance(&handle, sql, Some(1), track).await.unwrap();
        let exact = SqliteDriver::query_multi_on(&mut read_executor::ReadExecutor::Retained(&mut tx),
            sql, Some(1), track).await.unwrap();
        tx.rollback().await.unwrap();
        assert_eq!(default.results.len(), 2);
        assert_eq!(default.results[0].rows, [vec![
            if track { Some(Value::Null) } else { None },
            Some(Value::String(String::new())), Some(Value::Integer(0)), Some(Value::Bytes(vec![255])),
        ]]);
        assert!(default.results.iter().all(|statement| statement.truncated));
        assert_eq!(normalized(default), normalized(exact));
    }
    let plain = driver.execute_command(&handle, "query",
        serde_json::json!({"sql": "SELECT absent, empty_text, zero, blob FROM typed"}))
        .await.unwrap();
    assert!(plain.data["results"][0].get(VERIFIED_SQL_NULLS).is_none());
    let confirmed = driver.execute_command(&handle, "query",
        serde_json::json!({"sql": "SELECT absent, empty_text, zero, blob FROM typed", VERIFIED_SQL_NULLS: true}))
        .await.unwrap();
    assert_eq!(confirmed.data["results"][0][VERIFIED_SQL_NULLS],
        serde_json::json!([[true, false, false, false]]));
    assert_eq!(plain.data["results"][0]["rows"], confirmed.data["results"][0]["rows"]);

    for bad in ["SELECT 1; SELECT missing_column", "SELECT 1; SELECT 'unterminated"] {
        let mut tx = retained.begin().await.unwrap();
        let default = driver.query_multi_with_null_provenance(&handle, bad, None, false).await.unwrap_err();
        let exact = SqliteDriver::query_multi_on(&mut read_executor::ReadExecutor::Retained(&mut tx),
            bad, None, false).await.unwrap_err();
        tx.rollback().await.unwrap();
        assert_eq!(default.to_string(), exact.to_string());
        if bad.contains("missing_column") {
            assert!(default.to_string().contains("[SELECT missing_column]"));
        }
    }
    let absent = ConnectionHandle { id: "missing".into(), pool_id: "missing".into() };
    assert!(matches!(driver.query_multi_with_null_provenance(&absent, sql, None, false).await,
        Err(DriverError::ConnectionFailed(_))));
    driver.disconnect(handle).await.unwrap();
    retained.close().await.unwrap();
}

#[tokio::test]
async fn same_retained_executor_preserves_original_schema_count_and_page_across_ddl() {
    let fixture = Fixture::new();
    let mut ddl = fixture.setup().await;
    sqlx::query(&format!("INSERT INTO {SOURCE}(a,b,marker) VALUES (NULL,'old',7)"))
        .execute(&mut ddl).await.unwrap();
    let mut reader = fixture.options().create_if_missing(false).connect().await.unwrap();
    sqlx::query(&format!("CREATE TEMP TABLE {QUOTED} (different TEXT)"))
        .execute(&mut reader).await.unwrap();
    let driver = SqliteDriver::new();
    let mut tx = reader.begin().await.unwrap();
    let mut on = read_executor::ReadExecutor::Retained(&mut tx);
    let before = schema::get_table_schema_on(&driver, &mut on, RAW, &schema::ReadCatalog::resolve("main"))
        .await.unwrap();
    assert_eq!(before.columns.iter().map(|col| col.name.as_str()).collect::<Vec<_>>(), ["a", "b", "marker"]);

    // This synthetic replacement deliberately drops the parent key shape;
    // don't let a writer-side FK check reject the intended fixture DDL.
    sqlx::query("PRAGMA foreign_keys = OFF").execute(&mut ddl).await.unwrap();
    let mut replace = ddl.begin().await.unwrap();
    for statement in [format!("DROP TABLE {SOURCE}"), format!("CREATE TABLE {SOURCE} (replacement INTEGER)"),
        format!("INSERT INTO {SOURCE} VALUES (41), (42)")] {
        sqlx::query(&statement).execute(&mut *replace).await.unwrap();
    }
    replace.commit().await.unwrap();
    let replacement: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM {SOURCE}"))
        .fetch_one(&mut ddl).await.unwrap();
    assert_eq!(replacement, 2);

    let sql = format!("SELECT COUNT(*) AS total FROM {SOURCE};         SELECT a,b,marker FROM {SOURCE} ORDER BY marker LIMIT 10 OFFSET 0");
    let old = SqliteDriver::query_multi_on(&mut on, &sql, None, true).await.unwrap();
    let still = schema::get_table_schema_on(&driver, &mut on, RAW, &schema::ReadCatalog::resolve("main"))
        .await.unwrap();
    assert_eq!(before, still);
    assert_eq!(old.results[0].rows, [vec![Some(Value::Integer(1))]]);
    assert_eq!(old.results[1].rows, [vec![
        Some(Value::Null), Some(Value::String("old".into())), Some(Value::Integer(7)),
    ]]);
    tx.rollback().await.unwrap();
    let new = schema::get_table_schema_on(&driver, &mut read_executor::ReadExecutor::Retained(&mut reader),
        RAW, &schema::ReadCatalog::resolve("main")).await.unwrap();
    assert_eq!(new.columns.iter().map(|col| col.name.as_str()).collect::<Vec<_>>(), ["replacement"]);
    reader.close().await.unwrap();
    ddl.close().await.unwrap();
}
