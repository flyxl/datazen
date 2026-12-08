//! Read a column aggregate through the live relation's existing connection.
use std::sync::{Arc, Mutex};

use datazen_driver_api::{SqlLiteralDialect, SqlTarget};
use datazen_ui_api::{
    native_column_stats::{
        build_column_stats_sql, is_averagable_type, ColumnStatsTable, NativeColumnStats,
    },
    NativeStructureTarget,
};

use super::{bound_structure, LiveSession, QueuedSqlAdmission};

const FAILED: &str = "The column stats query failed.";

pub(super) fn available(target: &NativeStructureTarget, session: &LiveSession) -> bool {
    QueuedSqlAdmission::snapshot(session).is_some()
        && session
            .driver
            .as_ref()
            .is_some_and(|driver| matches!(driver.quote_char(), '"' | '`' | '['))
        && bound_structure::resolve(target, session).is_some()
        && !bound_structure::is_view(target, session)
}

pub(super) async fn read(
    live: &Arc<Mutex<LiveSession>>,
    admission: &QueuedSqlAdmission,
    bound: &NativeStructureTarget,
    column: &str,
) -> Result<NativeColumnStats, String> {
    let (owner, target, driver, handle) = {
        let session = live.lock().map_err(|_| bound_structure::STALE)?;
        let owner = QueuedSqlAdmission::snapshot(&session).ok_or(bound_structure::STALE)?;
        if !matches!(admission, QueuedSqlAdmission::ExactSql(Some(expected)) if expected == &owner)
            || !available(bound, &session)
        {
            return Err(bound_structure::STALE.into());
        }
        (
            owner,
            bound_structure::resolve(bound, &session).ok_or(bound_structure::STALE)?,
            session.driver.clone().ok_or(bound_structure::STALE)?,
            session.handle.clone().ok_or(bound_structure::STALE)?,
        )
    };
    let (columns, _) = driver
        .get_columns(
            &handle,
            &bound.table,
            &target.database,
            target.schema.as_deref(),
        )
        .await
        .map_err(|_| FAILED)?;
    let data_type = columns
        .iter()
        .find(|field| field.name == column)
        .ok_or("The selected column is no longer available.")?;
    let include_avg = is_averagable_type(Some(&data_type.data_type));
    let engine = driver.driver_type();

    // SQLite represents its namespace in the database dimension. Qualify
    // even main so a same-name temporary table cannot change the result.
    let schema = if driver.sql_literal_dialect() == Some(SqlLiteralDialect::Sqlite) {
        Some(target.database.as_str())
    } else {
        target.schema.as_deref()
    };
    let sql = build_column_stats_sql(
        &ColumnStatsTable {
            database_type: engine.as_str(),
            schema,
            table_name: &bound.table,
            quote_char: driver.quote_char(),
        },
        column,
        include_avg,
    );
    let route = SqlTarget::new(Some(&target.database), target.schema.as_deref());
    let result = driver
        .query_at(&handle, &sql, route)
        .await
        .map_err(|_| FAILED)?;
    let session = live.lock().map_err(|_| bound_structure::STALE)?;
    if QueuedSqlAdmission::snapshot(&session).as_ref() != Some(&owner)
        || bound_structure::resolve(bound, &session).as_ref() != Some(&target)
        || !available(bound, &session)
    {
        return Err(bound_structure::STALE.into());
    }
    let row = result
        .rows
        .into_iter()
        .next()
        .filter(|row| row.len() == if include_avg { 6 } else { 5 })
        .ok_or(FAILED)?;
    let row = row
        .into_iter()
        .map(serde_json::to_value)
        .collect::<Result<_, _>>()
        .map_err(|_| FAILED)?;
    Ok(NativeColumnStats { row, include_avg })
}
