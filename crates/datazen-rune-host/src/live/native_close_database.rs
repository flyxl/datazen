//! Per-database driver resource close for the Native Navigator menu.

use super::{
    sql_jobs::{Access, SqlAction},
    LiveSession, QueuedSqlAdmission,
};
use datazen_driver_api::{ConnectionHandle, DatabaseDriver};
use datazen_ui_api::NativeQueryToolTarget;
use std::sync::{Arc, Mutex};

pub(super) const UNAVAILABLE: &str =
    "Database resource maintenance is unavailable for this connection.";
const CHANGED: &str = "The active database connection changed. Reopen the menu and try again.";
const FAILED: &str =
    "The database connection could not be closed. Check the connection and try again.";

fn current_driver(
    live: &Mutex<LiveSession>,
    target: &NativeQueryToolTarget,
    database: &str,
    admission: Option<&QueuedSqlAdmission>,
) -> Result<(Arc<dyn DatabaseDriver>, ConnectionHandle), &'static str> {
    let session = live.lock().map_err(|_| UNAVAILABLE)?;
    let driver = SqlAction {
        unavailable: UNAVAILABLE,
        changed: CHANGED,
    }
    .query_tool_driver(&session, admission, target, Some(database), Access::Close)?;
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
