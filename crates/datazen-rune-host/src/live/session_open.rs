//! Open and install one authoritative live session for the selected profile.
//!
//! The worker admits the request and validates profile tickets; here the
//! admitted connection owns its driver handle, tunnel, catalog, and leases
//! until the entire new session is ready to replace the old one.

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
};

use datazen::{
    connection::application::ConnectionService,
    execution::{
        application::orchestration::RuntimeConnectionUseCases,
        runtime::driver_registry::DriverRegistry,
    },
};
use datazen_driver_api::{ConnectionConfig, DatabaseDriver};
use datazen_driver_bundle::file as local_db;
use datazen_ui_api::Catalog;

use super::{
    live_restore, live_table_transaction, native_drop, native_kv, retained_kv, sql_catalog,
    LiveSession,
};

/// Open a connection and read its catalog: resolve the driver through the
/// registry, connect with the store's plaintext config, read databases and
/// tables through the driver's catalog contract, and keep the session for
/// the reads and commits that follow. The schema layer follows the
/// registry's own rule (metadata's derivation): the driver's schema names
/// when it has them, else one node named for the database — sqlite has no
/// schema level, so its tables sit under one.
pub(super) async fn open_connection(
    table_runtime: Option<&Arc<RuntimeConnectionUseCases>>,
    service: &ConnectionService,
    data_dir: &Path,
    registry: &DriverRegistry,
    session: &Arc<Mutex<LiveSession>>,
    schemas: &Arc<Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>>,
    retained: &mut retained_kv::Sessions,
    id: &str,
    generation: u32,
) -> Result<Catalog, String> {
    let scope = crate::host_connection_scope();
    let loaded = service.get(&scope, id).await;
    let mut config = match loaded {
        Ok(Some(config)) => config,
        other => {
            retained.invalidate(session, id).await?;
            return Err(other
                .err()
                .map(|e| e.to_string())
                .unwrap_or_else(|| format!("no connection '{id}' in the store")));
        }
    };
    if let Some(database) = config.database.as_deref().and_then(|configured| {
        let live = session.lock().ok()?;
        native_drop::reconnect_database(&live, id, configured)
    }) {
        config.database = Some(database);
    }
    open_connection_config(
        table_runtime,
        data_dir,
        registry,
        session,
        schemas,
        retained,
        id,
        generation,
        config,
    )
    .await
}

