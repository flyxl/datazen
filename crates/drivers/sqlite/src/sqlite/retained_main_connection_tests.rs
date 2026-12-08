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

#[cfg(all(target_os = "linux", feature = "retained-main-projection"))]
#[tokio::test]
async fn projection_reads_only_ordinary_main_integer_on_the_supplied_handle() {
    use super::super::retained_projection::read_retained_main_integer_column as project;
    let (scratch, _sqlite, driver, handle, pool, _) = fixture().await;
    let (other, _, other_driver, other_handle, other_pool, _) = fixture().await;
    for (db, marker) in [(&scratch, 71_i64), (&other, 92_i64)] {
        let writer = SqlitePoolOptions::new().max_connections(1).connect_with(
            SqliteConnectOptions::new().filename(db.0.join("retained.sqlite"))).await.unwrap();
        sqlx::query("CREATE TABLE main.marker (v INTEGER PRIMARY KEY)").execute(&writer).await.unwrap();
        sqlx::query("INSERT INTO main.marker VALUES (? + 9), (?)")
            .bind(marker).bind(marker).execute(&writer).await.unwrap();
        for ddl in ["CREATE TABLE descending (v INTEGER PRIMARY KEY DESC)",
                    "CREATE TABLE unrow (v INTEGER PRIMARY KEY) WITHOUT ROWID",
                    "CREATE TABLE compounds (v INTEGER, k INTEGER, PRIMARY KEY(v,k))",
                    "CREATE TABLE ordinary (v INTEGER)"] {
            sqlx::query(ddl).execute(&writer).await.unwrap();
        }
        writer.close().await;
    }
    let main_bytes = std::fs::read(scratch.0.join("retained.sqlite")).unwrap();
    let other_bytes = std::fs::read(other.0.join("retained.sqlite")).unwrap();
    let mut conn = pool.acquire().await.unwrap();
    sqlx::query("CREATE TEMP TABLE marker (v INTEGER)").execute(&mut *conn).await.unwrap();
    sqlx::query("INSERT INTO temp.marker VALUES (13)").execute(&mut *conn).await.unwrap();
    sqlx::query("ATTACH DATABASE ? AS other").bind(other.0.join("retained.sqlite").to_str().unwrap())
        .execute(&mut *conn).await.unwrap();
    drop(conn);
    drop(other_pool.acquire().await.unwrap());
    let expected = crate::sqlite_existing_file_identity(&scratch.0.join("retained.sqlite")).unwrap();
    let other_expected = crate::sqlite_existing_file_identity(&other.0.join("retained.sqlite")).unwrap();
    wait_idle(&pool).await;
    let proof = crate::preflight_retained_main_integer_column(&driver, &handle, "marker", "v", 2, &expected).await.unwrap();
    // Success means the only original pool checkout is already available.
    // Do not wait, retry, or ask for a replacement before the guarded read.
    assert_eq!(pool.num_idle(), 1);
    assert_eq!(project(&driver, &handle, "marker", "v", 2, &proof).await.unwrap(), [Some(71), Some(80)]);
    // Two complete commands on the only retained connection, with no
    // caller-side await/yield/retry between read completion and admission.
    assert_eq!(pool.num_idle(),1);
    let second = crate::preflight_retained_main_integer_column(&driver,&handle,"marker","v",1,&expected).await.unwrap();
    assert_eq!(project(&driver,&handle,"marker","v",1,&second).await.unwrap(),[Some(71)]);
    assert_eq!(pool.num_idle(),1);
    wait_idle(&other_pool).await;
    let other_proof = crate::preflight_retained_main_integer_column(
        &other_driver, &other_handle, "marker", "v", 1, &other_expected).await.unwrap();
    assert_eq!(other_pool.num_idle(), 1);
    assert_eq!(project(&other_driver, &other_handle, "marker", "v", 1, &other_proof).await.unwrap(), [Some(92)]);
    wait_idle(&other_pool).await;
    assert!(project(&other_driver, &other_handle, "marker", "v", 1, &proof).await.is_err());
    // A mismatch permanently revoked the reused proof above. Use a fresh,
    // genuinely established proof for the original recipe safety checks.
    wait_idle(&pool).await;
    let proof = crate::preflight_retained_main_integer_column(&driver, &handle, "marker", "v", 2, &expected).await.unwrap();
    for (table, col, n) in [("other.marker","v",1), ("marker","absent",1),
                             ("report","id",1),("search","body",1),("marker","v",257), ("descending","v",1), ("unrow","v",1), ("compounds","v",1), ("ordinary","v",1)] {
        wait_idle(&pool).await;
        assert!(project(&driver, &handle, table, col, n, &proof).await.is_err());
    }
    assert_eq!(std::fs::read(scratch.0.join("retained.sqlite")).unwrap(), main_bytes);
    assert_eq!(std::fs::read(other.0.join("retained.sqlite")).unwrap(), other_bytes);
    driver.disconnect(handle).await.unwrap();
    other_driver.disconnect(other_handle).await.unwrap();
}

