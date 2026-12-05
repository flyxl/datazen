use super::*;
use datazen_driver_api::schema_objects::quote_ident;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

const TABLE: &str = "main.表\"'); --";
const DEADLINE: Duration = Duration::from_secs(2);

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn fixture() -> (Scratch, Arc<SqliteDriver>, Arc<dyn DatabaseDriver>,
                       ConnectionHandle, sqlx::SqlitePool, Arc<AtomicUsize>) {
    let scratch = Scratch(std::env::temp_dir().join(uuid::Uuid::new_v4().to_string()));
    std::fs::create_dir(&scratch.0).unwrap();
    let path = scratch.0.join("retained.sqlite");
    let options = SqliteConnectOptions::new().filename(&path);
    let seed = SqlitePoolOptions::new().max_connections(1)
        .connect_with(options.clone().create_if_missing(true)).await.unwrap();
    // A real schema object with the pragma's name must not intercept the check.
    for sql in [
        format!("CREATE TABLE main.{} (id INTEGER PRIMARY KEY)", quote_ident("sqlite", TABLE)),
        "CREATE TABLE main.pragma_table_list (id INTEGER)".into(),
        "CREATE VIEW main.report AS SELECT 1 AS id".into(),
        "CREATE VIRTUAL TABLE main.search USING fts5(body)".into(),
    ] {
        sqlx::query(&sql).execute(&seed).await.unwrap();
    }
    seed.close().await;

    // Use a real SQLx pool with a deterministic empty idle queue and count
    // every physical open. The fixture alone omits background replenishment.
    let opens = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&opens);
    let pool = SqlitePoolOptions::new().max_connections(1).min_connections(0)
        .after_connect(move |_, _| {
            count.fetch_add(1, Ordering::Relaxed);
            Box::pin(async { Ok(()) })
        })
        .connect_lazy_with(options.read_only(true));
    let sqlite = crate::SqliteFactory.driver();
    let driver: Arc<dyn DatabaseDriver> = sqlite.clone();
    let id = uuid::Uuid::new_v4().to_string();
    let handle = ConnectionHandle { id: id.clone(), pool_id: id.clone() };
    sqlite.pools.write().await.insert(id, pool.clone());
    (scratch, sqlite, driver, handle, pool, opens)
}

async fn wait_idle(pool: &sqlx::SqlitePool) {
    tokio::time::timeout(DEADLINE, async {
        while pool.num_idle() != 1 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }).await.unwrap();
}

#[tokio::test]
async fn empty_and_busy_retained_admission_never_open_or_wait_for_a_replacement() {
    let (_scratch, _sqlite, driver, handle, pool, opens) = fixture().await;
    let check = || async {
        let result = tokio::time::timeout(DEADLINE, begin_exact_main_readonly(&driver, &handle, TABLE))
            .await.expect("retained admission cannot wait for the pool");
        assert!(matches!(result, Err(DriverError::PoolExhausted)));
    };

    check().await;
    assert_eq!(opens.load(Ordering::Relaxed), 0, "empty pool was not reopened");
    assert_eq!(pool.size(), 0);

    // Only an ordinary SQLx acquire may open the connection.
    let connection = pool.acquire().await.unwrap();
    assert_eq!(opens.load(Ordering::Relaxed), 1);
    check().await;
    assert_eq!(opens.load(Ordering::Relaxed), 1, "busy pool did not open again");

    // Now simulate loss of the only physical connection after use.
    connection.close().await.unwrap();
    check().await;
    assert_eq!(opens.load(Ordering::Relaxed), 1);
    assert_eq!(pool.size(), 0);
    driver.disconnect(handle).await.unwrap();
}

