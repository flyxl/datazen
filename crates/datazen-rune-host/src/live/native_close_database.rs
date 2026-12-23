//! Per-database driver resource close for the Native Navigator menu.

use super::{LiveSession, QueuedSqlAdmission};
use datazen_driver_api::{ConnectionHandle, DatabaseDriver, DriverCategory};
use datazen_ui_api::NativeQueryToolTarget;
use std::sync::{Arc, Mutex};

pub(super) const UNAVAILABLE: &str =
    "Database resource maintenance is unavailable for this connection.";
const CHANGED: &str = "The active database connection changed. Reopen the menu and try again.";
const FAILED: &str =
    "The database connection could not be closed. Check the connection and try again.";

fn admission_matches(admission: &QueuedSqlAdmission, session: &LiveSession) -> bool {
    match admission {
        QueuedSqlAdmission::Legacy => true,
        QueuedSqlAdmission::Unavailable => false,
        QueuedSqlAdmission::ExactSql(expected) => {
            &QueuedSqlAdmission::snapshot(session) == expected
        }
        QueuedSqlAdmission::ExactAsk {
            owner,
            default_database,
        } => {
            QueuedSqlAdmission::snapshot(session).as_ref() == Some(owner)
                && session.database.as_ref() == Some(default_database)
        }
    }
}

fn current_driver(
    live: &Mutex<LiveSession>,
    target: &NativeQueryToolTarget,
    database: &str,
    admission: Option<&QueuedSqlAdmission>,
) -> Result<(Arc<dyn DatabaseDriver>, ConnectionHandle), &'static str> {
    let session = live.lock().map_err(|_| UNAVAILABLE)?;
    if admission.is_some_and(|admission| !admission_matches(admission, &session)) {
        return Err(CHANGED);
    }
    let driver = session.driver.as_ref().ok_or(UNAVAILABLE)?;
    if session.kv.is_some() || driver.driver_category() != DriverCategory::Sql {
        return Err(UNAVAILABLE);
    }
    if !session.is_open()
        || database.trim().is_empty()
        || session.generation != target.live_generation
        || session.connection.as_deref() != Some(target.current.connection_id.as_str())
        || session.database.as_deref() != Some(target.current.database.as_str())
        || !session
            .dashboard_databases
            .iter()
            .any(|known| known == database)
        || !driver.driver_type().eq_ignore_ascii_case(&target.engine)
    {
        return Err(CHANGED);
    }
    Ok((Arc::clone(driver), session.handle.clone().ok_or(CHANGED)?))
}

pub(super) fn available(
    live: &Mutex<LiveSession>,
    target: &NativeQueryToolTarget,
    database: &str,
) -> bool {
    current_driver(live, target, database, None).is_ok()
}

pub(super) async fn execute(
    live: &Mutex<LiveSession>,
    admission: &QueuedSqlAdmission,
    target: &NativeQueryToolTarget,
    database: &str,
) -> Result<bool, String> {
    let (driver, handle) =
        current_driver(live, target, database, Some(admission)).map_err(str::to_owned)?;
    driver
        .close_database(&handle, database)
        .await
        .map_err(|_| FAILED.to_owned())
}