#[cfg(all(target_os = "linux", feature = "retained-main-projection"))]
#[tokio::test]
async fn projection_rejects_writable_handle_even_for_a_pure_read() {
    let (scratch, sqlite, driver, handle, readonly_pool, _) = fixture().await;
    readonly_pool.close().await;
    let path = scratch.0.join("retained.sqlite");
    let writable = SqlitePoolOptions::new().max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(&path)).await.unwrap();
    sqlx::query("CREATE TABLE marker (id INTEGER PRIMARY KEY)").execute(&writable).await.unwrap();
    sqlite.pools.write().await.insert(handle.id.clone(), writable.clone());
    wait_idle(&writable).await;
    let before = std::fs::read(&path).unwrap();
    let expected = crate::sqlite_existing_file_identity(&path).unwrap();
    assert!(matches!(crate::preflight_retained_main_integer_column(
        &driver, &handle, "marker", "id", 1, &expected).await, Err(DriverError::NotSupported(_))));
    assert_eq!(std::fs::read(&path).unwrap(), before);
    driver.disconnect(handle).await.unwrap();
}

#[cfg(all(target_os = "linux", feature = "retained-main-projection"))]
async fn replacement(scratch: &Scratch) -> PathBuf {
    let substitute = scratch.0.join("substitute.sqlite");
    let seed = SqlitePoolOptions::new().max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(&substitute).create_if_missing(true))
        .await.unwrap();
    sqlx::query(&format!("CREATE TABLE main.{} (id INTEGER PRIMARY KEY)", quote_ident("sqlite", TABLE)))
        .execute(&seed).await.unwrap();
    sqlx::query(&format!("INSERT INTO main.{} VALUES (987654)", quote_ident("sqlite", TABLE)))
        .execute(&seed).await.unwrap();
    seed.close().await;
    substitute
}

#[cfg(all(target_os = "linux", feature = "retained-main-projection"))]
#[tokio::test]
async fn projection_rejects_name_replacement_after_check_and_real_pool_churn() {
    let (scratch, _sqlite, driver, handle, pool, opens) = fixture().await;
    let original = scratch.0.join("retained.sqlite");
    let expected = crate::sqlite_existing_file_identity(&original).unwrap();
    let substitute = replacement(&scratch).await;
    drop(pool.acquire().await.unwrap());
    wait_idle(&pool).await;
    let proof = crate::preflight_retained_main_integer_column(&driver, &handle, TABLE, "id", 3, &expected).await.unwrap();
    let previous = scratch.0.join("original.sqlite");
    std::fs::rename(&original, &previous).unwrap();
    std::fs::rename(substitute, &original).unwrap();
    let first = pool.acquire().await.unwrap();
    first.close().await.unwrap();
    let mut reopened = pool.acquire().await.unwrap();
    let observed: i64 = sqlx::query_scalar(&format!("SELECT id FROM main.{}", quote_ident("sqlite", TABLE)))
        .fetch_one(&mut *reopened).await.unwrap();
    assert_eq!(observed, 987654, "real pool opened the substituted file");
    drop(reopened);
    wait_idle(&pool).await;
    assert_eq!(opens.load(Ordering::Relaxed), 2);
    assert!(crate::read_retained_main_integer_column(&driver, &handle, TABLE, "id", 3, &proof).await.is_err());
    // A fresh proof cannot accept an actual new VFS object merely because
    // the host's original identity and pool ID have stayed unchanged.
    assert!(crate::preflight_retained_main_integer_column(&driver, &handle, TABLE, "id", 3, &expected).await.is_err());
    driver.disconnect(handle).await.unwrap();
}

