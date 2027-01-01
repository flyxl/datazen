//! Warm the ordinary structure cache without reopening the typed page target.

use super::{live_table_targets::TableTarget, LiveSession, QueuedSqlAdmission};
use datazen_driver_api::TableSchema;
use datazen_ui_api::native_grid_export::Page;
use std::{collections::HashMap, sync::Mutex};

const STALE: &str = "The SQL connection or relation changed during the read. Reopen the table.";

/// The page's original Core schema already passed the typed projection
/// check. The cache is bare-name keyed, so publish only under the uniquely
/// resolved relation and the still-current attachment, while holding it.
pub(super) fn warm(
    session: &Mutex<LiveSession>,
    schemas: &Mutex<HashMap<String, TableSchema>>,
    admission: &QueuedSqlAdmission,
    owner: &Page,
    target: &TableTarget,
    schema: TableSchema,
) -> Result<(), String> {
    let current = session.lock().map_err(|_| STALE)?;
    if owner.bound.is_some()
        || !current.is_open()
        || !admission.matches_session(&current)
        || current.generation != owner.session
        || current.connection.as_deref() != Some(owner.connection.as_str())
        || current.table_targets.resolve(&owner.table).as_ref() != Ok(target)
        || schema.table_name != owner.table
        || schema.columns.is_empty()
    {
        return Err(STALE.into());
    }
    schemas
        .lock()
        .map_err(|_| STALE)?
        .insert(owner.table.clone(), schema);
    Ok(())
}

#[cfg(test)]
mod tests;
