//! One driver-neutral snapshot of the catalog and its scoped relation routes.
//!
//! Don't own or change the connection here: the opener decides cleanup and
//! tunnel error reporting, and the refresher owns admission and installation.

use super::live_table_targets::LiveTableTargets;
use datazen_driver_api::{ConnectionHandle, DatabaseDriver, DriverError, TableType};
use datazen_ui_api::{Catalog, DatabaseNode, SchemaNode};

pub(super) struct Snapshot {
    pub catalog: Catalog,
    pub databases: Vec<String>,
    pub table_targets: LiveTableTargets,
}

pub(super) async fn read(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
) -> Result<Snapshot, DriverError> {
    let databases = driver.get_databases(handle).await?;
    let mut nodes = Vec::with_capacity(databases.len());
    let mut table_targets = LiveTableTargets::default();

    for database in &databases {
        let tables = driver.get_tables(handle, database, None).await?;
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

#[cfg(test)]
mod tests;