#[cfg(all(target_os = "linux", feature = "retained-main-projection"))]
#[tokio::test]
async fn projection_discards_all_rows_on_inflight_rename_aba() {
    let (scratch, _sqlite, driver, handle, pool, _) = fixture().await;
    // Start with two actual source rows before the read-only checkout.
    let original = scratch.0.join("retained.sqlite");
    let writable = SqlitePoolOptions::new().max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(&original)).await.unwrap();
    sqlx::query(&format!("INSERT INTO main.{} VALUES (7),(8)", quote_ident("sqlite", TABLE)))
        .execute(&writable).await.unwrap();
    writable.close().await;
    let before = std::fs::read(&original).unwrap();
    let substitute = replacement(&scratch).await;
    let expected = crate::sqlite_existing_file_identity(&original).unwrap();
    drop(pool.acquire().await.unwrap());
    wait_idle(&pool).await;
    let proof = crate::preflight_retained_main_integer_column(&driver, &handle, TABLE, "id", 3, &expected).await.unwrap();
    wait_idle(&pool).await;
    let mut hit = false;
    let result = crate::sqlite::retained_projection::read_guarded(
        &driver, &handle, TABLE, "id", 3, &proof, || {
            assert!(!hit, "fail closed at the first observed step boundary");
            hit = true;
            let parked = scratch.0.join("parked.sqlite");
            std::fs::rename(&original, &parked).unwrap();
            std::fs::rename(&substitute, &original).unwrap();
            std::fs::rename(&original, &substitute).unwrap();
            std::fs::rename(&parked, &original).unwrap();
        },
    ).await;
    assert!(hit, "the external namespace change was injected after real sqlite3_step");
    assert!(result.is_err(), "even an ABA immediately back to the original must discard every row");
    assert!(!proof.still_current());
    assert_eq!(std::fs::read(&original).unwrap(), before);
    driver.disconnect(handle).await.unwrap();
}

#[cfg(all(target_os = "linux", feature = "retained-main-projection"))]
#[tokio::test]
async fn projection_named_integer_columns_preserve_order_and_null_and_refuse_dynamic_text() {
    let (scratch, _sqlite, driver, handle, pool, _) = fixture().await;
    let original = scratch.0.join("retained.sqlite");
    let writable = SqlitePoolOptions::new().max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(&original)).await.unwrap();
    for sql in [
        "CREATE TABLE report_metric (id INTEGER PRIMARY KEY, total INTEGER, fees INTEGER, label TEXT)",
        "INSERT INTO report_metric VALUES(3,-5,2,'third'),(1,123,NULL,'first'),(2,'not numeric',0,'second')",
    ] {
        sqlx::query(sql).execute(&writable).await.unwrap();
    }
    writable.close().await;
    let before = std::fs::read(&original).unwrap();
    let expected = crate::sqlite_existing_file_identity(&original).unwrap();
    drop(pool.acquire().await.unwrap());
    wait_idle(&pool).await;
    let proof = crate::preflight_retained_main_integer_projection(
        &driver, &handle, "report_metric", "id", &["fees","total"], 1, &expected,
    ).await.unwrap();
    wait_idle(&pool).await;
    let rows = crate::read_retained_main_integer_projection(
        &driver, &handle, "report_metric", "id", &["fees","total"], 1, &proof,
    ).await.unwrap();
    assert_eq!(rows, vec![crate::RetainedIntegerRow {primary_key:1, values:vec![None,Some(123)]}]);
    wait_idle(&pool).await;
    assert!(matches!(crate::read_retained_main_integer_projection(
        &driver, &handle, "report_metric", "id", &["fees","total"], 3, &proof,
    ).await, Err(DriverError::NotSupported(_))));
    for columns in [&["label"][..], &["absent"][..], &["fees","FEES"][..], &["id"][..]] {
        wait_idle(&pool).await;
        assert!(matches!(crate::preflight_retained_main_integer_projection(
            &driver, &handle, "report_metric", "id", columns, 3, &expected,
        ).await, Err(DriverError::NotSupported(_))));
    }
    assert_eq!(std::fs::read(&original).unwrap(),before);
    driver.disconnect(handle).await.unwrap();
}

