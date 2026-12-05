//! Private canonical live attachment borrow. No path, reconnect, or fallback.

use super::SqliteDriver;
use datazen_driver_api::{schema_objects::sql_string, ConnectionHandle, DatabaseDriver, DriverError};
use sqlx::{Row, Sqlite, Transaction};
use std::sync::Arc;

#[cfg(test)]
#[path = "retained_main_connection_tests.rs"]
mod tests;

pub(super) async fn begin_exact_main_readonly(
    driver: &Arc<dyn DatabaseDriver>,
    handle: &ConnectionHandle,
    table: &str,
) -> Result<(Arc<SqliteDriver>, Transaction<'static, Sqlite>), DriverError> {
    let refused = || {
        DriverError::NotSupported("The exact read-only SQLite main table is unavailable.".into())
    };
    if table.trim().is_empty() || table.len() > 1024 || table.contains('\0') {
        return Err(refused());
    }
    let sqlite = crate::SqliteFactory.driver();
    let erased: Arc<dyn DatabaseDriver> = sqlite.clone();
    if !Arc::ptr_eq(driver, &erased) || handle.id != handle.pool_id {
        return Err(refused());
    }
    let mut connection = {
        let pools = sqlite.pools.read().await;
        let pool = SqliteDriver::get_pool(&pools, handle)?;
        // SQLx 0.8.6 only dequeues an idle connection here. The waiting
        // acquire path could ping, discard, or open a replacement instead.
        pool.try_acquire().ok_or(DriverError::PoolExhausted)?
    };
    let unavailable = |_: sqlx::Error| {
        DriverError::ConnectionFailed("The retained SQLite attachment is unavailable.".into())
    };
    {
        let mut locked = connection.lock_handle().await.map_err(unavailable)?;
        let raw = locked.as_raw_handle();
        // SAFETY: SQLx lock excludes its worker; the database alias is static.
        let (read_only, autocommit) = unsafe {
            (
                libsqlite3_sys::sqlite3_db_readonly(raw.as_ptr(), c"main".as_ptr()),
                libsqlite3_sys::sqlite3_get_autocommit(raw.as_ptr()),
            )
        };
        if read_only != 1 || autocommit != 1 {
            return Err(refused());
        }
    }
    let mut tx = Transaction::begin(connection, None).await.map_err(unavailable)?;
    // A named built-in pragma emits only the named object's metadata from
    // main. Use a quoted SQL literal (PRAGMA syntax cannot bind arguments),
    // not a table-valued function that a schema object can shadow. SQLite's
    // case-insensitive pragma lookup still needs an exact-name check here.
    let ordinary = async {
        let sql = format!("PRAGMA main.table_list({})", sql_string(table));
        let mut rows = sqlx::query(&sql).fetch(&mut *tx);
        use futures_util::TryStreamExt as _;
        let Some(row) = rows.try_next().await.map_err(unavailable)? else {
            return Ok(false);
        };
        let exact = row.try_get::<&str, _>("schema").map_err(unavailable)? == "main"
            && row.try_get::<&str, _>("name").map_err(unavailable)? == table
            && row.try_get::<&str, _>("type").map_err(unavailable)? == "table";
        Ok::<_, DriverError>(exact && rows.try_next().await.map_err(unavailable)?.is_none())
    }.await;
    match ordinary {
        Ok(true) => Ok((sqlite, tx)),
        outcome => {
            tx.rollback().await.map_err(unavailable)?;
            Err(outcome.err().unwrap_or_else(refused))
        }
    }
}
