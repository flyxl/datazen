//! Refresh completion and Navigator metadata over the already-open SQL handle.
//!
//! This deliberately reads a complete catalog without opening or replacing a
//! connection. The caller installs the result only after confirming that the
//! exact session owner is still current.

use super::sql_catalog;
use datazen_ui_api::Catalog;

pub(super) async fn refresh(
    session: &std::sync::Arc<std::sync::Mutex<super::LiveSession>>,
    schemas: &std::sync::Arc<
        std::sync::Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>,
    >,
    admission: &super::QueuedSqlAdmission,
    connection_id: &str,
) -> Result<Catalog, String> {
    let (owner, driver, handle) = {
        let live = session
            .lock()
            .map_err(|_| "The SQL session is unavailable.")?;
        let owner = super::QueuedSqlAdmission::snapshot(&live)
            .ok_or_else(|| "Open the SQL connection and try again.".to_owned())?;
        if !matches!(admission, super::QueuedSqlAdmission::ExactSql(Some(expected)) if expected == &owner)
            || owner.connection != connection_id
        {
            return Err("The SQL connection changed before metadata refresh started.".into());
        }
        let driver = live
            .driver
            .as_ref()
            .filter(|driver| driver.driver_category() == datazen_driver_api::DriverCategory::Sql)
            .cloned()
            .ok_or_else(|| "Open a SQL connection and try again.".to_owned())?;
        let handle = live
            .handle
            .clone()
            .ok_or_else(|| "Open the SQL connection and try again.".to_owned())?;
        (owner, driver, handle)
    };

    let snapshot = sql_catalog::read(driver.as_ref(), &handle)
        .await
        .map_err(|error| error.to_string())?;
    let mut live = session
        .lock()
        .map_err(|_| "The SQL session is unavailable.")?;
    if super::QueuedSqlAdmission::snapshot(&live).as_ref() != Some(&owner)
        || live.connection.as_deref() != Some(connection_id)
    {
        return Err("The SQL connection changed during metadata refresh.".into());
    }
    if live
        .database
        .as_deref()
        .is_some_and(|active| !snapshot.databases.iter().any(|database| database == active))
    {
        return Err("The active database was not present in the refreshed catalog.".into());
    }
    if live.query_databases.as_ref().is_some_and(|context| {
        !snapshot
            .databases
            .iter()
            .any(|database| database == &context.current.database)
    }) {
        return Err("The active query database was not present in the refreshed catalog.".into());
    }
    let mut schema_cache = schemas
        .lock()
        .map_err(|_| "The schema cache is unavailable.")?;
    schema_cache.clear();

    live.dashboard_databases = snapshot.databases.clone();
    live.dashboard_save_database_verified &= live
        .database
        .as_ref()
        .is_some_and(|active| snapshot.databases.iter().any(|database| database == active));
    if let Some(context) = live.query_databases.as_mut() {
        context.choices = snapshot.databases;
    }
    live.table_targets = snapshot.table_targets;
    Ok(snapshot.catalog)
}
