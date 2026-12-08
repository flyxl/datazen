//! Opt-in, typed projection of an ordinary SQLite main table. Not a user-SQL
//! execution API. A verified INTEGER PRIMARY KEY determines row order; optional
//! named ordinary INTEGER columns retain their exact values or actual NULLs.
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

struct Scope<'a> { table: &'a [u8], column: &'a [u8], additional: &'a [&'a str], proof: &'a ProjectionMainProof, deadline: Instant }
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
        ffi::SQLITE_READ if matches(a, scope.table) && (matches(b, scope.column) || scope.additional.iter().any(|c| matches(b,c.as_bytes())) || matches(b, b""))
                            && matches(db, b"main") => ffi::SQLITE_OK,
        _ => ffi::SQLITE_DENY,
    }
}

unsafe extern "C" fn progress(ctx: *mut c_void) -> c_int {
    if ctx.is_null() { return 1; }
    let scope = unsafe { &*(ctx as *const Scope<'_>) };
    i32::from(!scope.proof.still_current() || Instant::now() >= scope.deadline)
}

/// Each projected row consists of its exact primary key and one aligned value
/// for each additional column, in requested order.
#[derive(Debug, PartialEq, Eq)]
pub struct RetainedIntegerRow {
    pub primary_key: i64,
    pub values: Vec<Option<i64>>,
}

fn validate_target(table: &str, column: &str, additional: &[&str], limit: u16) -> Result<(), DriverError> {
    if !(1..=256).contains(&limit) || additional.len() > 7 || [table, column].into_iter().chain(additional.iter().copied()).any(|s|
        s.trim().is_empty() || s.len() > 255 || s.contains('\0')) ||
        table.to_ascii_lowercase().starts_with("sqlite_") { return Err(refused()); }
    if additional.iter().enumerate().any(|(i, name)| {
        name.eq_ignore_ascii_case(column) || additional[..i].iter().any(|prev| name.eq_ignore_ascii_case(prev))
    }) { return Err(refused()); }
    Ok(())
}

async fn verify_integer_primary_key(
    conn: &mut sqlx::SqliteConnection, table: &str, column: &str, additional: &[&str], integer_only: bool,
) -> Result<(), DriverError> {
    let pragma = format!("PRAGMA main.table_xinfo({})", sql_string(table));
    let mut exact = false;
    let mut primary_columns = 0;
    let mut checked = vec![false; additional.len()];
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
            let name = col.try_get::<&str,_>("name").map_err(|_| refused())?;
            let is_integer = col.try_get::<&str,_>("type").map_err(|_| refused())?.eq_ignore_ascii_case("INTEGER");
            if name == column { exact = pk == 1 && is_integer; }
            if let Some(index) = additional.iter().position(|candidate| *candidate == name) {
                checked[index] = pk == 0 && (!integer_only || is_integer);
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
    if !exact || primary_columns != 1 || checked.contains(&false) { return Err(refused()); }
    Ok(())
}

/// Read only SQLite metadata on the existing physical handle to qualify an
/// explicit Run control. Never prepares the projection or reads its rows.
/// This observation is advisory: execution independently repeats admission.
pub async fn preflight_retained_main_integer_column(
    driver: &Arc<dyn DatabaseDriver>, handle: &ConnectionHandle, table: &str, column: &str,
    limit: u16, expected_identity: &str,
) -> Result<ProjectionMainProof, DriverError> {
    preflight_retained_main_integer_projection(driver, handle, table, column, &[], limit, expected_identity).await
}

pub async fn preflight_retained_main_integer_projection(
    driver: &Arc<dyn DatabaseDriver>, handle: &ConnectionHandle, table: &str, column: &str,
    additional: &[&str], limit: u16, expected_identity: &str,
) -> Result<ProjectionMainProof, DriverError> {
    validate_target(table, column, additional, limit)?;
    tokio::time::timeout(Duration::from_millis(500), async {
        let (_, mut connection) = acquire_exact_main(driver, handle).await?;
        let proof = {
            let mut raw = connection.lock_handle().await.map_err(|_| refused())?;
            unsafe { ProjectionMainProof::establish(raw.as_raw_handle().as_ptr(), expected_identity) }
                .ok_or_else(refused)?
        };
        // Retain the original pooled checkout so it can be returned
        // deterministically before the paired exact-handle read. Moving it
        // into the transaction only schedules SQLx's drop-based pool return.
        let mut tx = begin_exact_main_on(&mut *connection, table).await?;
        let checked = async {
            verify_integer_primary_key(&mut tx, table, column, additional, true).await?;
            let mut raw = tx.lock_handle().await.map_err(|_| refused())?;
            unsafe { proof.matches_locked_handle(raw.as_raw_handle().as_ptr()) }
                .then_some(()).ok_or_else(refused)
        }.await;
        tx.rollback().await.map_err(|_| refused())?;
        // This borrows no new connection and performs no retry. If the
        // check failed, preserve its refusal after releasing this checkout.
        connection.return_to_pool().await;
        checked?;
        if !proof.still_current() { return Err(refused()); }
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
    limit: u16, proof: &ProjectionMainProof, after_step: impl FnMut(),
) -> Result<Vec<Option<i64>>, DriverError> {
    read_projection_guarded(driver, handle, table, column, &[], limit, proof, false, after_step)
        .await.map(|rows| rows.into_iter().map(|row| Some(row.primary_key)).collect())
}

pub async fn read_retained_main_integer_projection(
    driver: &Arc<dyn DatabaseDriver>, handle: &ConnectionHandle, table: &str, column: &str,
    additional: &[&str], limit: u16, proof: &ProjectionMainProof,
) -> Result<Vec<RetainedIntegerRow>, DriverError> {
    read_projection_guarded(driver, handle, table, column, additional, limit, proof, false, || {}).await
}

pub(super) async fn read_projection_guarded(
    driver: &Arc<dyn DatabaseDriver>, handle: &ConnectionHandle, table: &str, column: &str,
    additional: &[&str], limit: u16, proof: &ProjectionMainProof, require_ready_source: bool, after_step: impl FnMut(),
) -> Result<Vec<RetainedIntegerRow>, DriverError> {
    read_rows_guarded(driver, handle, table, column, additional, limit, proof,
        require_ready_source, true, after_step, |stmt, primary_key| unsafe {
            let cells = (1..=additional.len() as i32).map(|index| match ffi::sqlite3_column_type(stmt, index) {
                ffi::SQLITE_NULL => Ok(None),
                ffi::SQLITE_INTEGER => Ok(Some(ffi::sqlite3_column_int64(stmt, index))),
                _ => Err(refused()),
            }).collect::<Result<Vec<_>, _>>()?;
            Ok(RetainedIntegerRow { primary_key, values: cells })
        }).await
}

pub(super) async fn preview_scalar_projection(
    driver: &Arc<dyn DatabaseDriver>, handle: &ConnectionHandle, table: &str, column: &str,
    additional: &[&str], limit: u16, proof: &ProjectionMainProof,
) -> Result<Vec<String>, DriverError> {
    validate_target(table, column, additional, limit)?;
    tokio::time::timeout(Duration::from_millis(500), async {
        if !proof.still_current() { return Err(refused()); }
        let (_, mut connection) = acquire_exact_main(driver, handle).await?;
        {
            let mut raw = connection.lock_handle().await.map_err(|_| refused())?;
            let db = raw.as_raw_handle().as_ptr();
            super::retained_report::require_ready(unsafe { proof.report_source_state(db) })?;
            if !unsafe { proof.matches_handle(db) } { return Err(refused()); }
        }
        let mut tx = begin_exact_main_on(connection, table).await?;
        let checked = async {
            let encoding = sqlx::query_scalar::<_, String>("PRAGMA main.encoding")
                .fetch_one(&mut *tx).await.map_err(|_| refused())?;
            if encoding != "UTF-8" { return Err(refused()); }
            verify_integer_primary_key(&mut tx, table, column, additional, false).await?;
            let mut raw = tx.lock_handle().await.map_err(|_| refused())?;
            if !unsafe { proof.matches_locked_handle(raw.as_raw_handle().as_ptr()) } { return Err(refused()); }
            Ok(())
        }.await;
        tx.rollback().await.map_err(|_| refused())?;
        checked?;
        if !proof.still_current() { return Err(refused()); }
        Ok(std::iter::once(column).chain(additional.iter().copied()).map(str::to_owned).collect())
    }).await.map_err(|_| refused())?
}

pub(super) async fn read_scalar_projection(
    driver: &Arc<dyn DatabaseDriver>, handle: &ConnectionHandle, table: &str, column: &str,
    additional: &[&str], limit: u16, proof: &ProjectionMainProof,
) -> Result<Vec<Vec<datazen_driver_api::retained_report::ReportScalar>>, DriverError> {
    use datazen_driver_api::retained_report::ReportScalar as Cell;
    validate_target(table, column, additional, limit)?;
    let mut remaining = 65536 - column.len() - additional.iter().map(|s| s.len()).sum::<usize>();
    let mut charge = |bytes| {
        remaining = remaining.checked_sub(bytes).ok_or_else(refused)?;
        Ok::<(), DriverError>(())
    };
    read_rows_guarded(driver, handle, table, column, additional, limit, proof,
        true, false, || {}, |stmt, primary_key| unsafe {
            charge(8)?;
            let mut row = Vec::with_capacity(1 + additional.len());
            row.push(Cell::Integer(primary_key));
            for index in 1..=additional.len() as i32 {
                let cell = match ffi::sqlite3_column_type(stmt, index) {
                    ffi::SQLITE_NULL => { charge(1)?; Cell::Null }
                    ffi::SQLITE_INTEGER => { charge(8)?; Cell::Integer(ffi::sqlite3_column_int64(stmt, index)) }
                    ffi::SQLITE_FLOAT => {
                        charge(8)?;
                        let n = ffi::sqlite3_column_double(stmt, index);
                        if !n.is_finite() { return Err(refused()); }
                        Cell::Real(n)
                    }
                    ffi::SQLITE_TEXT => {
                        let text = ffi::sqlite3_column_text(stmt, index);
                        let len = ffi::sqlite3_column_bytes(stmt, index);
                        if text.is_null() || !(0..=4096).contains(&len) { return Err(refused()); }
                        charge(len as usize)?;
                        let bytes = std::slice::from_raw_parts(text, len as usize);
                        Cell::Text(std::str::from_utf8(bytes).map_err(|_| refused())?.to_owned())
                    }
                    _ => return Err(refused()),
                };
                row.push(cell);
            }
            Ok(row)
        }).await
}

async fn read_rows_guarded<R>(
    driver: &Arc<dyn DatabaseDriver>, handle: &ConnectionHandle, table: &str, column: &str,
    additional: &[&str], limit: u16, proof: &ProjectionMainProof, require_ready_source: bool,
    integer_only: bool, mut after_step: impl FnMut(),
    mut decode: impl FnMut(*mut ffi::sqlite3_stmt, i64) -> Result<R, DriverError>,
) -> Result<Vec<R>, DriverError> {
    validate_target(table, column, additional, limit)?;
    let budget = Duration::from_millis(500);
    let deadline = Instant::now() + budget;
    tokio::time::timeout(budget, async {
        if !proof.still_current() { return Err(refused()); }
        let (_, mut connection) = acquire_exact_main(driver, handle).await?;
        {
            let mut raw = connection.lock_handle().await.map_err(|_| refused())?;
            if require_ready_source {
                super::retained_report::require_ready(unsafe {
                    proof.report_source_state(raw.as_raw_handle().as_ptr())
                })?;
            }
            if !unsafe { proof.matches_handle(raw.as_raw_handle().as_ptr()) } { return Err(refused()); }
        }
        let mut tx = begin_exact_main_on(&mut *connection, table).await?;
        let result = async {
            // This decoder validates original UTF-8 bytes. Do not let SQLite
            // transcode a malformed UTF-16 value into superficially valid text.
            if !integer_only {
                let encoding = sqlx::query_scalar::<_, String>("PRAGMA main.encoding")
                    .fetch_one(&mut *tx).await.map_err(|_| refused())?;
                if encoding != "UTF-8" { return Err(refused()); }
            }
            verify_integer_primary_key(&mut tx, table, column, additional, integer_only).await?;
            if Instant::now() >= deadline { return Err(refused()); }
            let select = std::iter::once(column).chain(additional.iter().copied())
                .map(|name| quote_ident("sqlite", name)).collect::<Vec<_>>().join(", ");
            let sql = CString::new(format!("SELECT {} FROM main.{} ORDER BY {} ASC LIMIT {}",
                select, quote_ident("sqlite", table), quote_ident("sqlite", column), limit))
                .map_err(|_| refused())?;
            let mut lock = tx.lock_handle().await.map_err(|_| refused())?;
            let db = lock.as_raw_handle().as_ptr();
            let mut scope = Scope { table: table.as_bytes(), column: column.as_bytes(), additional, proof, deadline };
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
                    ffi::sqlite3_column_count(stmt) != 1 + additional.len() as i32 { return Err(refused()); }
                let mut values = Vec::new();
                loop {
                    if Instant::now() >= deadline || !proof.matches_locked_handle(db) { return Err(refused()); }
                    let step = ffi::sqlite3_step(stmt);
                    after_step();
                    if !proof.matches_locked_handle(db) { return Err(refused()); }
                    match step {
                        ffi::SQLITE_DONE => return Ok(values),
                        ffi::SQLITE_ROW if values.len() < usize::from(limit) => {
                            if ffi::sqlite3_column_type(stmt, 0) != ffi::SQLITE_INTEGER { return Err(refused()); }
                            let primary_key = ffi::sqlite3_column_int64(stmt, 0);
                            values.push(decode(stmt, primary_key)?);
                        }
                        _ => return Err(refused()),
                    }
                }
            })();
            result
        }.await;
        // The raw guard has dropped (statement and callbacks removed) before
        // rolling back. End the borrow and await the original checkout's
        // pool return so a subsequent admission does not race SQLx Drop.
        tx.rollback().await.map_err(|_| refused())?;
        connection.return_to_pool().await;
        if Instant::now() >= deadline || !proof.still_current() { return Err(refused()); }
        result
    }).await.map_err(|_| refused())?
}
