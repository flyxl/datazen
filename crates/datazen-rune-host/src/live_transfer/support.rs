//! Shared primitives for migration workers. Each caller owns its review and write policy.
use crate::history::migration_run_support::TerminalTransfer;
use datazen::connection::application::ConnectionService;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::migration::data_transfer::model::{TableExecutionOutcome, TransferExecutionResult};
use datazen_driver_api::{ConnectionConfig, ConnectionHandle, DatabaseDriver, TableSchema};
use datazen_driver_bundle::file as local_db;
use datazen_ui_api::native_transfer::{TransferChoice, TransferColumnType};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

pub(super) async fn read_profile(
    service: &ConnectionService,
    id: &str,
) -> Result<ConnectionConfig, String> {
    let scope = crate::host_connection_scope();
    service
        .get(&scope, id)
        .await
        .map_err(|_| "Could not read the saved connection profile.")?
        .ok_or_else(|| "The saved connection profile no longer exists.".into())
}

pub(super) async fn file_driver(
    registry: &DriverRegistry,
) -> Result<Arc<dyn DatabaseDriver>, String> {
    registry
        .get(&local_db::ENGINE.to_owned())
        .await
        .ok_or_else(|| local_db::DRIVER_UNAVAILABLE.into())
}

/// Release the handle on success and on every returned error, including a rejected review.
pub(super) async fn with_connection<T, E>(
    driver: &dyn DatabaseDriver,
    config: &ConnectionConfig,
    unavailable: E,
    use_handle: impl AsyncFnOnce(&ConnectionHandle) -> Result<T, E>,
) -> Result<T, E> {
    let handle = driver.connect(config).await.map_err(|_| unavailable)?;
    let result = use_handle(&handle).await;
    let _ = driver.disconnect(handle).await;
    result
}

pub(super) async fn selected_columns<E>(
    driver: &dyn DatabaseDriver,
    choice: &mut TransferChoice,
    tables: &[String],
    missing: E,
    read: impl AsyncFnOnce(&str) -> Result<TableSchema, E>,
) -> Result<(Vec<String>, Vec<TransferColumnType>, Vec<String>), E> {
    if choice
        .table
        .as_ref()
        .is_some_and(|name| !tables.contains(name))
    {
        return Err(missing);
    }
    let Some(name) = choice.table.as_ref().or_else(|| tables.first()) else {
        return Ok(Default::default());
    };
    let schema = read(name).await?;
    choice.table = Some(name.clone());
    let keys = schema.effective_primary_keys();
    let types = transfer_column_types(driver, &schema);
    let columns = schema
        .columns
        .into_iter()
        .map(|column| column.name)
        .collect();
    Ok((columns, types, keys))
}

fn transfer_column_types(
    driver: &dyn DatabaseDriver,
    table: &TableSchema,
) -> Vec<TransferColumnType> {
    use datazen::migration::data_transfer::{
        structure::inferred_create_native_type, transfer::adapter_registry::SyncAdapterRegistry,
    };
    let adapters = SyncAdapterRegistry::new();
    let source_type = driver.driver_type();
    let source = adapters
        .ensure_type(&source_type)
        .ok()
        .and_then(|_| adapters.get_source(&source_type));
    let targets: Vec<_> = datazen_driver_api::registered_migration_targets()
        .iter()
        .copied()
        .filter_map(|engine| {
            let engine = engine.to_owned();
            adapters.ensure_type(&engine).ok()?;
            Some((engine.clone(), adapters.get_target(&engine)?))
        })
        .collect();
    table
        .columns
        .iter()
        .map(|column| {
            let suggested_targets = source
                .as_ref()
                .map(|source| {
                    let ir = source.column_to_ir(column, None);
                    targets
                        .iter()
                        .map(|(engine, target)| {
                            (
                                engine.clone(),
                                inferred_create_native_type(&ir, target.as_ref()),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            TransferColumnType {
                column: column.name.clone(),
                source_native_type: column.data_type.clone(),
                suggested_targets,
            }
        })
        .collect()
}

/// Detached evidence from the existing transfer engine. The public Run reply
/// is still the same row count or error; History observes the richer result.
#[derive(Default)]
pub(super) struct TransferObservation {
    write_started: AtomicBool,
    result: Option<TransferExecutionResult>,
}

impl TransferObservation {
    pub(super) fn write_observer(&self) -> &AtomicBool {
        &self.write_started
    }

    pub(super) fn observe(&mut self, result: TransferExecutionResult) -> Result<u64, String> {
        // Keep the previously shipped result projection for both engines.
        let reply = if result.tables.len() == 1
            && result.tables[0].outcome == Some(TableExecutionOutcome::Committed)
            && !result.cancelled
            && !result.partial
        {
            Ok(result.rows_inserted)
        } else if result
            .tables
            .iter()
            .any(|table| table.outcome == Some(TableExecutionOutcome::Unknown))
        {
            Err("The commit outcome is unknown. Check the target before retrying.".into())
        } else {
            Err("The transfer did not commit. Check the mappings and table constraints.".into())
        };
        self.result = Some(result);
        reply
    }

    pub(super) fn terminal(&self) -> TerminalTransfer<'_> {
        match &self.result {
            Some(result) => TerminalTransfer::Observed(result),
            None => TerminalTransfer::WorkerError {
                write_started: self.write_started.load(Ordering::SeqCst),
            },
        }
    }
}

pub(super) fn fingerprint(plan: &impl serde::Serialize) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let frozen = serde_json::to_vec(plan).map_err(|_| "Could not freeze the transfer preview.")?;
    Ok(format!("{:x}", Sha256::digest(frozen)))
}
