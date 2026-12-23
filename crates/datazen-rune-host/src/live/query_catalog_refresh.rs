//! Refresh completion and Navigator metadata over the already-open SQL handle.
//!
//! This deliberately reads a complete catalog without opening or replacing a
//! connection. The caller installs the result only after confirming that the
//! exact session owner is still current.

use super::live_table_targets::LiveTableTargets;
use datazen_driver_api::{ConnectionHandle, DatabaseDriver, TableType};
use datazen_ui_api::{Catalog, DatabaseNode, SchemaNode};

pub(super) struct Snapshot {
    pub catalog: Catalog,
    pub databases: Vec<String>,
    pub table_targets: LiveTableTargets,
}

pub(super) async fn read(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
) -> Result<Snapshot, String> {
    let databases = driver
        .get_databases(handle)
        .await
        .map_err(|error| error.to_string())?;
    let mut nodes = Vec::with_capacity(databases.len());
    let mut table_targets = LiveTableTargets::default();

    for database in &databases {
        let tables = driver
            .get_tables(handle, database, None)
            .await
            .map_err(|error| error.to_string())?;
        for table in &tables {
            table_targets.remember(database, table);
        }

        let mut schemas = driver
            .get_schemas(handle, database)
            .await
            .ok()
            .flatten()
            .unwrap_or_else(|| {
                let mut names: Vec<String> = tables
                    .iter()
                    .filter_map(|table| table.schema.clone())
                    .collect();
                names.sort();
                names.dedup();
                names
            });
        if schemas.is_empty() {
            schemas.push(database.clone());
        }

        let single_schema = schemas.len() == 1;
        let schema_nodes = schemas
            .into_iter()
            .map(|schema| {
                let mut node = SchemaNode {
                    name: schema,
                    tables: Vec::new(),
                    views: Vec::new(),
                };
                for table in tables.iter().filter(|table| {
                    !table.name.is_empty()
                        && table
                            .schema
                            .as_ref()
                            .map_or(single_schema, |name| *name == node.name)
                }) {
                    let names = match table.table_type {
                        TableType::View | TableType::MaterializedView => &mut node.views,
                        TableType::Table | TableType::SystemTable => &mut node.tables,
                    };
                    names.push(table.name.clone());
                    table_targets.remember_export_relation(database, &node.name, table);
                }
                node
            })
            .collect();
        nodes.push(DatabaseNode {
            name: database.clone(),
            schemas: schema_nodes,
        });
    }

    Ok(Snapshot {
        catalog: Catalog { databases: nodes },
        databases,
        table_targets,
    })
}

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

    let snapshot = read(driver.as_ref(), &handle).await?;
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