#[tokio::test]
async fn named_pragma_checks_literal_main_and_borrows_the_actual_idle_connection() {
    let (_scratch, _sqlite, driver, handle, pool, opens) = fixture().await;
    let mut connection = pool.acquire().await.unwrap();
    sqlx::query(&format!("CREATE TEMP TABLE {} (id INTEGER, other TEXT)", quote_ident("sqlite", TABLE)))
        .execute(&mut *connection).await.unwrap();
    sqlx::query("CREATE TEMP TABLE temp_only (value INTEGER)")
        .execute(&mut *connection).await.unwrap();
    sqlx::query("INSERT INTO temp.temp_only VALUES (42)")
        .execute(&mut *connection).await.unwrap();
    drop(connection);
    wait_idle(&pool).await;

    let (_, mut tx) = begin_exact_main_readonly(&driver, &handle, TABLE).await.unwrap();
    // TEMP belongs to this exact SQLite connection, not to the file or pool.
    let marker: i64 = sqlx::query_scalar("SELECT value FROM temp.temp_only")
        .fetch_one(&mut *tx).await.unwrap();
    assert_eq!(marker, 42);
    assert_eq!(pool.num_idle(), 0);
    tx.rollback().await.unwrap();

    for table in ["temp_only", "MAIN.表\"'); --", "report", "search", "search_data", "missing"] {
        // SQLx returns a dropped borrowed socket asynchronously. Test readiness,
        // not retries of the retained path.
        wait_idle(&pool).await;
        assert!(matches!(begin_exact_main_readonly(&driver, &handle, table).await,
            Err(DriverError::NotSupported(_))), "should refuse {table}");
    }
    assert_eq!(opens.load(Ordering::Relaxed), 1);
    driver.disconnect(handle).await.unwrap();
}

#[tokio::test]
async fn constant_select_prepares_on_exact_retained_physically_readonly_main() {
    use libsqlite3_sys as sqlite;
    let (_scratch, _sqlite, driver, handle, pool, opens) = fixture().await;
    let mut idle = pool.acquire().await.unwrap();
    let physical_pointer = {
        let mut locked = idle.lock_handle().await.unwrap();
        locked.as_raw_handle().as_ptr() as usize
    };
    drop(idle);
    wait_idle(&pool).await;

    // This is the existing table-specific path. The constant statement is
    // prepared only inside its test, not accepted by the helper's API.
    let (_, mut tx) = tokio::time::timeout(DEADLINE, begin_exact_main_readonly(&driver, &handle, TABLE))
        .await.unwrap().unwrap();
    assert_eq!(pool.num_idle(), 0);
    {
        let mut locked = tx.lock_handle().await.unwrap();
        let raw = locked.as_raw_handle().as_ptr();
        assert_eq!(raw as usize, physical_pointer);
        const INPUT: &std::ffi::CStr = c"SELECT 42";
        let mut statement = std::ptr::null_mut();
        let mut tail = std::ptr::null();
        // SAFETY: the SQLx handle lock excludes its connection worker. INPUT
        // is a fixed NUL-terminated literal; both raw outputs are valid out
        // pointers and we finalize any returned statement before unlocking.
        let (main_readonly, code, prepared, readonly, idle_stmt, exact_tail, columns, finalized) = unsafe {
            let mode = sqlite::sqlite3_db_readonly(raw, c"main".as_ptr());
            let code = sqlite::sqlite3_prepare_v3(
                raw, INPUT.as_ptr(), -1, sqlite::SQLITE_PREPARE_NO_VTAB as u32,
                &mut statement, &mut tail,
            );
            let exact_tail = tail == INPUT.as_ptr().add(INPUT.to_bytes().len());
            if statement.is_null() {
                (mode, code, false, false, false, exact_tail, 0, None)
            } else {
                let readonly = sqlite::sqlite3_stmt_readonly(statement) == 1;
                let idle_stmt = sqlite::sqlite3_stmt_busy(statement) == 0;
                let columns = sqlite::sqlite3_column_count(statement);
                // No sqlite3_step, no SQL dispatch, no result publication.
                let finalized = sqlite::sqlite3_finalize(statement);
                (mode, code, true, readonly, idle_stmt, exact_tail, columns, Some(finalized))
            }
        };
        assert_eq!(main_readonly, 1);
        assert_eq!(code, sqlite::SQLITE_OK);
        assert!(prepared && readonly && idle_stmt && exact_tail);
        assert_eq!(columns, 1);
        assert_eq!(finalized, Some(sqlite::SQLITE_OK));
    }
    tx.rollback().await.unwrap();
    wait_idle(&pool).await;
    assert_eq!(opens.load(Ordering::Relaxed), 1, "the proof must not reopen a socket");
    driver.disconnect(handle).await.unwrap();
}

