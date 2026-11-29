//! Exact SQLite structure read. Independent of the old table-name cache.
use super::*;

use datazen_ui_api::NativeStructureTarget as Target;

pub(super) fn resolve(target: &Target, session: &LiveSession) -> Option<super::live_table_targets::TableTarget> {
        if !session.is_open()
            || session.connection.as_deref() != Some(target.connection.as_str())
            || session.generation != target.session
            || session.driver.as_ref()?.driver_type() != "sqlite"
            || session.database.as_deref() != Some(target.database.as_str())
        {
            return None;
        }
        let resolved = session.table_targets.resolve(&target.table).ok()?;
        // SQLite TableInfo is schema-less. Live catalog gives its single
        // schema bucket the exact database label, not a fabricated `main`.
        let catalog_schema = resolved.schema.as_deref().unwrap_or(&resolved.database);
        (resolved.database == target.database && catalog_schema == target.schema).then_some(resolved)
}

pub(super) async fn read(
    current: &Arc<Mutex<LiveSession>>,
    bound: &Target,
) -> Result<TableStructure, String> {
    const STALE: &str = "The selected SQLite table or session is no longer current.";
    let (target, driver, handle) = {
        let guard = current.lock().map_err(|_| STALE)?;
        (resolve(bound, &guard).ok_or(STALE)?, guard.driver.clone().ok_or(STALE)?,
            guard.handle.clone().ok_or(STALE)?)
    };
    let schema = driver.get_table_schema(&handle, &bound.table, &target.database, target.schema.as_deref())
        .await.map_err(|error| error.to_string())?;
    if schema.columns.is_empty() {
        return Err("The selected SQLite table did not return a schema.".into());
    }
    let result = structure_with_ddl(driver, handle, &bound.table, target.clone(), schema).await;
    let guard = current.lock().map_err(|_| STALE)?;
    if resolve(bound, &guard).as_ref() != Some(&target) {
        return Err(STALE.into());
    }
    Ok(result)
}
