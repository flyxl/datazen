//! SQL-only export data source.
//!
//! A batch export item gets its rows from exactly one place: the backend.
//! The caller passes one SQL statement — either a filtered export's
//! arbitrary read, or the `SELECT *` / selected-columns query built by
//! [`build_select_sql`](super::build_select_sql) for a named table — and
//! [`stream_sql_source`] streams it back through `sql_guard`.
//!
//! This function is the Rust counterpart of the frontend `SqlDataFetcher`
//! (`packages/frontend/src/lib/dataFetcher.ts`): the frontend decides the
//! source and the SQL, Rust only executes it. There is no trait and no
//! second source: rows the caller already holds ("provided" data) are
//! formatted and saved entirely in the frontend and never reach this
//! module, so a request carrying a provided source fails to deserialize
//! (see [`TableDataSource`](super::TableDataSource)).
//!
//! The row stream into the caller's callback is always the same shape:
//! one `StatementStart` carrying the full [`ColumnInfo`] (not just
//! names), `Rows` events in batches of at most
//! [`QUERY_STREAM_BATCH_SIZE`], then `StatementEnd` and `Done`. The text
//! and binary formatters consume that stream unchanged.
//!
//! SQL sources go through `sql_guard` (read-only / safe-mode rules) at
//! fetch time, when the backend flags are known. An empty statement is
//! rejected before it reaches the backend.

use std::sync::Arc;

use datazen_driver_api::{verified_table_read::VerifiedTableRead, QueryStreamCallback, SqlTarget};

use super::{
    build_select_sql, ExportError, ExportSource, ExportTablesRequest, TableDataSource,
    TableExportInput,
};

/// Stream one SQL statement against the backend, guarded and targeted.
///
/// This is the single row source for exports and the Rust counterpart of
/// the frontend `SqlDataFetcher`: the caller supplies the statement plus
/// its database / schema target, Rust runs `sql_guard` with the session's
/// flags and streams the result into `callback`.
///
/// `database` / `schema` are carried as the statement's target:
/// PostgreSQL cannot reference another database in one statement, so a
/// bare `query_stream` would have streamed from the session's own database
/// (the "second database exports the first database's rows" bug).
pub async fn stream_sql_source(
    source: &dyn ExportSource,
    session_id: &str,
    sql: &str,
    database: Option<&str>,
    schema: Option<&str>,
    callback: &QueryStreamCallback,
) -> Result<(), ExportError> {
    guard_export_sql(source, session_id, sql).await?;
    source
        .stream_query(
            session_id,
            sql,
            SqlTarget::new(database, schema),
            Arc::clone(callback),
        )
        .await
}

pub(super) async fn stream_verified_table_read(
    source: &dyn ExportSource,
    session_id: &str,
    read: VerifiedTableRead<'_>,
    callback: &QueryStreamCallback,
) -> Result<(), ExportError> {
    guard_export_sql(source, session_id, read.sql).await?;
    source
        .stream_verified_table_read(session_id, read, Arc::clone(callback))
        .await
}

async fn guard_export_sql(
    source: &dyn ExportSource,
    session_id: &str,
    sql: &str,
) -> Result<(), ExportError> {
    if sql.trim().is_empty() {
        return Err(ExportError::Validation(
            "SQL data source must not be empty".into(),
        ));
    }
    let (_driver, read_only, safe_mode) = source.resolve_source(session_id).await?;
    crate::execution::domain::sql_guard::check_sql(sql, read_only, safe_mode)
        .map_err(ExportError::Validation)?;
    Ok(())
}

/// Resolve one export item to the SQL statement to stream, plus its
/// database / schema target. A named table is expressed as a SQL source
/// (`SELECT *` or the selected columns); an arbitrary-SQL item streams
/// its statement as-is. A per-table schema wins over the request default.
pub(crate) fn resolve_sql_source(
    request: &ExportTablesRequest,
    table: &TableExportInput,
) -> Result<(String, Option<String>, Option<String>), ExportError> {
    let database = request.database.clone();
    let schema = table.schema.clone().or(request.schema.clone());
    match &table.source {
        TableDataSource::Table => Ok((
            build_select_sql(
                &table.table_name,
                &table.columns,
                request.database_type.as_deref(),
            ),
            database,
            schema,
        )),
        TableDataSource::Sql { sql } => Ok((sql.clone(), database, schema)),
    }
}

#[cfg(test)]
mod tests;
