//! Non-default bridge for a core test; not a runtime resource or capability.

use super::{read_executor::ReadExecutor, schema, SqliteDriver};
use datazen_driver_api::{ConnectionHandle, DatabaseDriver, DriverError, MultiQueryResult, TableSchema};
use sqlx::{sqlite::{SqliteConnectOptions, SqlitePoolOptions}, Sqlite, Transaction};
use std::{path::Path, sync::Arc, time::Duration};

/// Owns the fixture transaction from the first schema read through the page batch.
pub struct RetainedReadFixture(Transaction<'static, Sqlite>);

impl RetainedReadFixture {
    /// Test fixture input only. On the reader, main is read-only; this setup
    /// creates an intentionally shadowing TEMP table before BEGIN.
    pub async fn begin_with_temp(path: &Path, temp_fixture_sql: &'static [&'static str]) -> Result<Self, sqlx::Error> {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .after_connect(move |conn, _| {
                Box::pin(async move {
                    for sql in temp_fixture_sql {
                        sqlx::query(sql).execute(&mut *conn).await?;
                    }
                    Ok(())
                })
            })
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(path)
                    .read_only(true)
                    .busy_timeout(Duration::ZERO),
            )
            .await?;
        Ok(Self(pool.begin().await?))
    }

    /// Borrow the real fixture attachment through its existing pool. Never
    /// reopen its path, accept a look-alike driver, or choose a different DB.
    pub async fn begin_on_live_fixture(
        driver: &Arc<dyn DatabaseDriver>,
        handle: &ConnectionHandle,
        table: &str,
    ) -> Result<Self, DriverError> {
        if table != "main.表\"Key" {
            return Err(DriverError::NotSupported("The exact read-only SQLite main fixture is unavailable.".into()));
        }
        let (_, tx) = super::retained_main_connection::begin_exact_main_readonly(driver, handle, table).await?;
        Ok(Self(tx))
    }

    pub async fn live_fixture_schema(&mut self, table: &str) -> Result<TableSchema, DriverError> {
        self.schema(&crate::SqliteFactory.driver(), table).await
    }

    pub async fn schema(
        &mut self,
        driver: &SqliteDriver,
        raw_table: &str,
    ) -> Result<TableSchema, DriverError> {
        schema::get_table_schema_on(
            driver,
            &mut ReadExecutor::Retained(&mut self.0),
            raw_table,
            &schema::ReadCatalog::resolve("main"),
        )
        .await
    }

    pub async fn query(&mut self, sql: &str) -> Result<MultiQueryResult, DriverError> {
        SqliteDriver::query_multi_on(&mut ReadExecutor::Retained(&mut self.0), sql, None, false).await
    }

    pub async fn rollback(self) -> Result<(), sqlx::Error> {
        self.0.rollback().await
    }
}