#[cfg(all(target_os = "linux", feature = "retained-main-projection"))]
#[tokio::test]
async fn retained_report_exact_literal_and_typed_rows() {
    use datazen_driver_api::retained_report::{ReportNumber::*, ReportRow, ReportSelect, RetainedReportRead};
    let (scratch, _sqlite, driver, handle, pool, opens) = fixture().await;
    let path=scratch.0.join("retained.sqlite");
    let seed=SqlitePoolOptions::new().max_connections(1).connect_with(SqliteConnectOptions::new().filename(&path)).await.unwrap();
    for sql in [
        "CREATE TABLE metrics(label TEXT, amount)",
        "INSERT INTO metrics VALUES ('zeta',-1.25),('alpha',0)",
        "CREATE TABLE empty(label TEXT, amount INTEGER)",
        "CREATE TABLE bad(label TEXT, amount)",
        "INSERT INTO bad VALUES('good',1),('invalid','no number')",
        "CREATE TABLE generated(label TEXT GENERATED ALWAYS AS ('fallback'), amount INTEGER)",
        "INSERT INTO generated(amount) VALUES(1)",
    ] { sqlx::query(sql).execute(&seed).await.unwrap(); }
    seed.close().await;
    let original=std::fs::read(&path).unwrap();
    let identity=crate::sqlite_existing_file_identity(&path).unwrap();
    drop(pool.acquire().await.unwrap());
    wait_idle(&pool).await;
    let capability=crate::open_retained_report(Arc::clone(&driver),&handle,&identity).await.unwrap();
    wait_idle(&pool).await;
    let literal=ReportRow{label:"报告 'sample'".into(),value:Integer(42)};
    let mut other=handle.clone();
    other.id.push_str("-wrong");
    assert!(capability.read(&other,&ReportSelect::Literal(literal.clone())).await.is_err());
    assert_eq!(capability.read(&handle,&ReportSelect::Literal(literal.clone())).await.unwrap(),vec![literal]);
    let query=|table:&str,label:&str,limit| ReportSelect::Columns{table:table.into(),label:label.into(),value:"amount".into(),limit};
    // The protected path uses try_acquire: a successful read must not
    // report completion while this exact single checkout is still retiring.
    assert_eq!(pool.num_idle(),1);
    assert_eq!(capability.read(&handle,&query("metrics","label",2)).await.unwrap(),vec![
        ReportRow{label:"alpha".into(),value:Integer(0)},ReportRow{label:"zeta".into(),value:Real(-1.25)}]);
    assert_eq!(pool.num_idle(),1);
    assert!(capability.read(&handle,&query("empty","label",1)).await.unwrap().is_empty());
    for refused in [query("bad","label",2),query("report","label",2),query("generated","label",2),
        query("metrics","missing",2),query("metrics","label",257)] {
        wait_idle(&pool).await;
        assert!(capability.read(&handle,&refused).await.is_err());
    }
    assert_eq!(opens.load(Ordering::Relaxed),1);
    assert_eq!(std::fs::read(&path).unwrap(),original);
    let previous=scratch.0.join("old.sqlite");
    std::fs::rename(&path,&previous).unwrap();
    std::fs::copy(&previous,&path).unwrap();
    wait_idle(&pool).await;
    assert!(capability.read(&handle,&query("metrics","label",2)).await.is_err());
    assert_eq!(std::fs::read(&path).unwrap(),original);
    driver.disconnect(handle).await.unwrap();
}

