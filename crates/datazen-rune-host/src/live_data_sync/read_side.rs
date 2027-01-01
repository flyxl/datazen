use datazen_driver_bundle::file as local_db;
use std::{collections::HashSet, sync::Arc};

use datazen::{
    connection::application::ConnectionService,
    execution::runtime::driver_registry::DriverRegistry,
    migration::data_sync::{check_table_gate, require_data_sync_family},
};
use datazen_driver_api::{ConnectionHandle, DatabaseDriver, TableSchema, TableType};
use datazen_ui_api::{
    native_data_sync::TablePair,
    native_transfer::{NativeSqlScope, TransferEndpoint},
};

use super::compare::{reviewed_server_scope, supported_engine};

pub(super) struct ReadSide {
    pub(super) driver: Arc<dyn DatabaseDriver>,
    pub(super) handle: ConnectionHandle,
    pub(super) engine: String,
    pub(super) database: String,
    pub(super) schema: Option<String>,
    pub(super) read_only: bool,
}

impl ReadSide {
    pub(super) async fn open(
        service: &ConnectionService,
        registry: &DriverRegistry,
        endpoint: &TransferEndpoint,
    ) -> Result<Self, String> {
        Self::open_scope(
            service,
            registry,
            &endpoint.connection_id,
            &endpoint.identity,
            endpoint.explicit_scope,
            endpoint.sql_scope.as_ref(),
        )
        .await
    }

    pub(super) async fn open_scope(
        service: &ConnectionService,
        registry: &DriverRegistry,
        connection_id: &str,
        identity: &str,
        explicit_scope: bool,
        sql_scope: Option<&NativeSqlScope>,
    ) -> Result<Self, String> {
        let mut config = match sql_scope {
            None => super::super::live_transfer::profile(service, connection_id).await?,
            Some(_) => super::super::transfer_support::read_profile(service, connection_id).await?,
        };
        crate::live_tunnels::require_direct_native_connection(&config)?;
        let engine = config.database_type.clone();
        if !supported_engine(&engine) {
            return Err("The selected driver does not support Data Sync.".into());
        }
        let driver = registry
            .get(&engine)
            .await
            .ok_or("The Data Sync driver is unavailable.")?;
        let (database, schema) = match sql_scope {
            Some(reviewed) if !local_db::supports(&engine) => {
                let current =
                    reviewed_server_scope(driver.as_ref(), &config, reviewed, explicit_scope)?;
                config.database = Some(current.database.clone());
                config.schema.clone_from(&current.schema);
                (current.database, current.schema)
            }
            None if local_db::supports(&engine) && !explicit_scope => {
                (local_db::CATALOG.into(), None)
            }
            _ => return Err("Select a database and schema for Data Sync.".into()),
        };
        let read_only = config.read_only;
        config.read_only = true;
        let handle = driver
            .connect(&config)
            .await
            .map_err(|_| "Could not open the selected database read-only.")?;
        let verified = driver
            .physical_database_identity(&handle, &database)
            .await
            .ok()
            .flatten()
            .is_some_and(|actual| actual == identity);
        if !verified {
            let _ = driver.disconnect(handle).await;
            return Err("The selected database identity changed. Select it again.".into());
        }
        Ok(Self {
            driver,
            handle,
            engine,
            database,
            schema,
            read_only,
        })
    }

    pub(super) async fn close(self) {
        let _ = self.driver.disconnect(self.handle).await;
    }

    pub(super) async fn table_names(&self) -> Result<HashSet<String>, String> {
        self.driver
            .get_tables(&self.handle, &self.database, self.schema.as_deref())
            .await
            .map(|tables| {
                tables
                    .into_iter()
                    .filter(|table| {
                        matches!(table.table_type, TableType::Table)
                            && self
                                .schema
                                .as_ref()
                                .is_none_or(|schema| table.schema.as_ref() == Some(schema))
                    })
                    .map(|table| table.name)
                    .collect()
            })
            .map_err(|_| "Could not verify the selected Data Sync table catalog.".into())
    }

    pub(super) async fn table_schema(&self, table: &str) -> Result<TableSchema, String> {
        self.driver
            .get_table_schema(&self.handle, table, &self.database, self.schema.as_deref())
            .await
            .map_err(|_| "Could not verify the selected Data Sync table structure.".into())
    }
}

pub(super) fn distinct_endpoints(
    source_endpoint: &TransferEndpoint,
    target_endpoint: &TransferEndpoint,
) -> Result<(), String> {
    distinct_scopes(
        &source_endpoint.identity,
        source_endpoint.sql_scope.as_ref(),
        &target_endpoint.identity,
        target_endpoint.sql_scope.as_ref(),
    )
}

pub(super) fn distinct_scopes(
    source_identity: &str,
    source_scope: Option<&NativeSqlScope>,
    target_identity: &str,
    target_scope: Option<&NativeSqlScope>,
) -> Result<(), String> {
    if source_identity == target_identity
        && source_scope.and_then(|scope| scope.schema.as_ref())
            == target_scope.and_then(|scope| scope.schema.as_ref())
    {
        return Err("Select different source and target database or schema scopes.".into());
    }
    Ok(())
}

pub(super) async fn table_schemas(
    source: &ReadSide,
    target: &ReadSide,
    table: &TablePair,
) -> Result<(TableSchema, TableSchema), String> {
    let source_names = source.table_names().await?;
    let target_names = target.table_names().await?;
    require_table_pair(&source_names, &target_names, table)?;
    Ok((
        source.table_schema(&table.source_table).await?,
        target.table_schema(&table.target_table).await?,
    ))
}

pub(super) fn require_table_pair(
    source_names: &HashSet<String>,
    target_names: &HashSet<String>,
    table: &TablePair,
) -> Result<(), String> {
    if source_names.contains(&table.source_table) && target_names.contains(&table.target_table) {
        Ok(())
    } else {
        Err("A selected Data Sync base table no longer exists in its scope.".into())
    }
}

pub(super) fn table_keys(
    family: &str,
    source_schema: &TableSchema,
    target_schema: &TableSchema,
) -> Result<Vec<String>, String> {
    check_table_gate(family, source_schema, target_schema)
        .into_result()
        .map_err(|_| "A selected pair has incompatible columns or primary keys.".into())
}

pub(super) fn comparison_family(source: &ReadSide, target: &ReadSide) -> Result<String, String> {
    if local_db::supports(&source.engine) && local_db::supports(&target.engine) {
        Ok(local_db::ENGINE.into())
    } else {
        require_data_sync_family(&source.engine, &target.engine)
            .map_err(|_| "Choose two databases from the same supported Data Sync family.".into())
    }
}
