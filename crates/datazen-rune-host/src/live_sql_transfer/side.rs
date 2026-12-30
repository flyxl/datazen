//! A reviewed endpoint. The source stays read-only and the physical identity
//! is rechecked on the newly opened handle before it can escape.
use super::*;
use crate::live::transfer_support;
use datazen_driver_bundle::file as local_db;

pub(in crate::live) struct Side {
    pub(in crate::live) scope: NativeSqlScope,
    pub(in crate::live) config: ConnectionConfig,
    pub(in crate::live) driver: Arc<dyn DatabaseDriver>,
    read_source: bool,
}

impl Side {
    pub(in crate::live) async fn load(
        service: &ConnectionService,
        registry: &DriverRegistry,
        reviewed: &TransferEndpoint,
        side: TransferSide,
    ) -> Result<Self, String> {
        let config = transfer_support::read_profile(service, &reviewed.connection_id).await?;
        let read_source = side == TransferSide::Source;
        if reviewed.sql_scope.is_none() {
            let config = local_db::validate_transfer_profile(config)?;
            let scope = NativeSqlScope {
                engine: config.database_type.clone(),
                database: local_db::CATALOG.to_owned(),
                schema: None,
            };
            return Ok(Self {
                config,
                scope,
                read_source,
                driver: transfer_support::file_driver(registry).await?,
            });
        }
        let scope = match (&reviewed.sql_scope, reviewed.explicit_scope) {
            (Some(requested), true) if !read_source => transfer_target_scope(&config, requested)?,
            (Some(requested), true) => scope_for_selection(&config, requested)?,
            _ => scope(&config)?,
        };
        if Some(&scope) != reviewed.sql_scope.as_ref() {
            return Err("The selected connection scope changed. Select the table again.".into());
        }
        let driver = driver(registry, &scope).await?;
        Ok(Self {
            scope,
            config,
            driver,
            read_source,
        })
    }

    pub(in crate::live) async fn open(
        &self,
        endpoint: &TransferEndpoint,
        read_only: bool,
    ) -> Result<ConnectionHandle, String> {
        if self.read_source && !read_only {
            return Err("The transfer source can only be opened read-only.".into());
        }
        if !read_only && self.config.read_only {
            return Err("The target is read-only.".into());
        }
        let file = local_db::supports(&self.scope.engine);
        let (config, failed, changed) = if file {
            local_db::validate_named_file(&self.config, &endpoint.identity)?;
            let mut config = self.config.clone();
            config.read_only = read_only;
            (config, local_db::OPEN_FAILED, local_db::NAMED_FILE_CHANGED)
        } else {
            (
                config_for_scope(self.config.clone(), &self.scope, read_only)?,
                "Could not open the selected database.",
                "The selected database identity could not be reverified. Select it again.",
            )
        };
        let handle = self.driver.connect(&config).await.map_err(|_| failed)?;
        let actual = identity(self.driver.as_ref(), &handle, &self.scope).await;
        if actual.as_deref() != Ok(endpoint.identity.as_str())
            || (file && local_db::validate_named_file(&config, &endpoint.identity).is_err())
        {
            let _ = self.driver.disconnect(handle).await;
            return Err(changed.into());
        }
        Ok(handle)
    }

    pub(in crate::live) async fn catalog(
        &self,
        handle: &ConnectionHandle,
    ) -> Result<Vec<TableInfo>, String> {
        catalog_entries(self.driver.as_ref(), handle, &self.scope).await
    }

    pub(in crate::live) async fn schema(
        &self,
        handle: &ConnectionHandle,
        table: &str,
    ) -> Result<TableSchema, String> {
        schema(self.driver.as_ref(), handle, &self.scope, table).await
    }

    pub(in crate::live) fn endpoint(&self, handle: &ConnectionHandle) -> Endpoint {
        Endpoint {
            db_session_id: handle.id.clone(),
            database: self.scope.database.clone(),
            schema: self.scope.schema.clone(),
        }
    }
}