#[cfg(all(target_os = "linux", feature = "retained-main-projection"))]
#[tokio::test]
async fn retained_report_stock_wal_after_ordinary_catalog_on_same_lease() {
    use datazen_driver_api::retained_report::{ReportNumber, ReportRow, ReportSelect};
    use std::os::unix::fs::MetadataExt;
    let dirname = Scratch(std::env::temp_dir().join(uuid::Uuid::new_v4().to_string()));
    std::fs::create_dir(&dirname.0).unwrap();
    let database = dirname.0.join("stock.sqlite");
    std::fs::File::create(&database).unwrap();
    let mut cfg: datazen_driver_api::ConnectionConfig=serde_json::from_value(serde_json::json!({
        "id":"synthetic-wal","name":"Synthetic WAL","databaseType":"sqlite","database":database.to_str().unwrap()
    })).unwrap();
    let driver:Arc<dyn DatabaseDriver>=crate::SqliteFactory.driver();
    let seed=driver.connect(&cfg).await.unwrap();
    driver.execute(&seed,"CREATE TABLE chosen (label TEXT, amount REAL)").await.unwrap();
    driver.execute(&seed,"INSERT INTO chosen VALUES ('fixture', -1.25)").await.unwrap();
    let mode=driver.query(&seed,"PRAGMA journal_mode").await.unwrap();
    assert_eq!(mode.rows[0][0],Some(datazen_driver_api::Value::String("wal".into())));
    // Finish initialization entirely in the writable synthetic seed
    // before measuring either the cold or warm read-only report attempt.
    let checkpoint=driver.query(&seed,"PRAGMA wal_checkpoint(TRUNCATE)").await.unwrap();
    assert_eq!(checkpoint.rows[0][0],Some(datazen_driver_api::Value::Integer(0)));
    driver.disconnect(seed).await.unwrap();
    cfg.read_only=true;
    let handle=driver.connect(&cfg).await.unwrap();
    let (wal,shm)=(database.with_extension("sqlite-wal"),database.with_extension("sqlite-shm"));
    assert!(!wal.exists() && !shm.exists(),"fixture requires cold sidecars before real stock catalog");
    let sqlite=crate::SqliteFactory.driver();
    let pool=sqlite.pools.read().await.get(&handle.pool_id).unwrap().clone();
    let observed=crate::sqlite_existing_file_identity(&database).unwrap();
    wait_idle(&pool).await;
    let cold_bytes=std::fs::read(&database).unwrap();
    assert!(matches!(driver.open_retained_report(&handle,&observed).await,
        Err(DriverError::NotSupported(reason)) if reason==datazen_driver_api::retained_report::SOURCE_NEEDS_INITIALIZATION));
    assert!(!wal.exists()&&!shm.exists(),"report must not initialize cold sidecars");
    assert!(std::fs::read(&database).unwrap()==cold_bytes,"cold refusal changed main bytes");
    wait_idle(&pool).await;
    std::os::unix::fs::symlink(dirname.0.join("not-a-sidecar"),&wal).unwrap();
    assert!(matches!(driver.open_retained_report(&handle,&observed).await,
        Err(DriverError::NotSupported(reason)) if reason!=datazen_driver_api::retained_report::SOURCE_NEEDS_INITIALIZATION));
    assert!(std::fs::symlink_metadata(&wal).unwrap().file_type().is_symlink()&&!shm.exists());
    std::fs::remove_file(&wal).unwrap();
    let catalog=driver.get_tables(&handle,"main",None).await.unwrap();
    assert_eq!(catalog.len(),1,"ordinary stock catalog read must see the real physical table");
    let stat=|p:&std::path::Path| {
        let m=std::fs::symlink_metadata(p).unwrap();
        assert!(m.is_file()&&!m.file_type().is_symlink()&&m.nlink()==1);
        (m.dev(),m.ino(),m.len(),m.mtime(),m.mtime_nsec(),m.ctime(),m.ctime_nsec())
    };
    let warm_sidecars=(stat(&wal),stat(&shm));
    wait_idle(&pool).await;
    let physical_before=std::fs::read(&database).unwrap();
    let port=driver.open_retained_report(&handle,&observed).await.unwrap();
    let output=port.read(&handle,&ReportSelect::Columns{
        table:"chosen".into(),label:"label".into(),value:"amount".into(),limit:3,
    }).await;
    println!("warm WAL: before catalog sidecars absent; after catalog present; retained_result={:?}; stable_existing_sidecars={}",
        output.as_ref().map(Vec::len),warm_sidecars==(stat(&wal),stat(&shm)));
    assert_eq!(output.unwrap(),vec![ReportRow{label:"fixture".into(),value:ReportNumber::Real(-1.25)}]);
    assert_eq!(warm_sidecars,(stat(&wal),stat(&shm)));
    let catalog=driver.get_tables(&handle,"main",None).await.unwrap();
    assert_eq!(catalog.len(),1);
    assert!(std::fs::read(&database).unwrap()==physical_before,"retained report changed main bytes");
    driver.disconnect(handle).await.unwrap();
}

