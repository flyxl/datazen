//! Feature-only retained SQLite first-page executor. No driver commands, raw
//! SQL entry point, global trait change, or normal query opt-in.

use super::{read_executor::ReadExecutor, retained_main_connection, schema, SqliteDriver};
use datazen_driver_api::{
    sqlite_retained_main::SqliteRetainedMainPlan,
    ColumnInfo, ConnectionHandle, DatabaseDriver, DriverError, QueryResult, TableSchema,
};
use sqlx::{sqlite::SqliteRow, Column, Row, Sqlite, Transaction, TypeInfo, ValueRef};
use std::{sync::Arc, time::Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SqliteRetainedTemporalDeclaration {
    DateTime,
    Timestamp,
}

/// Affirmative provenance, not a timestamp parse. Bytes stay in the raw row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SqliteRetainedTemporalCell {
    pub row: usize,
    pub column: usize,
    pub declaration: SqliteRetainedTemporalDeclaration,
}

pub struct SqliteRetainedMainPage {
    pub page: QueryResult,
    pub exact_total: Option<u64>,
    /// True only when actual SQLite storage was NULL; decode failure is false.
    pub verified_sql_nulls: Vec<Vec<bool>>,
    pub temporal: Vec<SqliteRetainedTemporalCell>,
}

pub struct SqliteRetainedMainRead {
    tx: Transaction<'static, Sqlite>,
    schema: TableSchema,
    read_started: bool,
}

impl SqliteRetainedMainRead {
    pub async fn begin(
        driver: &Arc<dyn DatabaseDriver>,
        handle: &ConnectionHandle,
        table: &str,
    ) -> Result<Self, DriverError> {
        let (sqlite, mut tx) = retained_main_connection::begin_exact_main_readonly(driver, handle, table).await?;
        let source = schema::get_table_schema_on(
            &sqlite,
            &mut ReadExecutor::Retained(&mut tx),
            table,
            &schema::ReadCatalog::resolve("main"),
        ).await;
        match source {
            Ok(schema) if schema.table_name == table && !schema.columns.is_empty() =>
                Ok(Self { tx, schema, read_started: false }),
            _ => {
                tx.rollback().await.map_err(rollback_error)?;
                Err(refused())
            }
        }
    }

    pub fn schema(&self) -> &TableSchema {
        &self.schema
    }

    /// One attempt per retained read. Explicit rollback remains the caller's
    /// responsibility; the type does not report cancellation or abort cleanup.
    pub async fn read_first_page(
        &mut self,
        plan: &SqliteRetainedMainPlan,
    ) -> Result<SqliteRetainedMainPage, DriverError> {
        let [primary_key] = self.schema.primary_keys.as_slice() else { return Err(refused()); };
        if self.read_started
            || self.schema.table_name != plan.table()
            || !primary_key.eq_ignore_ascii_case(plan.primary_key())
            || !self.schema.columns.iter().map(|column| column.name.as_str())
                .eq(plan.columns().iter().map(String::as_str))
            || !self.schema.columns.iter().any(|col| col.is_primary_key && col.name == *primary_key)
        {
            return Err(refused());
        }
        self.read_started = true;

        let start = Instant::now();
        let statements = plan.statements();
        let page_size = plan.page_size().rows();
        let exact_total = if let Some(sql) = statements.count_sql.as_deref() {
            let count = sqlx::query_scalar::<_, i64>(sql).fetch_one(&mut *self.tx)
                .await.map_err(read_error)?;
            Some(u64::try_from(count).map_err(|_| refused())?)
        } else {
            None
        };
        let sqlite_rows = sqlx::query(&statements.data_sql).fetch_all(&mut *self.tx)
            .await.map_err(read_error)?;
        if sqlite_rows.len() > page_size || sqlite_rows.iter().any(|row| {
            !row.columns().iter().map(Column::name).eq(plan.columns().iter().map(String::as_str))
        }) {
            return Err(refused());
        }
        let (verified_sql_nulls, temporal) = source_markers(&self.schema, &sqlite_rows);
        let (_, rows) = SqliteDriver::decode_rows_with_null_provenance(&sqlite_rows, true);
        let columns = self.schema.columns.iter().map(|column| ColumnInfo {
            name: column.name.clone(), data_type: column.data_type.clone(), nullable: column.nullable,
        }).collect();
        let page = QueryResult {
            columns, rows, rows_affected: None,
            execution_time_ms: start.elapsed().as_millis() as u64,
        };
        Ok(SqliteRetainedMainPage { page, exact_total, verified_sql_nulls, temporal })
    }

    pub async fn rollback(self) -> Result<(), DriverError> {
        self.tx.rollback().await.map_err(rollback_error)
    }
}

fn source_markers(
    schema: &TableSchema,
    rows: &[SqliteRow],
) -> (Vec<Vec<bool>>, Vec<SqliteRetainedTemporalCell>) {
    let declarations: Vec<_> = schema.columns.iter().map(|column| {
        let declared = column.data_type.trim();
        if declared.eq_ignore_ascii_case("DATETIME") {
            Some(SqliteRetainedTemporalDeclaration::DateTime)
        } else if declared.eq_ignore_ascii_case("TIMESTAMP") {
            Some(SqliteRetainedTemporalDeclaration::Timestamp)
        } else {
            None
        }
    }).collect();
    let mut verified_sql_nulls = Vec::with_capacity(rows.len());
    let mut temporal = Vec::new();
    for (row, raw_row) in rows.iter().enumerate() {
        let mut nulls = Vec::with_capacity(declarations.len());
        for (column, declaration) in declarations.iter().copied().enumerate() {
            let Ok(value) = raw_row.try_get_raw(column) else {
                nulls.push(false);
                continue;
            };
            let null = value.is_null();
            nulls.push(null);
            if let Some(declaration) = declaration {
                // The SQLx raw type may reflect a declared type for NULL.
                // Positive TEXT is inspected only after excluding NULL, on
                // the same real row the unchanged codec receives next.
                if !null && value.type_info().name() == "TEXT" {
                    temporal.push(SqliteRetainedTemporalCell { row, column, declaration });
                }
            }
        }
        verified_sql_nulls.push(nulls);
    }
    (verified_sql_nulls, temporal)
}

fn refused() -> DriverError {
    DriverError::NotSupported("The retained SQLite plan does not match the exact main table schema.".into())
}

fn read_error(_: sqlx::Error) -> DriverError {
    DriverError::QueryFailed("Could not read the retained SQLite first page.".into())
}

fn rollback_error(_: sqlx::Error) -> DriverError {
    DriverError::TransactionError("Could not confirm rollback of the retained SQLite read.".into())
}
