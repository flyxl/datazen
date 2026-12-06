//! Opt-in, typed projection of one ordinary SQLite main table column. Not a
//! user-SQL execution API. Returns a bounded ascending prefix of a verified rowid-alias primary key.
use super::retained_main_connection::{acquire_exact_main, begin_exact_main_on};
use super::retained_projection_identity::ProjectionMainProof;
use datazen_driver_api::{
    schema_objects::{quote_ident, sql_string}, ConnectionHandle, DatabaseDriver, DriverError,
};
use libsqlite3_sys as ffi;
use sqlx::Row;
use std::{ffi::{c_char, c_int, c_void, CStr, CString}, ptr, sync::Arc, time::{Duration, Instant}};

fn refused() -> DriverError {
    DriverError::NotSupported("The retained SQLite projection is unavailable.".into())
}

struct Guard {
    db: *mut ffi::sqlite3,
    stmt: *mut ffi::sqlite3_stmt,
}
impl Drop for Guard {
    fn drop(&mut self) {
        // Both belong to the exclusively locked SQLx connection. No await
        // occurs between registration, statement finalization and removal.
        unsafe {
            ffi::sqlite3_finalize(self.stmt);
            ffi::sqlite3_set_authorizer(self.db, None, ptr::null_mut());
            ffi::sqlite3_progress_handler(self.db, 0, None, ptr::null_mut());
        }
    }
}

