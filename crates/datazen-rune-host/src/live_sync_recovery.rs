//! Prepare a new, read-only Data Sync comparison from an uncertain history record.

use datazen_driver_bundle::file as local_db;
use std::path::Path;

use datazen::connection::application::ConnectionService;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::history::{HistoryService, MigrationRunRecord};
use datazen::migration::data_sync::{profile::SyncProfile, TableMapping};
use datazen_driver_api::ConnectionConfig;
use datazen_ui_api::native_transfer::{
    MigrationOperation, NativeMigrationHistoryRow, NativeSyncHistoryError as Error,
    NativeSyncHistoryRecovery as Recovery, NativeSyncHistoryReview as Review, TransferCatalog,
    TransferChoice,
};

use super::{live_migration_profiles::read_sync_profile, live_transfer};
use crate::history::migration_run_support::to_history_row;

pub(super) async fn prepare(
    history: &HistoryService,
    service: &ConnectionService,
    registry: &DriverRegistry,
    data_dir: &Path,
    selected: NativeMigrationHistoryRow,
    allowed_connections: Option<&[String]>,
) -> Result<Recovery, Error> {
    let run = read_selected_run(history, &selected).await?;
    let recovery = prepare_scope(service, registry, data_dir, &run, allowed_connections).await?;
    read_selected_run(history, &selected).await?;
    Ok(recovery)
}

async fn read_selected_run(
    history: &HistoryService,
    selected: &NativeMigrationHistoryRow,
) -> Result<MigrationRunRecord, Error> {
    let run = history
        .get_migration_run(&selected.id)
        .await
        .map_err(|_| Error::Unavailable)?
        .ok_or(Error::ChangedRun)?;
    if run.operation != MigrationOperation::DataSync.as_str()
        || run.outcome != "unknown"
        || selected.recovery_revision.is_none()
        || to_history_row(run.clone()).ok().as_ref() != Some(selected)
    {
        return Err(Error::ChangedRun);
    }
    Ok(run)
}

async fn prepare_scope(
    service: &ConnectionService,
    registry: &DriverRegistry,
    data_dir: &Path,
    run: &MigrationRunRecord,
    allowed_connections: Option<&[String]>,
) -> Result<Recovery, Error> {
    let saved = run
        .profile_id
        .as_deref()
        .and_then(|id| read_sync_profile(data_dir, id));
    let verified = saved.as_ref().filter(|profile| {
        run.profile_revision
            .as_deref()
            .and_then(|revision| chrono::DateTime::parse_from_rfc3339(revision).ok())
            .is_some_and(|revision| revision == profile.updated_at)
            && run
                .source_connection_id
                .as_ref()
                .is_none_or(|id| id == &profile.source_connection_id)
            && run
                .target_connection_id
                .as_ref()
                .is_none_or(|id| id == &profile.target_connection_id)
    });
    let source_id = run
        .source_connection_id
        .as_deref()
        .or_else(|| verified.map(|profile| profile.source_connection_id.as_str()));
    let target_id = run
        .target_connection_id
        .as_deref()
        .or_else(|| verified.map(|profile| profile.target_connection_id.as_str()));

    let source = connection(service, source_id).await?;
    let target = connection(service, target_id).await?;
    let allowed = |id: &str, config: &ConnectionConfig| {
        local_db::supports(&config.database_type)
            && allowed_connections.is_none_or(|ids| ids.iter().any(|current| current == id))
    };
    let source = source.filter(|(id, config)| allowed(id, config));
    let target = target.filter(|(id, config)| allowed(id, config));

    let pair = match (verified.and_then(single_table_scope), &source, &target) {
        (Some(pair), Some(source), Some(target)) => {
            let (source_catalog, target_catalog) = tokio::join!(
                catalog(registry, source, Some(pair.source_table.clone())),
                catalog(registry, target, Some(pair.target_table.clone())),
            );
            match (source_catalog, target_catalog) {
                (Some(source), Some(target)) if source.identity != target.identity => {
                    Some(Recovery::Restored { source, target })
                }
                _ => None,
            }
        }
        _ => None,
    };
    if let (Some(pair), Some(profile)) = (pair, verified) {
        // The profile may have changed while catalogs were read.
        if read_sync_profile(data_dir, &profile.id).as_ref() == Some(profile) {
            return Ok(pair);
        }
        return review_scope(
            registry,
            source.as_ref(),
            target.as_ref(),
            Review::ChangedProfile,
        )
        .await;
    }

    let reason = if verified.is_some() {
        Review::UnavailableScope
    } else if run.profile_id.is_some() {
        Review::ChangedProfile
    } else {
        Review::MissingProfile
    };
    review_scope(registry, source.as_ref(), target.as_ref(), reason).await
}

