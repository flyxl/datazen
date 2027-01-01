//! Exact Navigator and ER reads, scoped to the live catalog and session.
use super::*;

use datazen_ui_api::native_batch_export::Relation;
use datazen_ui_api::NativeStructureTarget as Target;

pub(super) const STALE: &str = "The selected table or session is no longer current.";

pub(super) fn resolve(
    target: &Target,
    session: &LiveSession,
) -> Option<live_table_targets::TableTarget> {
    let relation = resolve_relation(target, session)?;
    Some(live_table_targets::TableTarget {
        database: target.database.clone(),
        schema: relation.physical_schema.clone(),
    })
}

pub(super) fn is_view(target: &Target, session: &LiveSession) -> bool {
    resolve_relation(target, session).is_some_and(|relation| relation.is_view)
}

fn resolve_relation<'a>(
    target: &Target,
    session: &'a LiveSession,
) -> Option<&'a live_table_targets::ExportRelation> {
    if !session.is_open()
        || session.connection.as_deref() != Some(target.connection.as_str())
        || session.generation != target.session
    {
        return None;
    }
    session.table_targets.export_relation(
        &target.database,
        &Relation {
            schema: target.schema.clone(),
            name: target.table.clone(),
        },
    )
}

pub(super) async fn read(
    current: &Arc<Mutex<LiveSession>>,
    bound: &Target,
) -> Result<TableStructure, String> {
    let (target, is_view, driver, handle) = {
        let guard = current.lock().map_err(|_| STALE)?;
        let relation = resolve_relation(bound, &guard).ok_or(STALE)?;
        (
            resolve(bound, &guard).ok_or(STALE)?,
            relation.is_view,
            guard.driver.clone().ok_or(STALE)?,
            guard.handle.clone().ok_or(STALE)?,
        )
    };
    let schema = driver
        .get_table_schema(
            &handle,
            &bound.table,
            &target.database,
            target.schema.as_deref(),
        )
        .await
        .map_err(|error| error.to_string())
        .and_then(|schema| {
            if schema.columns.is_empty() {
                Err("The selected relation did not return a schema.".into())
            } else {
                Ok(schema)
            }
        });
    // Ordinary bound tables show Data and Structure only. The explicit
    // Navigator DDL actions have their own exact read, independent of this job.
    let ddl = if is_view {
        structure_view::relation_ddl(driver.as_ref(), &handle, &bound.table, &target, "view").await
    } else {
        String::new()
    };
    let result = match schema {
        Ok(schema) => structure_view::project(schema, ddl, false).0,
        Err(error) if is_view => TableStructure {
            ddl,
            column_error: Some(error),
            ..Default::default()
        },
        Err(error) => return Err(error),
    };
    let guard = current.lock().map_err(|_| STALE)?;
    if resolve(bound, &guard).as_ref() != Some(&target) {
        return Err(STALE.into());
    }
    Ok(result)
}

// The worksheet never receives schema/DDL, table rows, or another session's
// cached result. Only opt-in drivers may use bound table completion.
pub(super) async fn read_query_columns(
    live: &Arc<Mutex<LiveSession>>,
    admission: &QueuedSqlAdmission,
    bound: &Target,
) -> Result<Vec<String>, String> {
    let (owner, target, driver, handle) = {
        let guard = live.lock().map_err(|_| STALE)?;
        let owner = QueuedSqlAdmission::snapshot(&guard).ok_or(STALE)?;
        if !matches!(admission, QueuedSqlAdmission::ExactSql(Some(expected)) if expected == &owner)
            || resolve_relation(bound, &guard).is_none_or(|relation| relation.is_view)
        {
            return Err(STALE.into());
        }
        let driver = guard.driver.clone().ok_or(STALE)?;
        if !driver
            .query_editor()
            .is_some_and(|editor| editor.bound_columns)
        {
            return Err(STALE.into());
        }
        (
            owner,
            resolve(bound, &guard).ok_or(STALE)?,
            driver,
            guard.handle.clone().ok_or(STALE)?,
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
        .map_err(|_| "Could not read completion columns.")?;
    let guard = live.lock().map_err(|_| STALE)?;
    if QueuedSqlAdmission::snapshot(&guard).as_ref() != Some(&owner)
        || resolve(bound, &guard).as_ref() != Some(&target)
        || resolve_relation(bound, &guard).is_none_or(|relation| relation.is_view)
    {
        return Err(STALE.into());
    }
    Ok(columns.into_iter().map(|column| column.name).collect())
}

#[cfg(test)]
#[path = "bound_structure/tests.rs"]
mod tests;
