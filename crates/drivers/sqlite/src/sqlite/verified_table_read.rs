use super::{read_executor::ReadExecutor, schema, SqliteDriver};
use datazen_driver_api::{
    verified_table_read::VerifiedTableRead, ConnectionHandle, DatabaseDriver, DriverError,
    QueryStreamCallback, QueryStreamEvent, TableSchema, Value,
};
use sqlx::{Connection, Row, SqliteConnection, TypeInfo, ValueRef};
use std::time::Instant;

pub(super) fn decode_physical_row(row: &sqlx::sqlite::SqliteRow) -> Vec<Option<Value>> {
    (0..row.len())
        .map(|index| {
            let raw = row.try_get_raw(index).ok()?;
            if raw.is_null() {
                return Some(Value::Null);
            }
            match raw.type_info().name() {
                "INTEGER" => row.try_get::<i64, _>(index).ok().map(Value::Integer),
                "REAL" => row.try_get::<f64, _>(index).ok().map(Value::Float),
                "TEXT" => row.try_get::<String, _>(index).ok().map(Value::String),
                "BLOB" => row.try_get::<Vec<u8>, _>(index).ok().map(Value::Bytes),
                _ => None,
            }
        })
        .collect()
}

fn unavailable() -> DriverError {
    DriverError::InvalidConfig("The verified physical SQLite table is unavailable.".into())
}

async fn table_schema_on(
    driver: &SqliteDriver,
    connection: &mut SqliteConnection,
    database: &str,
    table: &str,
) -> Result<TableSchema, DriverError> {
    let mut executor = ReadExecutor::Retained(connection);
    let literal = format!("'{}'", table.replace('\'', "''"));
    let pragma = format!(
        "PRAGMA {}.table_list({literal})",
        SqliteDriver::quote_schema(database)
    );
    let rows = executor
        .fetch_all(sqlx::query(&pragma))
        .await
        .map_err(|_| unavailable())?;
    let [row] = rows.as_slice() else {
        return Err(unavailable());
    };
    if row.try_get::<&str, _>("schema").ok() != Some(database)
        || row.try_get::<&str, _>("name").ok() != Some(table)
        || row.try_get::<&str, _>("type").ok() != Some("table")
    {
        return Err(unavailable());
    }
    schema::get_table_schema_on(
        driver,
        &mut executor,
        table,
        &schema::ReadCatalog::resolve(database),
    )
    .await
}

pub(super) async fn stream(
    driver: &SqliteDriver,
    handle: &ConnectionHandle,
    read: VerifiedTableRead<'_>,
    callback: QueryStreamCallback,
) -> Result<(), DriverError> {
    read.check_cancel()?;
    read.exact_relation(driver)?;
    let database = read.target.database().ok_or_else(unavailable)?;
    let table = read.expected_schema.table_name.as_str();
    let pools = driver.pools.read().await;
    let pool = SqliteDriver::get_pool(&pools, handle)?;
    let mut connection = pool.acquire().await.map_err(|_| unavailable())?;
    {
        let mut locked = connection.lock_handle().await.map_err(|_| unavailable())?;
        let raw = locked.as_raw_handle();
        // SAFETY: the SQLx handle lock holds this physical SQLite connection exclusively.
        if unsafe { libsqlite3_sys::sqlite3_get_autocommit(raw.as_ptr()) } != 1 {
            return Err(unavailable());
        }
    }
    read.check_cancel()?;
    let start = Instant::now();
    let mut transaction = connection.begin().await.map_err(|_| unavailable())?;
    let result = async {
        let before = table_schema_on(driver, &mut transaction, database, table).await?;
        read.require_schema(&before)?;
        SqliteDriver::stream_statement_on(
            &mut transaction,
            read.sql,
            None,
            0,
            &callback,
            true,
            Some(read.cancelled),
        )
        .await?;
        read.check_cancel()?;
        let after = table_schema_on(driver, &mut transaction, database, table).await?;
        read.require_schema(&after)?;
        Ok::<(), DriverError>(())
    }
    .await;
    transaction.rollback().await.map_err(|_| unavailable())?;
    result?;
    callback(QueryStreamEvent::Done {
        total_time_ms: start.elapsed().as_millis() as u64,
    });
    Ok(())
}