fn single_table_scope(profile: &SyncProfile) -> Option<&TableMapping> {
    let main = |database: Option<&str>, schema: Option<&str>| {
        database == Some(local_db::CATALOG)
            && schema.is_none_or(|name| name.is_empty() || name == local_db::CATALOG)
    };
    if !main(
        profile.source_database.as_deref(),
        profile.source_schema.as_deref(),
    ) || !main(
        profile.target_database.as_deref(),
        profile.target_schema.as_deref(),
    ) {
        return None;
    }
    let mut enabled = profile.tables.iter().filter(|mapping| mapping.enabled);
    let mapping = enabled.next()?;
    (enabled.next().is_none()
        && mapping.matching_columns.is_empty()
        && mapping.source_filter.is_none())
    .then_some(mapping)
}

async fn connection(
    service: &ConnectionService,
    id: Option<&str>,
) -> Result<Option<(String, ConnectionConfig)>, Error> {
    let Some(id) = id else {
        return Ok(None);
    };
    let scope = crate::host_connection_scope();
    service
        .get(&scope, id)
        .await
        .map_err(|_| Error::Unavailable)?
        .map(|config| Some((id.to_owned(), config)))
        .ok_or(Error::MissingConnection)
}

async fn catalog(
    registry: &DriverRegistry,
    (id, config): &(String, ConnectionConfig),
    table: Option<String>,
) -> Option<TransferCatalog> {
    live_transfer::sync_recovery_catalog(
        registry,
        config,
        TransferChoice {
            requested_scope: None,
            connection_id: id.clone(),
            table,
        },
    )
    .await
    .ok()
}

async fn review_scope(
    registry: &DriverRegistry,
    source: Option<&(String, ConnectionConfig)>,
    target: Option<&(String, ConnectionConfig)>,
    reason: Review,
) -> Result<Recovery, Error> {
    let (source, target) = tokio::join!(
        unselected_catalog(registry, source),
        unselected_catalog(registry, target),
    );
    Ok(Recovery::ReviewScope {
        source,
        target,
        reason,
    })
}

async fn unselected_catalog(
    registry: &DriverRegistry,
    endpoint: Option<&(String, ConnectionConfig)>,
) -> Option<TransferCatalog> {
    let mut catalog = catalog(registry, endpoint?, None).await?;
    catalog.choice.table = None;
    catalog.columns.clear();
    Some(catalog)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{FileMigrationRuns, FileQueryHistory};
    use datazen::history::MigrationRunRepository;
    use futures_executor::block_on;
    use std::sync::Arc;

    #[test]
    fn native_sync_recovery_refuses_a_changed_run_with_the_same_visible_fields() {
        let root = tempfile::tempdir().unwrap();
        let store = Arc::new(FileMigrationRuns::new(
            &root.path().join("migration-runs.json"),
        ));
        let history = HistoryService::new(
            Arc::new(FileQueryHistory::open(&root.path().join("query-history.json")).unwrap()),
            store.clone(),
        );
        let mut run = MigrationRunRecord {
            id: "d186c27d-4e8b-4691-a245-f94dcb96b076".into(),
            operation: MigrationOperation::DataSync.as_str().into(),
            status: "interrupted".into(),
            outcome: "unknown".into(),
            phase: "interrupted".into(),
            profile_id: None,
            profile_revision: None,
            source_connection_id: Some("original-source".into()),
            target_connection_id: Some("original-target".into()),
            started_at: "2026-11-29T10:00:00Z".into(),
            finished_at: None,
            selected_count: 1,
            committed_count: 0,
            failed_count: 0,
            conflict_count: 0,
            cancelled: false,
            rollback_outcome: "unknown".into(),
            error_summary: None,
            confirmed_data_rows: Vec::new(),
            recovery_target_digest: None,
            transfer_recovery_scope: None,
        };
        block_on(async {
            store.save(&run).await.unwrap();
            let selected = to_history_row(run.clone()).unwrap();
            assert_eq!(read_selected_run(&history, &selected).await.unwrap(), run);
            run.target_connection_id = Some("replacement-target".into());
            store.save(&run).await.unwrap();
            let replacement = to_history_row(run.clone()).unwrap();
            assert_ne!(replacement.recovery_revision, selected.recovery_revision);
            assert_eq!(
                replacement,
                NativeMigrationHistoryRow {
                    confirmed_data_rows: Vec::new(),
                    recovery_revision: replacement.recovery_revision,
                    ..selected.clone()
                }
            );
            assert_eq!(
                read_selected_run(&history, &selected).await,
                Err(Error::ChangedRun)
            );
        });
    }
}