#[cfg(all(target_os = "linux", feature = "retained-main-projection"))]
#[tokio::test]
async fn retained_table_receipt_preserves_shape_and_i64_and_detects_replacement() {
    use datazen_driver_api::retained_report::IntegerReportProjection;
    let (scratch, _, driver, handle, pool, opens) = fixture().await;
    let path = scratch.0.join("retained.sqlite");
    let writer = SqlitePoolOptions::new().max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(&path)).await.unwrap();
    for sql in [
        "CREATE TABLE metric (id INTEGER PRIMARY KEY, total INTEGER, fees INTEGER)",
        "INSERT INTO metric VALUES(1,9223372036854775807,NULL),(2,NULL,-9223372036854775808)",
    ] { sqlx::query(sql).execute(&writer).await.unwrap(); }
    writer.close().await;
    drop(pool.acquire().await.unwrap());
    wait_idle(&pool).await;
    let source = driver.retain_report_source(&handle,"main").await.unwrap();
    let reader = source.open(&handle).await.unwrap();
    let plan = IntegerReportProjection { table:"metric".into(), primary_key:"id".into(),
        additional:vec!["fees".into(),"total".into()], limit:2 };
    let receipt = reader.read_integer_table(&handle,&plan).await.unwrap();
    assert_eq!(receipt.table.columns, ["id","fees","total"]);
    assert_eq!(receipt.table.rows, [vec![Some(1),None,Some(i64::MAX)],vec![Some(2),Some(i64::MIN),None]]);
    assert_eq!(opens.load(Ordering::Relaxed),1);
    assert!(receipt.reader.still_current());
    std::fs::rename(&path,scratch.0.join("parked.sqlite")).unwrap();
    assert!(!receipt.reader.still_current());
    driver.disconnect(handle).await.unwrap();
}

