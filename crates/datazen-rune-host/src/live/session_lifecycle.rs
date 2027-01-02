//! Exact SQL/KV attachment cleanup and saved-owner proofs.
use super::*;

pub(super) fn csv_opened_identity(
    live: &Mutex<LiveSession>,
    choice: &CsvImportChoice,
) -> Result<Option<String>, String> {
    let Some(target) = &choice.bound_table else {
        return Ok(None);
    };
    let current = live.lock().map_err(|_| bound_structure::STALE)?;
    if current.read_only {
        return Err("The CSV import target is read-only.".into());
    }
    if target.connection != choice.connection_id
        || target.table != choice.table
        || target.database != local_db::CATALOG
        || target.schema != local_db::CATALOG
        || bound_structure::resolve(target, &current).is_none()
        || bound_structure::is_view(target, &current)
    {
        return Err(bound_structure::STALE.into());
    }
    current
        .opened_file_identity
        .clone()
        .map(Some)
        .ok_or_else(|| bound_structure::STALE.into())
}

#[cfg(unix)]
pub(super) fn object_filter_session(
    live: &LiveSession,
) -> Option<datazen_ui_api::native_saved_object_filter::Session> {
    Some(datazen_ui_api::native_saved_object_filter::Session {
        connection_id: live.connection.clone()?,
        generation: live.generation,
    })
}

pub(super) fn file_close_owner(
    live: &LiveSession,
) -> Option<datazen_ui_api::native_sql_close::Owner> {
    if !local_db::supports(&live.driver.as_ref()?.driver_type()) {
        return None;
    }
    saved_sql_close_owner(live)
}

pub(super) fn saved_sql_close_owner(
    live: &LiveSession,
) -> Option<datazen_ui_api::native_sql_close::Owner> {
    let owner = QueuedSqlAdmission::snapshot(live)?;
    let connection_id = owner.connection.clone();
    let session_generation = owner.generation;
    let host_token = QueuedSqlAdmission::ExactSql(Some(owner))
        .attachment_digest(b"datazen-native-sql-close-v1")?;
    Some(datazen_ui_api::native_sql_close::Owner {
        connection_id,
        session_generation,
        host_token,
    })
}

/// This runs on the owning worker's FIFO, after earlier admitted work and
/// before any later job can obtain the main attachment.
pub(super) async fn close_owned_sql(
    live: &Mutex<LiveSession>,
    schemas: &Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>,
    owner: &datazen_ui_api::native_sql_close::Owner,
) -> datazen_ui_api::native_sql_close::Outcome {
    use datazen_ui_api::native_sql_close::Outcome;

    let (driver, handle, _tunnel) = {
        let Ok(mut session) = live.lock() else {
            return Outcome::Unavailable;
        };
        if saved_sql_close_owner(&session).as_ref() != Some(owner) {
            return Outcome::Stale;
        }
        let previous = std::mem::take(&mut *session);
        let (Some(driver), Some(handle)) = (previous.driver, previous.handle) else {
            return Outcome::DetachedCleanupUnconfirmed;
        };
        (driver, handle, previous._tunnel)
    };
    let cleared = schemas.lock().is_ok_and(|mut cache| {
        cache.clear();
        true
    });
    if driver.disconnect(handle).await.is_ok() && cleared {
        Outcome::Closed
    } else {
        Outcome::DetachedCleanupUnconfirmed
    }
}

/// Runs after the profile write, on the same FIFO as opens and live requests.
pub(super) async fn retire_edited_connection(
    live: &Arc<Mutex<LiveSession>>,
    schemas: &Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>,
    retained: &mut retained_kv::Sessions,
    id: &str,
) -> bool {
    let was_foreground = live
        .lock()
        .is_ok_and(|session| session.connection.as_deref() == Some(id));
    if retained.invalidate(live, id).await.is_err() {
        tracing::warn!("Could not retire the saved {} connection", "key-value");
    }
    let previous = live.lock().ok().and_then(|mut session| {
        (session.connection.as_deref() == Some(id)).then(|| std::mem::take(&mut *session))
    });
    if let Some(previous) = previous {
        if let (Some(driver), Some(handle)) = (previous.driver, previous.handle) {
            if driver.disconnect(handle).await.is_err() {
                tracing::warn!("Could not close a retired connection");
            }
        }
    }
    if was_foreground {
        if let Ok(mut schemas) = schemas.lock() {
            schemas.clear();
        }
    }
    was_foreground
}
