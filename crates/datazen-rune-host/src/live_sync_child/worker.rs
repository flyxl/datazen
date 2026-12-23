use super::{
    live_data_sync, live_migration_profiles, live_sync, live_sync_recovery, live_transfer,
    live_transfer_sql_file, schema_deploy, schema_objects, Envelope, Request,
};
use crate::history::migration_run_support::{read_native_migration_history, READ_ERROR};
use datazen::connection::application::ConnectionService;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::history::HistoryService;
use datazen_ui_api::{
    native_migration_profiles, native_transfer::NativeSyncHistoryError, AdapterDelivery,
};
use std::{
    path::Path,
    sync::{atomic::Ordering, Arc},
};

impl Envelope {
    pub(in super::super) async fn run(
        self,
        service: &ConnectionService,
        registry: &Arc<DriverRegistry>,
        history: &HistoryService,
        data_dir: &Path,
        sync_ports: Option<&live_data_sync::ExecutionPorts<'_>>,
    ) {
        if !self.alive.load(Ordering::Acquire) {
            return;
        }
        let result = match self.request {
            Request::SyncJobs => AdapterDelivery::NativeDataSyncJobsRead(
                live_data_sync::recent_apply_jobs(sync_ports.and_then(|ports| ports.jobs)).await,
            ),
            Request::SaveSchemaConfig {
                epoch,
                endpoints,
                config,
                destination,
            } => AdapterDelivery::NativeSchemaConfigSaved {
                epoch,
                result: schema_objects::save_config(
                    service,
                    registry,
                    endpoints,
                    config,
                    destination,
                )
                .await,
            },
            Request::History { epoch, operation } => AdapterDelivery::NativeMigrationHistoryRead {
                epoch,
                operation,
                result: read_native_migration_history(history, operation).await,
            },
            Request::Profiles {
                epoch,
                kind,
                request,
                allowed,
            } => AdapterDelivery::NativeMigrationProfiles {
                epoch,
                kind,
                result: live_migration_profiles::run(
                    data_dir,
                    service,
                    Some(&allowed),
                    kind,
                    request,
                )
                .await,
            },

            Request::RecoverHistory {
                epoch,
                run,
                allowed,
            } => AdapterDelivery::NativeSyncHistoryRecovered {
                epoch,
                result: live_sync_recovery::prepare(
                    history,
                    service,
                    registry,
                    data_dir,
                    run,
                    Some(&allowed),
                )
                .await,
            },
            Request::Catalog {
                epoch,
                side,
                choice,
                allow_sql,
                target_scope,
            } => AdapterDelivery::NativeTransferRead {
                epoch,
                side,
                result: live_transfer::catalog(
                    service,
                    registry,
                    choice,
                    allow_sql,
                    side,
                    target_scope,
                )
                .await,
            },
            Request::SyncCatalog {
                epoch,
                side,
                choice,
            } => AdapterDelivery::NativeTransferRead {
                epoch,
                side,
                result: live_data_sync::catalog(service, registry, choice).await,
            },
            Request::DataSync {
                epoch,
                request,
                session,
                cancelled,
            } => AdapterDelivery::NativeDataSync {
                epoch,
                result: match sync_ports {
                    Some(ports) => {
                        session
                            .run(registry, ports, request, cancelled, &|job| {
                                if self.alive.load(Ordering::Acquire) {
                                    let _ = self.reply.send(
                                        AdapterDelivery::NativeDataSyncJobProgress { epoch, job },
                                    );
                                }
                            })
                            .await
                    }
                    None => Err("The Data Sync execution ports are unavailable.".into()),
                },
            },
            Request::Table {
                epoch,
                side,
                choice,
                expected_identity,
            } => AdapterDelivery::NativeTransferRead {
                epoch,
                side,
                result: live_transfer::named_sqlite_catalog(
                    service,
                    registry,
                    choice,
                    &expected_identity,
                )
                .await,
            },
            Request::Preview { epoch, request } => AdapterDelivery::NativeSyncPreviewed {
                epoch,
                result: live_sync::preview(service, registry, request).await,
            },
            Request::SchemaCatalog {
                epoch,
                side,
                choice,
                expected_file,
            } => AdapterDelivery::SqliteSchemaCatalogRead {
                epoch,
                side,
                result: live_transfer::schema_catalog(
                    service,
                    registry,
                    choice,
                    expected_file.as_deref(),
                )
                .await,
            },
            Request::Compare { epoch, request } => AdapterDelivery::NativeSchemaCompared {
                epoch,
                result: live_transfer::compare_schema(service, registry, request).await,
            },
            Request::SchemaObjects { epoch, endpoints } => {
                AdapterDelivery::NativeSchemaObjectsRead {
                    epoch,
                    result: schema_objects::read(service, registry, endpoints).await,
                }
            }
            Request::CompareUnifiedSchemaTable {
                epoch,
                endpoints,
                source_table,
                target_table,
                target_exists,
            } => AdapterDelivery::NativeSchemaCompared {
                epoch,
                result: schema_objects::compare_table(
                    service,
                    registry,
                    endpoints,
                    source_table,
                    target_table,
                    target_exists,
                )
                .await,
            },
            Request::PrepareUnifiedSchemaPlan {
                epoch,
                request,
                review,
            } => AdapterDelivery::NativeSchemaPlanPrepared {
                epoch,
                result: schema_objects::prepare(service, registry, request, review).await,
            },
            Request::DeployUnifiedSchemaPlan {
                epoch,
                request,
                review,
            } => AdapterDelivery::NativeSchemaPlanDeployed {
                epoch,
                result: schema_objects::deploy(service, registry, history, request, *review).await,
            },
            Request::PrepareSchemaPlan {
                epoch,
                request,
                review,
            } => AdapterDelivery::NativeSchemaPlanPrepared {
                epoch,
                result: schema_deploy::prepare(service, registry, request, review).await,
            },
            Request::DeploySchemaPlan {
                epoch,
                request,
                review,
            } => AdapterDelivery::NativeSchemaPlanDeployed {
                epoch,
                result: schema_deploy::deploy(service, registry, history, request, *review).await,
            },
            Request::ReviewTransfer { epoch, request } => AdapterDelivery::NativeTransferReviewed {
                epoch,
                result: live_transfer::review(service, registry, request).await,
            },
            Request::RunTransfer { epoch, request } => AdapterDelivery::NativeTransferFinished {
                epoch,
                result: live_transfer::run(service, registry, history, request).await,
            },
            Request::DatabaseTransfer {
                epoch,
                request,
                session,
                cancelled,
            } => {
                let result = match sync_ports.and_then(|ports| ports.jobs) {
                    Some(jobs) => {
                        session
                            .run(service, registry, history, jobs, request, cancelled)
                            .await
                    }
                    None => Err("The local Data Transfer job host is unavailable.".into()),
                };
                AdapterDelivery::NativeDatabaseTransfer { epoch, result }
            }
            Request::ReviewSqlFile {
                epoch,
                request,
                path,
            } => AdapterDelivery::NativeTransferSqlFileReviewed {
                epoch,
                result: live_transfer_sql_file::review(service, registry, request, path).await,
            },
            Request::RunSqlFile {
                epoch,
                request,
                path,
                cancelled,
            } => AdapterDelivery::NativeTransferSqlFileFinished {
                epoch,
                result: live_transfer_sql_file::run(
                    service, registry, history, request, path, cancelled,
                )
                .await,
            },
        };
        if self.alive.load(Ordering::Acquire) {
            let _ = self.reply.send(result);
        }
    }