#[cfg(all(target_os = "linux", feature = "retained-main-projection"))]
#[tokio::test]
async fn retained_scalar_exact_values_budgets_and_replacement() {
    use datazen_driver_api::retained_report::{ReportScalar::*, ScalarReportProjection};
    let (scratch, _, driver, handle, pool, opens) = fixture().await;
    let path = scratch.0.join("retained.sqlite");
    let writer = SqlitePoolOptions::new().max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(&path)).await.unwrap();
    for sql in [
        "CREATE TABLE metric(id INTEGER PRIMARY KEY, a, b, c)",
        "INSERT INTO metric VALUES(2,-9223372036854775808,NULL,''),(1,9223372036854775807,'表'||char(0)||'x',-0.25)",
        "CREATE TABLE empty(id INTEGER PRIMARY KEY, a)",
        "CREATE TABLE bad(id INTEGER PRIMARY KEY, blob_value, invalid_utf8, nonfinite, long_text)",
        "INSERT INTO bad VALUES(1,x'00',cast(x'80' as text),1e999,printf('%.*c',4097,'x'))",
        "CREATE TABLE bulk(id INTEGER PRIMARY KEY,a)",
        "WITH RECURSIVE ids(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM ids WHERE n<16) INSERT INTO bulk SELECT n,printf('%.*c',4096,'x') FROM ids",
    ] { sqlx::query(sql).execute(&writer).await.unwrap(); }
    writer.close().await;
    drop(pool.acquire().await.unwrap());
    wait_idle(&pool).await;
    let source = driver.retain_report_source(&handle,"main").await.unwrap();
    let plan = |table:&str, names:&[&str], limit| ScalarReportProjection {
        table:table.into(), primary_key:"id".into(),
        additional:names.iter().map(|s| (*s).to_owned()).collect(), limit,
    };
    // Unsupported row contents are irrelevant to a metadata-only preview.
    let metadata = source.open(&handle).await.unwrap();
    assert_eq!(metadata.preview_scalar_columns(&handle,&plan("bad",&["blob_value","invalid_utf8"],1))
        .await.unwrap(),["id","blob_value","invalid_utf8"]);
    wait_idle(&pool).await;
    assert!(metadata.preview_scalar_columns(&handle,&plan("metric",&["missing"],2)).await.is_err());
    let mut accepted = None;
    for (table, names, limit, ok) in [
        ("metric",vec!["c","a","b"],2,true),
        ("empty",vec!["a"],1,true),
        ("bulk",vec!["a"],15,true),
        ("bulk",vec!["a"],16,false),
        ("bad",vec!["blob_value"],1,false),
        ("bad",vec!["invalid_utf8"],1,false),
        ("bad",vec!["nonfinite"],1,false),
        ("bad",vec!["long_text"],1,false),
        ("metric",vec!["a"],257,false),
        ("metric",vec!["missing"],2,false),
    ] {
        wait_idle(&pool).await;
        let reader = source.open(&handle).await.unwrap();
        let result = reader.read_scalar_table(&handle,&plan(table,&names,limit)).await;
        assert_eq!(result.is_ok(),ok,"{table} {names:?} {limit}");
        if let Ok(receipt) = result {
            match table {
                "metric" => {
                    assert_eq!(receipt.table.columns,["id","c","a","b"]);
                    assert_eq!(receipt.table.rows,[
                        vec![Integer(1),Real(-0.25),Integer(i64::MAX),Text("表\0x".into())],
                        vec![Integer(2),Text("".into()),Integer(i64::MIN),Null],
                    ]);
                    accepted = Some(receipt.reader);
                }
                "empty" => {
                    assert_eq!(receipt.table.columns,["id","a"]);
                    assert!(receipt.table.rows.is_empty());
                }
                "bulk" => assert_eq!(receipt.table.rows.len(),15),
                _ => unreachable!(),
            }
        }
    }
    let accepted = accepted.unwrap();
    assert!(accepted.still_current());
    let reader = source.open(&handle).await.unwrap();
    std::fs::rename(&path,scratch.0.join("parked.sqlite")).unwrap();
    assert!(!accepted.still_current());
    assert!(reader.preview_scalar_columns(&handle,&plan("metric",&["a"],2)).await.is_err());
    assert!(reader.read_scalar_table(&handle,&plan("metric",&["a"],2)).await.is_err());
    assert_eq!(opens.load(Ordering::Relaxed),1);
    driver.disconnect(handle).await.unwrap();
}
