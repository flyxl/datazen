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

async fn verify_key_comparators(
    driver: &SqliteDriver,
    connection: &mut SqliteConnection,
    database: &str,
    table: &TableSchema,
) -> Result<(), DriverError> {
    let catalog = SqliteDriver::quote_schema(database);
    let indexes = sqlx::query(&format!(
        "PRAGMA {catalog}.index_list({})",
        driver.quote_ident(&table.table_name)
    ))
    .fetch_all(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    let mut primary_indexes = Vec::new();
    for index in &indexes {
        if index
            .try_get::<String, _>("origin")
            .map_err(|_| unavailable())?
            == "pk"
        {
            if index
                .try_get::<i64, _>("unique")
                .map_err(|_| unavailable())?
                != 1
                || index
                    .try_get::<i64, _>("partial")
                    .map_err(|_| unavailable())?
                    != 0
            {
                return Err(unavailable());
            }
            primary_indexes.push(
                index
                    .try_get::<String, _>("name")
                    .map_err(|_| unavailable())?,
            );
        }
    }
    let ordered_collations = match primary_indexes.as_slice() {
        [] => {
            let [key] = table.primary_keys.as_slice() else {
                return Err(unavailable());
            };
            if !table.columns.iter().any(|column| {
                column.name == *key && column.data_type.eq_ignore_ascii_case("INTEGER")
            }) {
                return Err(unavailable());
            }
            None
        }
        [name] => {
            let rows = sqlx::query(&format!(
                "PRAGMA {catalog}.index_xinfo({})",
                driver.quote_ident(name)
            ))
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
            let mut keys = Vec::new();
            for row in rows {
                if row.try_get::<i64, _>("key").map_err(|_| unavailable())? == 1 {
                    keys.push((
                        row.try_get::<i64, _>("seqno").map_err(|_| unavailable())?,
                        row.try_get::<String, _>("name")
                            .map_err(|_| unavailable())?,
                        row.try_get::<String, _>("coll")
                            .map_err(|_| unavailable())?,
                    ));
                }
            }
            keys.sort_by_key(|key| key.0);
            if keys.len() != table.primary_keys.len()
                || !keys.iter().zip(&table.primary_keys).enumerate().all(
                    |(index, ((ordinal, name, _), expected))| {
                        *ordinal == index as i64 && name == expected
                    },
                )
            {
                return Err(unavailable());
            }
            Some(keys)
        }
        _ => return Err(unavailable()),
    };
    let db = std::ffi::CString::new(database).map_err(|_| unavailable())?;
    let table_name =
        std::ffi::CString::new(table.table_name.as_str()).map_err(|_| unavailable())?;
    let mut locked = connection.lock_handle().await.map_err(|_| unavailable())?;
    let raw = locked.as_raw_handle();
    for (index, key) in table.primary_keys.iter().enumerate() {
        let column = std::ffi::CString::new(key.as_str()).map_err(|_| unavailable())?;
        let mut collation = std::ptr::null();
        let mut primary = 0;
        // SAFETY: SQLx exclusively holds the live SQLite handle; inputs are NUL-terminated, and the SQLite-owned collation pointer is read before another API call.
        let status = unsafe {
            libsqlite3_sys::sqlite3_table_column_metadata(
                raw.as_ptr(),
                db.as_ptr(),
                table_name.as_ptr(),
                column.as_ptr(),
                std::ptr::null_mut(),
                &mut collation,
                std::ptr::null_mut(),
                &mut primary,
                std::ptr::null_mut(),
            )
        };
        if status != libsqlite3_sys::SQLITE_OK || primary != 1 || collation.is_null() {
            return Err(unavailable());
        }
        // SAFETY: successful metadata call returns a NUL-terminated collation name valid until the next SQLite API call.
        let declared = unsafe { std::ffi::CStr::from_ptr(collation) }
            .to_str()
            .map_err(|_| unavailable())?;
        if !["BINARY", "NOCASE", "RTRIM"]
            .iter()
            .any(|known| declared.eq_ignore_ascii_case(known))
            || ordered_collations
                .as_ref()
                .is_some_and(|keys| !declared.eq_ignore_ascii_case(&keys[index].2))
        {
            return Err(DriverError::InvalidConfig(
                "SQL UPDATE primary-key comparison collation cannot be verified.".into(),
            ));
        }
    }
    Ok(())
}

pub(super) async fn stream(
    driver: &SqliteDriver,
    handle: &ConnectionHandle,
    read: VerifiedTableRead<'_>,
    callback: QueryStreamCallback,
) -> Result<(), DriverError> {
    read.check_cancel()?;
    let exact = read.exact_relation(driver)?;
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
        verify_key_comparators(driver, &mut transaction, database, &before).await?;
        if read.require_complete_key_domain {
            if before.primary_keys.is_empty() {
                return Err(unavailable());
            }
            let predicates = before
                .primary_keys
                .iter()
                .map(|key| format!("{} IS NULL", driver.quote_ident(key)))
                .collect::<Vec<_>>()
                .join(" OR ");
            let has_null: i64 = sqlx::query_scalar(&format!(
                "SELECT EXISTS(SELECT 1 FROM {exact} WHERE {predicates})"
            ))
            .fetch_one(&mut *transaction)
            .await
            .map_err(|_| unavailable())?;
            if has_null != 0 {
                return Err(unavailable());
            }
        }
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