#[tokio::test]
async fn constant_read_and_progress_interrupt_finish_on_exact_retained_lease() {
    use libsqlite3_sys as sqlite;
    // Both inputs are compile-time test literals. The C code below never
    // receives anything from the editor, database contents, or a test option.
    const ONE: &std::ffi::CStr = c"SELECT 42";
    const BOUNDED: &std::ffi::CStr = c"WITH RECURSIVE a(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM a WHERE x<10000) SELECT sum(x) FROM a";
    const TICKS: usize = 32;

    let (_scratch, _sqlite, driver, handle, pool, opens) = fixture().await;
    let mut idle = pool.acquire().await.unwrap();
    let anchor = idle.lock_handle().await.unwrap().as_raw_handle().as_ptr() as usize;
    drop(idle);
    wait_idle(&pool).await;
    let (_, mut tx) = begin_exact_main_readonly(&driver, &handle, TABLE).await.unwrap();
    assert_eq!(pool.num_idle(), 0);
    {
        let mut locked = tx.lock_handle().await.unwrap();
        let raw = locked.as_raw_handle().as_ptr();
        assert_eq!(raw as usize, anchor);
        // SAFETY: SQLx owns this physical connection and its lock excludes
        // the worker. The database name is a static C string.
        assert_eq!(unsafe { sqlite::sqlite3_db_readonly(raw, c"main".as_ptr()) }, 1);

        let ticks = Arc::new(AtomicUsize::new(0));
        let progress = Arc::clone(&ticks);
        // Callback touches nothing except an atomic; returning false stops
        // this VM. This is not a user cancellation or timeout contract.
        locked.set_progress_handler(1, move || progress.fetch_add(1, Ordering::Relaxed) + 1 < TICKS);
        let interrupted = {
            let mut statement = std::ptr::null_mut();
            let mut tail = std::ptr::null();
            // SAFETY: as above, with live output pointers, constant SQL and
            // no await while a statement exists. Finalize before unlocking.
            unsafe {
                let prepared = sqlite::sqlite3_prepare_v3(
                    raw, BOUNDED.as_ptr(), -1, sqlite::SQLITE_PREPARE_NO_VTAB,
                    &mut statement, &mut tail,
                );
                let exact = tail == BOUNDED.as_ptr().add(BOUNDED.to_bytes().len());
                let readonly = !statement.is_null() && sqlite::sqlite3_stmt_readonly(statement) == 1;
                let step = (prepared == sqlite::SQLITE_OK && exact && readonly)
                    .then(|| sqlite::sqlite3_step(statement));
                let finalized = (!statement.is_null()).then(|| sqlite::sqlite3_finalize(statement));
                (prepared, exact, readonly, step, finalized)
            }
        };
        locked.remove_progress_handler();
        assert_eq!(interrupted, (sqlite::SQLITE_OK, true, true,
            Some(sqlite::SQLITE_INTERRUPT), Some(sqlite::SQLITE_INTERRUPT)));
        assert_eq!(ticks.load(Ordering::Relaxed), TICKS);
    }
    tx.rollback().await.unwrap();
    wait_idle(&pool).await;

    // An independent post-rollback borrow proves the same resource can still
    // read after removing the handler, rather than silently reopening it.
    let (_, mut next) = begin_exact_main_readonly(&driver, &handle, TABLE).await.unwrap();
    {
        let mut locked = next.lock_handle().await.unwrap();
        let raw = locked.as_raw_handle().as_ptr();
        assert_eq!(raw as usize, anchor);
        let mut statement = std::ptr::null_mut();
        let mut tail = std::ptr::null();
        // SAFETY: the lock is held, input and outputs are valid, and the C
        // statement is finalized before assertions or unlocking.
        let terminal = unsafe {
            let mode = sqlite::sqlite3_db_readonly(raw, c"main".as_ptr());
            let prepared = sqlite::sqlite3_prepare_v3(
                raw, ONE.as_ptr(), -1, sqlite::SQLITE_PREPARE_NO_VTAB,
                &mut statement, &mut tail,
            );
            let exact = tail == ONE.as_ptr().add(ONE.to_bytes().len());
            let readonly = !statement.is_null() && sqlite::sqlite3_stmt_readonly(statement) == 1;
            let row = (prepared == sqlite::SQLITE_OK && exact && readonly)
                .then(|| sqlite::sqlite3_step(statement));
            let result = (row == Some(sqlite::SQLITE_ROW))
                .then(|| (sqlite::sqlite3_column_type(statement, 0), sqlite::sqlite3_column_int64(statement, 0)));
            let done = (row == Some(sqlite::SQLITE_ROW)).then(|| sqlite::sqlite3_step(statement));
            let finalized = (!statement.is_null()).then(|| sqlite::sqlite3_finalize(statement));
            (mode, prepared, exact, readonly, row, result, done, finalized)
        };
        assert_eq!(terminal, (1, sqlite::SQLITE_OK, true, true, Some(sqlite::SQLITE_ROW),
            Some((sqlite::SQLITE_INTEGER, 42)), Some(sqlite::SQLITE_DONE), Some(sqlite::SQLITE_OK)));
    }
    next.rollback().await.unwrap();
    wait_idle(&pool).await;
    assert_eq!(opens.load(Ordering::Relaxed), 1);
    driver.disconnect(handle).await.unwrap();
}

