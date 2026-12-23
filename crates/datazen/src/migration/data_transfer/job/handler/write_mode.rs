//! Destructive table replacement for Data Transfer Job execution.

use std::collections::HashMap;

use crate::jobs::job::CommitBoundary;
use crate::migration::data_transfer::model::{TableInspectResult, TransferJob};
use crate::migration::data_transfer::structure::drop_and_recreate_table;
use crate::migration::data_transfer::structure::DropCreateFailure;
use crate::shared::clock::Clock;
use datazen_driver_api::{
    ConnectionHandle, DatabaseDriver, SyncSourceAdapter, SyncTargetAdapter, TableSchema,
};
use sha2::{Digest, Sha256};

use crate::migration::data_transfer::job::checkpoint::commit_boundary;

pub(super) enum DropCreateOutcome {
    Applied(CommitBoundary),
    NotStarted(String),
    Unknown(String),
}

pub(super) async fn apply_drop_create(
    clock: &dyn Clock,
    job: &TransferJob,
    table: &TableInspectResult,
    source_schemas: &HashMap<String, TableSchema>,
    source_adapter: Option<&dyn SyncSourceAdapter>,
    target_adapter: Option<&dyn SyncTargetAdapter>,
    source_driver: &dyn DatabaseDriver,
    source_handle: &ConnectionHandle,
    target_driver: &dyn DatabaseDriver,
    target_handle: &ConnectionHandle,
) -> DropCreateOutcome {
    let Some(source_adapter) = source_adapter else {
        return DropCreateOutcome::NotStarted("source sync adapter is unavailable".into());
    };
    let Some(target_adapter) = target_adapter else {
        return DropCreateOutcome::NotStarted("target sync adapter is unavailable".into());
    };
    match drop_and_recreate_table(
        source_adapter,
        target_adapter,
        source_driver,
        source_handle,
        target_driver,
        target_handle,
        table,
        job,
        source_schemas,
        None,
    )
    .await
    {
        Ok(()) => {
            let operation = format!(
                "drop-create\0{}\0{}",
                table.source_table, table.target_table
            );
            let digest = format!("{:x}", Sha256::digest(operation.as_bytes()));
            DropCreateOutcome::Applied(commit_boundary(
                clock,
                "data",
                &format!("{}#drop-create", table.source_table),
                &digest,
                0,
                "target-ddl-ack",
                "sha256:drop-create",
                None,
            ))
        }
        Err(DropCreateFailure::NotStarted(error)) => {
            DropCreateOutcome::NotStarted(error.to_string())
        }
        Err(DropCreateFailure::Unknown(error)) => DropCreateOutcome::Unknown(error.to_string()),
    }
}