struct Scope<'a> { table: &'a [u8], column: &'a [u8], proof: &'a ProjectionMainProof, deadline: Instant }
unsafe extern "C" fn authorize(ctx: *mut c_void, action: c_int, a: *const c_char,
                               b: *const c_char, db: *const c_char, source: *const c_char) -> c_int {
    // SQLite supplies null or NUL-terminated strings; ctx stays alive until
    // the guard removes the callback before the connection lock is released.
    let matches = |s: *const c_char, expected: &[u8]| {
        !s.is_null() && unsafe { CStr::from_ptr(s).to_bytes() } == expected
    };
    if !source.is_null() || ctx.is_null() { return ffi::SQLITE_DENY; }
    let scope = unsafe { &*(ctx as *const Scope<'_>) };
    if !scope.proof.still_current() || Instant::now() >= scope.deadline { return ffi::SQLITE_DENY; }
    match action {
        ffi::SQLITE_SELECT => ffi::SQLITE_OK,
        ffi::SQLITE_READ if matches(a, scope.table) && (matches(b, scope.column) || matches(b, b""))
                            && matches(db, b"main") => ffi::SQLITE_OK,
        _ => ffi::SQLITE_DENY,
    }
}

unsafe extern "C" fn progress(ctx: *mut c_void) -> c_int {
    if ctx.is_null() { return 1; }
    let scope = unsafe { &*(ctx as *const Scope<'_>) };
    i32::from(!scope.proof.still_current() || Instant::now() >= scope.deadline)
}

fn validate_target(table: &str, column: &str, limit: u16) -> Result<(), DriverError> {
    if !(1..=256).contains(&limit) || [table, column].iter().any(|s|
        s.trim().is_empty() || s.len() > 255 || s.contains('\0')) ||
        table.to_ascii_lowercase().starts_with("sqlite_") { return Err(refused()); }
    Ok(())
}

async fn verify_integer_primary_key(
    conn: &mut sqlx::SqliteConnection, table: &str, column: &str,
) -> Result<(), DriverError> {
    let pragma = format!("PRAGMA main.table_xinfo({})", sql_string(table));
    let mut exact = false;
    let mut primary_columns = 0;
    {
        use futures_util::TryStreamExt;
        let mut cols = sqlx::query(&pragma).fetch(&mut *conn);
        while let Some(col) = cols.try_next().await.map_err(|_| refused())? {
            // Never fetch from a generated or virtual column.
            if col.try_get::<i64, _>("hidden").map_err(|_| refused())? != 0 {
                return Err(refused());
            }
            let pk = col.try_get::<i64, _>("pk").map_err(|_| refused())?;
            primary_columns += usize::from(pk != 0);
            if col.try_get::<&str,_>("name").map_err(|_| refused())? == column {
                exact = pk == 1 && col.try_get::<&str,_>("type").map_err(|_| refused())?
                    .eq_ignore_ascii_case("INTEGER");
            }
        }
    }
    let indexes = sqlx::query(&format!("PRAGMA main.index_list({})", sql_string(table)))
        .fetch_all(&mut *conn).await.map_err(|_| refused())?;
    for index in indexes {
        if index.try_get::<&str, _>("origin").map_err(|_| refused())? == "pk" {
            return Err(refused());
        }
    }
    if !exact || primary_columns != 1 { return Err(refused()); }
    Ok(())
}

/// Read only SQLite metadata on the existing physical handle to qualify an
/// explicit Run control. Never prepares the projection or reads its rows.
/// This observation is advisory: execution independently repeats admission.
pub async fn preflight_retained_main_integer_column(
    driver: &Arc<dyn DatabaseDriver>, handle: &ConnectionHandle, table: &str, column: &str,
    limit: u16, expected_identity: &str,
) -> Result<ProjectionMainProof, DriverError> {
    validate_target(table, column, limit)?;
    tokio::time::timeout(Duration::from_millis(500), async {
        let (_, mut connection) = acquire_exact_main(driver, handle).await?;
        let proof = {
            let mut raw = connection.lock_handle().await.map_err(|_| refused())?;
            unsafe { ProjectionMainProof::establish(raw.as_raw_handle().as_ptr(), expected_identity) }
                .ok_or_else(refused)?
        };
        let mut tx = begin_exact_main_on(connection, table).await?;
        verify_integer_primary_key(&mut tx, table, column).await?;
        let current = {
            let mut raw = tx.lock_handle().await.map_err(|_| refused())?;
            unsafe { proof.matches_locked_handle(raw.as_raw_handle().as_ptr()) }
        };
        tx.rollback().await.map_err(|_| refused())?;
        if !current || !proof.still_current() { return Err(refused()); }
        Ok(proof)
    }).await.map_err(|_| refused())?
}

/// Physically read-only canonical retained handle only; never opens another
/// connection. No expressions, predicates, parameters, aliases, or attached
/// databases. Only a single-column INTEGER PRIMARY KEY that aliases rowid
/// is admitted, never a separately indexed primary key or nullable column.
pub async fn read_retained_main_integer_column(
    driver: &Arc<dyn DatabaseDriver>, handle: &ConnectionHandle, table: &str, column: &str,
    limit: u16, proof: &ProjectionMainProof,
) -> Result<Vec<Option<i64>>, DriverError> {
    read_guarded(driver, handle, table, column, limit, proof, || {}).await
}

pub(super) async fn read_guarded(
    driver: &Arc<dyn DatabaseDriver>, handle: &ConnectionHandle, table: &str, column: &str,
    limit: u16, proof: &ProjectionMainProof, mut after_step: impl FnMut(),
) -> Result<Vec<Option<i64>>, DriverError> {
    validate_target(table, column, limit)?;
    let budget = Duration::from_millis(500);
    let deadline = Instant::now() + budget;
    tokio::time::timeout(budget, async {
        if !proof.still_current() { return Err(refused()); }
        let (_, mut connection) = acquire_exact_main(driver, handle).await?;
        {
            let mut raw = connection.lock_handle().await.map_err(|_| refused())?;
            if !unsafe { proof.matches_handle(raw.as_raw_handle().as_ptr()) } { return Err(refused()); }
        }
        let mut tx = begin_exact_main_on(connection, table).await?;
        let result = async {
            verify_integer_primary_key(&mut tx, table, column).await?;
            if Instant::now() >= deadline { return Err(refused()); }
            let sql = CString::new(format!("SELECT {} FROM main.{} ORDER BY {} ASC LIMIT {}",
                quote_ident("sqlite", column), quote_ident("sqlite", table), quote_ident("sqlite", column), limit))
                .map_err(|_| refused())?;
            let mut lock = tx.lock_handle().await.map_err(|_| refused())?;
            let db = lock.as_raw_handle().as_ptr();
            let mut scope = Scope { table: table.as_bytes(), column: column.as_bytes(), proof, deadline };
            // Both callbacks run while this exact raw attachment is locked,
            // and are removed by the guard before releasing the handle.
            let context = (&mut scope as *mut Scope<'_>).cast();
            let result = (|| unsafe {
                if !proof.matches_locked_handle(db) ||
                    ffi::sqlite3_set_authorizer(db, Some(authorize), context) != ffi::SQLITE_OK { return Err(refused()); }
                let mut guard = Guard { db, stmt: ptr::null_mut() };
                ffi::sqlite3_progress_handler(db, 40, Some(progress), context);
                let mut tail = ptr::null();
                let ok = ffi::sqlite3_prepare_v3(db, sql.as_ptr(), -1, ffi::SQLITE_PREPARE_NO_VTAB, &mut guard.stmt, &mut tail);
                let stmt = guard.stmt;
                if !proof.matches_locked_handle(db) || ok != ffi::SQLITE_OK || stmt.is_null() ||
                    tail != sql.as_ptr().add(sql.as_bytes().len()) ||
                    ffi::sqlite3_stmt_readonly(stmt) != 1 ||
                    ffi::sqlite3_bind_parameter_count(stmt) != 0 ||
                    ffi::sqlite3_column_count(stmt) != 1 { return Err(refused()); }
                let mut values = Vec::new();
                loop {
                    if Instant::now() >= deadline || !proof.matches_locked_handle(db) { return Err(refused()); }
                    let step = ffi::sqlite3_step(stmt);
                    after_step();
                    if !proof.matches_locked_handle(db) { return Err(refused()); }
                    match step {
                        ffi::SQLITE_DONE => return Ok(values),
                        ffi::SQLITE_ROW if values.len() < usize::from(limit) => {
                            values.push(match ffi::sqlite3_column_type(stmt, 0) {
                                ffi::SQLITE_INTEGER => Some(ffi::sqlite3_column_int64(stmt, 0)),
                                _ => return Err(refused()),
                            });
                        }
                        _ => return Err(refused()),
                    }
                }
            })();
            result
        }.await;
        tx.rollback().await.map_err(|_| refused())?;
        if !proof.still_current() { return Err(refused()); }
        result
    }).await.map_err(|_| refused())?
}