#[tokio::test]
async fn explicit_pool_close_retires_exact_lease_and_owned_progress_state() {
    struct CallbackDrop(Arc<AtomicUsize>);
    impl CallbackDrop {
        fn should_continue(&self) -> bool { true }
    }
    impl Drop for CallbackDrop {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    let (_scratch, _sqlite, driver, handle, pool, opens) = fixture().await;
    let mut initial = pool.acquire().await.unwrap();
    let first = initial.lock_handle().await.unwrap().as_raw_handle().as_ptr() as usize;
    drop(initial);
    wait_idle(&pool).await;

    // Unlike the table reader's owned Transaction, hold the PoolConnection
    // directly so the contaminated physical resource can be explicitly closed.
    let mut retiring = pool.try_acquire().expect("borrow the pre-opened idle connection");
    let callbacks_dropped = Arc::new(AtomicUsize::new(0));
    {
        let mut locked = retiring.lock_handle().await.unwrap();
        let raw = locked.as_raw_handle().as_ptr();
        assert_eq!(raw as usize, first);
        // SAFETY: the SQLx lock excludes its worker; static alias and valid handle.
        assert_eq!(unsafe { libsqlite3_sys::sqlite3_db_readonly(raw, c"main".as_ptr()) }, 1);
        let capture = CallbackDrop(Arc::clone(&callbacks_dropped));
        locked.set_progress_handler(10, move || capture.should_continue());
    }
    assert_eq!(callbacks_dropped.load(Ordering::Relaxed), 0);
    assert_eq!(pool.num_idle(), 0);
    // Intentionally do not remove the safe SQLx handler. Close—not close_on_drop
    // or detach alone—waits for shutdown and the connection's Drop cleanup.
    // No authored SQL, direct authorizer, raw callback userdata or execution.
    retiring.close().await.unwrap();
    assert_eq!(callbacks_dropped.load(Ordering::Relaxed), 1);
    assert_eq!(pool.num_idle(), 0);
    assert_eq!(pool.size(), 0);
    assert_eq!(opens.load(Ordering::Relaxed), 1, "the retired lease was not reopened");
    driver.disconnect(handle).await.unwrap();
}
