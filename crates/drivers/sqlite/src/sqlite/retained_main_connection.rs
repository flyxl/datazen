//! Private canonical live attachment borrow. No path, reconnect, or fallback.

use super::SqliteDriver;
use datazen_driver_api::{ConnectionHandle, DatabaseDriver, DriverError};
use sqlx::{Row, Sqlite, Transaction};
use std::sync::Arc;

pub(super) async fn begin_exact_main_readonly(
    driver: &Arc<dyn DatabaseDriver>,
    handle: &ConnectionHandle,
    table: &str,
) -> Result<(Arc<SqliteDriver>, Transaction<'static, Sqlite>), DriverError> {
    let refused = || DriverError::NotSupported("The exact read-only SQLite main table is unavailable.".into());
    if table.trim().is_empty() || table.len() > 1024 || table.contains('\0') {
        return Err(refused());
    }
    let sqlite = crate::SqliteFactory.driver();
    let erased: Arc<dyn DatabaseDriver> = sqlite.clone();
    if !Arc::ptr_eq(driver, &erased) || handle.id != handle.pool_id {
        return Err(refused());
    }
    let pool = {
        let pools = sqlite.pools.read().await;
        SqliteDriver::get_pool(&pools, handle)?.clone()
    };
    let unavailable = |_: sqlx::Error| DriverError::ConnectionFailed("The retained SQLite attachment is unavailable.".into());
    let mut connection = pool.acquire().await.map_err(unavailable)?;
    {
        let mut locked = connection.lock_handle().await.map_err(unavailable)?;
        let raw = locked.as_raw_handle();
        // SAFETY: SQLx lock excludes its worker; the database alias is static.
        let (read_only, autocommit) = unsafe {
            (libsqlite3_sys::sqlite3_db_readonly(raw.as_ptr(), c"main".as_ptr()),
             libsqlite3_sys::sqlite3_get_autocommit(raw.as_ptr()))
        };
        if read_only != 1 || autocommit != 1 {
            return Err(refused());
        }
    }
    let mut tx = Transaction::begin(connection, None).await.map_err(unavailable)?;
    // Literal, qualified pragma; table is never interpolated into this check.
    let ordinary = async {
        let rows = sqlx::query("PRAGMA main.table_list").fetch_all(&mut *tx)
            .await.map_err(unavailable)?;
        let mut matches = rows.iter().filter(|row| {
            row.try_get::<&str, _>("schema").ok() == Some("main")
                && row.try_get::<&str, _>("name").ok() == Some(table)
        });
        Ok::<_, DriverError>(matches.next()
            .is_some_and(|row| row.try_get::<&str, _>("type").ok() == Some("table"))
            && matches.next().is_none())
    }.await;
    match ordinary {
        Ok(true) => Ok((sqlite, tx)),
        outcome => {
            tx.rollback().await.map_err(unavailable)?;
            Err(outcome.err().unwrap_or_else(refused))
        }
    }
}