pub(super) async fn open_connection_config(
    table_runtime: Option<&Arc<RuntimeConnectionUseCases>>,
    data_dir: &Path,
    registry: &DriverRegistry,
    session: &Arc<Mutex<LiveSession>>,
    schemas: &Arc<Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>>,
    retained: &mut retained_kv::Sessions,
    id: &str,
    generation: u32,
    config: datazen_driver_api::ConnectionConfig,
) -> Result<Catalog, String> {
    let kv_config = retained_kv::fingerprint(&config)?;
    if retained.prepare(session, id, generation, kv_config).await? {
        schemas
            .lock()
            .map_err(|_| "the schema cache is unavailable")?
            .clear();
        return Ok(Catalog {
            databases: Vec::new(),
        });
    }
    let object_filter = datazen_ui_api::native_saved_object_filter::BoundedPrefs::new(
        datazen_ui_api::object_filter_from_options(config.options.as_ref()),
    );
    let driver = registry
        .get(&config.database_type)
        .await
        .ok_or_else(|| format!("no driver for '{}'", config.database_type))?;
    let kv_route = datazen_driver_api::driver_is_key_value(&config.database_type)
        .then(|| native_kv::configured_route(&config))
        .transpose()?;
    let (effective, tunnel) =
        crate::live_tunnels::route::open(data_dir, config.clone(), driver.as_ref()).await?;
    let handle = driver.connect(&effective).await.map_err(|error| {
        if tunnel.is_some() {
            "The database connection through the tunnel failed.".into()
        } else {
            error.to_string()
        }
    })?;
    if let Some(route) = kv_route {
        let databases = route.databases(driver.as_ref(), &handle).await;
        let mut kv_state = native_kv::KvSessionState::new(route.database, databases, route.cluster);
        kv_state.typed_create_standalone = route.standalone;
        kv_state.string_search_standalone = route.standalone;
        if let Some(runtime) = table_runtime {
            live_table_transaction::retire(runtime, session).await;
        }
        retained
            .install(
                session,
                LiveSession {
                    _tunnel: tunnel,
                    kv_config,
                    generation,
                    kv_epoch: Some(generation),
                    kv_state,
                    driver: Some(driver),
                    handle: Some(handle),
                    database: Some(route.catalog_name()),
                    connection: Some(id.to_owned()),
                    read_only: config.read_only,
                    object_filter,
                    ..Default::default()
                },
            )
            .await?;
        schemas
            .lock()
            .map_err(|_| "the schema cache is unavailable")?
            .clear();
        // Key discovery runs lazily outside the SQL catalog.
        return Ok(Catalog {
            databases: Vec::new(),
        });
    }
    let catalog_error = |error: datazen_driver_api::DriverError| {
        if tunnel.is_some() {
            "The database catalog could not be loaded through the tunnel.".into()
        } else {
            error.to_string()
        }
    };
    let sql_catalog::Snapshot {
        catalog,
        databases,
        table_targets,
    } = match sql_catalog::read(driver.as_ref(), &handle).await {
        Ok(snapshot) => snapshot,
        Err(error) => {
            let _ = driver.disconnect(handle).await;
            return Err(catalog_error(error));
        }
    };

    // A new session invalidates the old one's cached schemas.
    schemas.lock().expect("the schema lock").clear();
    // The session is the adapter's for the reads and commits that follow:
    // swap it in whole, replacing any earlier one.
    let database = config
        .database
        .as_ref()
        .filter(|name| databases.contains(name))
        .cloned()
        .or_else(|| databases.first().cloned());
    let dashboard_save_database_verified = dashboard_save_namespace_is_verified(
        config.database.as_deref(),
        database.as_deref(),
        &databases,
    );
    let has_workspace_sql_file = !config.read_only
        && live_restore::restore_capability(registry, &config.database_type)
            .await
            .is_some();
    #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
    let retained_report_source = match database.as_deref() {
        Some(namespace) if config.read_only && driver.supports_retained_report() => driver
            .retain_report_source(&handle, namespace)
            .await
            .ok()
            .map(Arc::from),
        _ => None,
    };
    let opened_file_identity = if local_db::supports(&config.database_type) {
        local_db::backup::source_identity(driver.as_ref(), &handle, local_db::CATALOG)
            .await
            .ok()
    } else {
        None
    };
    let query_databases = if config
        .database
        .as_deref()
        .is_none_or(|name| name.trim().is_empty())
        && databases.len() > 1
        && driver
            .schema_object_sql()
            .is_some_and(|provider| provider.supports_cross_database_objects())
    {
        database
            .as_ref()
            .map(|current| datazen_ui_api::QueryDatabaseContext {
                current: datazen_ui_api::NativeQueryDatabase {
                    connection_id: id.to_owned(),
                    database: current.clone(),
                },
                // These are the same database names whose live catalog calls
                // succeeded above, not names inferred from user input.
                choices: databases.clone(),
            })
    } else {
        None
    };
    let read_only = config.read_only;
    let workspace_sql_file_services = if has_workspace_sql_file && !databases.is_empty() {
        workspace_sql_file_service_keys(config, &databases, driver.as_ref())
    } else {
        HashMap::new()
    };
    if let Some(runtime) = table_runtime {
        live_table_transaction::retire(runtime, session).await;
    }
    retained
        .install(
            session,
            LiveSession {
                _tunnel: tunnel,
                generation,
                driver: Some(driver),
                handle: Some(handle),
                database,
                dashboard_save_database_verified,
                workspace_sql_file_services,
                dashboard_databases: databases,
                opened_file_identity,
                #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
                retained_report_source,
                query_databases,
                table_targets,
                connection: Some(id.to_owned()),
                read_only,
                object_filter,
                ..Default::default()
            },
        )
        .await?;
    Ok(catalog)
}

/// The open profile will not be used again. Reuse its typed endpoint for
/// every catalog database instead of copying the full connection per database.
fn workspace_sql_file_service_keys(
    mut target: ConnectionConfig,
    databases: &[String],
    driver: &dyn DatabaseDriver,
) -> HashMap<String, String> {
    use datazen::services::{migration_endpoint::checked_identify, schema_scope::metadata_schema};

    target.schema = metadata_schema(driver, None, None, target.schema.as_deref());
    databases
        .iter()
        .filter_map(|database| {
            target.database.get_or_insert_default().clone_from(database);
            let identity = checked_identify(&target, driver).ok()?;
            Some((database.clone(), identity.service_key))
        })
        .collect()
}

#[cfg(test)]
mod tests;

pub(super) fn dashboard_save_namespace_is_verified(
    configured: Option<&str>,
    active: Option<&str>,
    catalog: &[String],
) -> bool {
    let Some(active) = active.filter(|name| !name.trim().is_empty()) else {
        return false;
    };
    (configured == Some(active) && catalog.iter().any(|name| name == active))
        || matches!(catalog, [only] if only == active)
}