    pub(in super::super) fn unavailable(self) {
        if !self.alive.load(Ordering::Acquire) {
            return;
        }
        let message = || "The Data Sync window worker could not start.".to_owned();
        let delivery = match self.request {
            Request::SyncJobs => AdapterDelivery::NativeDataSyncJobsRead(Err(message())),
            Request::SaveSchemaConfig { epoch, .. } => AdapterDelivery::NativeSchemaConfigSaved {
                epoch,
                result: Err("The Schema Compare worker could not start.".into()),
            },
            Request::History { epoch, operation } => AdapterDelivery::NativeMigrationHistoryRead {
                epoch,
                operation,
                result: Err(READ_ERROR.into()),
            },
            Request::Profiles { epoch, kind, .. } => AdapterDelivery::NativeMigrationProfiles {
                epoch,
                kind,
                result: Err(native_migration_profiles::Error::Unavailable),
            },
            Request::RecoverHistory { epoch, .. } => AdapterDelivery::NativeSyncHistoryRecovered {
                epoch,
                result: Err(NativeSyncHistoryError::Unavailable),
            },
            Request::DataSync { epoch, .. } => AdapterDelivery::NativeDataSync {
                epoch,
                result: Err("The Data Sync window worker could not start.".into()),
            },
            Request::SyncCatalog { epoch, side, .. }
            | Request::Catalog { epoch, side, .. }
            | Request::Table { epoch, side, .. } => AdapterDelivery::NativeTransferRead {
                epoch,
                side,
                result: Err(message()),
            },
            Request::Preview { epoch, .. } => AdapterDelivery::NativeSyncPreviewed {
                epoch,
                result: Err(message()),
            },
            Request::SchemaCatalog { epoch, side, .. } => {
                AdapterDelivery::SqliteSchemaCatalogRead {
                    epoch,
                    side,
                    result: Err(live_transfer::schema_catalog_reselect()),
                }
            }
            Request::CompareUnifiedSchemaTable { epoch, .. } | Request::Compare { epoch, .. } => {
                AdapterDelivery::NativeSchemaCompared {
                    epoch,
                    result: Err("The Schema Diff window worker could not start.".into()),
                }
            }
            Request::SchemaObjects { epoch, .. } => AdapterDelivery::NativeSchemaObjectsRead {
                epoch,
                result: Err("The Schema Compare worker could not start.".into()),
            },
            Request::PrepareUnifiedSchemaPlan { epoch, .. }
            | Request::PrepareSchemaPlan { epoch, .. } => {
                AdapterDelivery::NativeSchemaPlanPrepared {
                    epoch,
                    result: Err("The Schema Compare window worker could not start.".into()),
                }
            }
            Request::DeployUnifiedSchemaPlan { epoch, .. }
            | Request::DeploySchemaPlan { epoch, .. } => {
                AdapterDelivery::NativeSchemaPlanDeployed {
                    epoch,
                    result: Err("The Schema Compare window worker could not start.".into()),
                }
            }
            Request::ReviewTransfer { epoch, .. } => AdapterDelivery::NativeTransferReviewed {
                epoch,
                result: Err("The Transfer window worker could not start.".into()),
            },
            Request::RunTransfer { epoch, .. } => AdapterDelivery::NativeTransferFinished {
                epoch,
                result: Err("The Transfer window worker could not start.".into()),
            },
            Request::DatabaseTransfer {
                epoch,
                session,
                cancelled,
                ..
            } => {
                session.finish(&cancelled);
                AdapterDelivery::NativeDatabaseTransfer {
                    epoch,
                    result: Err("The Transfer window worker could not start.".into()),
                }
            }
            Request::ReviewSqlFile { epoch, .. } => {
                AdapterDelivery::NativeTransferSqlFileReviewed {
                    epoch,
                    result: Err("The Transfer window worker could not start.".into()),
                }
            }
            Request::RunSqlFile { epoch, .. } => AdapterDelivery::NativeTransferSqlFileFinished {
                epoch,
                result: Err("The Transfer window worker could not start.".into()),
            },
        };
        let _ = self.reply.send(delivery);
    }
}
