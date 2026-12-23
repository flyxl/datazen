//! Native policy binding for the shared durable SQL restore job.
use std::{path::PathBuf, sync::Arc};

use datazen::{
    connection::application::ConnectionService,
    execution::{
        application::orchestration::RuntimeConnectionUseCases,
        runtime::artifact::FileArtifactRepository,
        target::{ExecutionTarget, NamespaceTarget},
    },
    jobs::{
        job::{JobDefinition, JobState},
        EndpointRef, EndpointRole,
    },
    restore_gateway::{RestoreAuthorization, RuntimeRestoreGateway},
    restore_job::{
        restore_failure_summary, RestoreApplyJob, RestorePlan, RestoreRejection, RESTORE_APPLY_KIND,
    },
    services::migration_endpoint::checked_identify,
    shared::{
        context::{OwnerRef, RequestContext},
        id::{ConnectionId, IdempotencyKey, JobId, WorkerId},
    },
};
use datazen_driver_api::{restore_sql, ConnectionConfig, DatabaseDriver};

use super::native_safe_mode;

const TARGET_CHANGED: &str = "The restore target changed or is unavailable.";
const JOB_UNAVAILABLE: &str = "Restore job storage is unavailable.";

pub(super) struct RestoreHost {
    pub service: Arc<ConnectionService>,
    pub profiles: Arc<crate::backend::HostProfiles>,
    pub runtime: Arc<RuntimeConnectionUseCases>,
    pub registry: Arc<datazen::execution::runtime::driver_registry::DriverRegistry>,
    pub directory: PathBuf,
}

pub(super) struct ReviewedTarget {
    target: ExecutionTarget,
    revision: u64,
    service_key: String,
    driver: Arc<dyn DatabaseDriver>,
    capability: String,
}

impl ReviewedTarget {
    pub(super) fn service_key(&self) -> &str {
        &self.service_key
    }
}

pub(super) async fn restore_capability(
    registry: &datazen::execution::runtime::driver_registry::DriverRegistry,
    engine: &datazen_driver_api::DatabaseType,
) -> Option<String> {
    registry
        .resource_provider(engine)
        .await
        .ok()
        .and_then(|provider| {
            provider
                .capabilities()
                .snapshot
                .confirmed
                .get(restore_sql::CAPABILITY_KEY)
                .cloned()
        })
        .filter(|profile| {
            matches!(
                profile.as_str(),
                restore_sql::TRANSACTIONAL | restore_sql::IMPLICIT_COMMIT
            )
        })
}

impl RestoreHost {
    pub async fn list_profiles(&self) -> Result<Vec<datazen_ui_api::BackupWindowProfile>, String> {
        let profiles = self
            .service
            .list_redacted(&crate::host_connection_scope())
            .await
            .map_err(|_| TARGET_CHANGED.to_owned())?;
        let mut result = Vec::new();
        for profile in profiles {
            if self
                .registry
                .resource_provider(&profile.database_type)
                .await
                .ok()
                .is_some_and(|provider| {
                    provider
                        .capabilities()
                        .snapshot
                        .confirmed
                        .contains_key(restore_sql::CAPABILITY_KEY)
                })
            {
                result.push(datazen_ui_api::BackupWindowProfile {
                    connection: datazen_ui_api::ConnectionProfile {
                        id: profile.id,
                        name: profile.name,
                        engine: profile.database_type,
                        host: profile.host,
                    },
                    database: profile.database,
                    group: profile.group,
                    pinned: profile.pinned,
                });
            }
        }
        Ok(result)
    }

    pub async fn review_configured(
        &self,
        id: &str,
        database: Option<&str>,
    ) -> Result<(String, ReviewedTarget), String> {
        let config = self.config(id).await?;
        let database = database
            .or(config.database.as_deref())
            .filter(|name| !name.trim().is_empty())
            .ok_or_else(|| "Set the target database in the connection settings.".to_owned())?
            .to_owned();
        let reviewed = self.review(id, &database).await?;
        Ok((database, reviewed))
    }

    async fn config(&self, id: &str) -> Result<ConnectionConfig, String> {
        let config = self
            .service
            .get(&crate::host_connection_scope(), id)
            .await
            .map_err(|_| TARGET_CHANGED.to_owned())?
            .ok_or_else(|| TARGET_CHANGED.to_owned())?;
        let safe_mode = crate::settings::read_log_document(&self.directory)
            .map_or(true, |settings| native_safe_mode(&settings));
        if safe_mode
            || config.read_only
            || crate::live_tunnels::require_direct_native_connection(&config).is_err()
        {
            return Err("Restore requires a writable direct connection and Safe Mode off.".into());
        }
        Ok(config)
    }

    pub async fn review(&self, id: &str, database: &str) -> Result<ReviewedTarget, String> {
        if database.trim().is_empty() {
            return Err("Select a database to restore.".into());
        }
        let revision = self.profiles.revision_of(id);
        let mut config = self.config(id).await?;
        let driver = self
            .registry
            .get(&config.database_type)
            .await
            .ok_or_else(|| TARGET_CHANGED.to_owned())?;
        let capability = restore_capability(&self.registry, &config.database_type)
            .await
            .ok_or_else(|| "This driver does not support SQL restore.".to_owned())?;
        config.database = Some(database.to_owned());
        config.schema = datazen::services::schema_scope::metadata_schema(
            driver.as_ref(),
            None,
            None,
            config.schema.as_deref(),
        );
        let identity =
            checked_identify(&config, driver.as_ref()).map_err(|_| TARGET_CHANGED.to_owned())?;
        let target = ExecutionTarget::new(
            ConnectionId::new(id),
            NamespaceTarget::new(config.database, None, config.schema, vec![]),
        );
        Ok(ReviewedTarget {
            target,
            revision,
            service_key: identity.service_key,
            driver,
            capability,
        })
    }

    pub async fn submit(
        self: Arc<Self>,
        reviewed: ReviewedTarget,
        staged: datazen::backup::restore_input::StagedRestoreInput,
        options: Vec<String>,
    ) -> Result<(), String> {
        if options
            .iter()
            .any(|value| !matches!(value.as_str(), "overwrite" | "single-transaction"))
        {
            return Err("Unsupported restore option.".into());
        }
        let context = crate::host_request_context().clone();
        let mut lock = fd_lock::RwLock::new(
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(self.directory.join("rune-restore-jobs.lock"))
                .map_err(|_| JOB_UNAVAILABLE.to_owned())?,
        );
        let _job_guard = lock
            .try_write()
            .map_err(|_| "Another restore is running in this profile.".to_owned())?;
        let artifacts = Arc::new(
            FileArtifactRepository::open(self.directory.join("restore-artifacts"))
                .map_err(|_| JOB_UNAVAILABLE.to_owned())?,
        );
        let plan = datazen::backup::restore_input::upload_staged_input(
            &context,
            artifacts.clone(),
            reviewed.target.clone(),
            reviewed.revision,
            &staged,
            &options,
        )
        .await
        .map_err(|error| error.to_string())?;
        let id = JobId::new(format!("restore-{}", uuid::Uuid::new_v4()));
        let clock: Arc<dyn datazen::jobs::JobClock> = Arc::new(datazen::jobs::SystemJobClock);
        let repository = datazen_local_jobs::SqliteJobRepository::open(
            &self.directory.join("rune-restore-jobs.sqlite"),
            clock.clone(),
            300,
        )
        .map_err(|_| JOB_UNAVAILABLE.to_owned())?;
        use datazen::execution::runtime::budget::{BudgetConfig, BudgetLedger};
        let jobs = datazen::jobs::JobHost::new(
            Arc::new(repository),
            Arc::new(std::sync::Mutex::new(BudgetLedger::new(
                BudgetConfig::team_default(),
            ))),
            clock,
        );
        jobs.mark_restart_candidates_for_verification(
            &context,
            datazen::jobs::job::RecoveryFilter {
                kinds: vec![RESTORE_APPLY_KIND.into()],
                ..Default::default()
            },
        )
        .await
        .map_err(|_| JOB_UNAVAILABLE.to_owned())?;
        let endpoints = [EndpointRef {
            connection_id: plan.target.connection_id.clone(),
            service_key: reviewed.service_key.clone(),
            objects: vec!["*".into()],
            role: EndpointRole::TargetWriter,
        }];
        jobs.ensure_endpoint_services(&endpoints)
            .map_err(|_| JOB_UNAVAILABLE.to_owned())?;
        let gateway = RuntimeRestoreGateway {
            runtime: self.runtime.clone(),
            driver: reviewed.driver.clone(),
            profile: reviewed.capability.clone(),
            authorization: Arc::new(Authorization {
                host: self,
                reviewed,
            }),
        };
        let definition = JobDefinition {
            job_id: id.clone(),
            organization_id: context.organization_id.clone(),
            kind: RESTORE_APPLY_KIND.into(),
            owner: OwnerRef::ClientSession {
                client_instance_id: context.client_instance_id.clone(),
                purpose: RESTORE_APPLY_KIND.into(),
            },
            payload: plan.payload(),
            created_at: jobs.now(),
        };
        let accepted = jobs
            .accept(
                &context,
                definition,
                &IdempotencyKey::new(uuid::Uuid::new_v4().to_string()),
            )
            .await
            .map_err(|_| JOB_UNAVAILABLE.to_owned())?;
        if accepted.view.job_id != id {
            return Err(JOB_UNAVAILABLE.into());
        }
        let handler = Arc::new(RestoreApplyJob::new(
            context.clone(),
            plan,
            artifacts,
            Arc::new(gateway),
        ));
        if jobs
            .dispatch(
                &context,
                &id,
                &WorkerId::new("native-restore"),
                &endpoints,
                handler,
            )
            .await
            .is_err()
        {
            if let Ok(record) = jobs.get(&context, id.clone()).await {
                if record.view.state == JobState::Queued {
                    let _ = jobs
                        .repository()
                        .mark_failed_unstarted(&context, &id, "restoreDispatchRejected")
                        .await;
                }
            }
        }
        let details = jobs
            .details(&context, id)
            .await
            .map_err(|_| JOB_UNAVAILABLE.to_owned())?;
        if details.job.state == JobState::Succeeded {
            return Ok(());
        }
        Err(restore_failure_summary(details.job.effect_outcome).into())
    }
}

struct Authorization {
    host: Arc<RestoreHost>,
    reviewed: ReviewedTarget,
}

#[async_trait::async_trait]
impl RestoreAuthorization for Authorization {
    async fn validate(
        &self,
        context: &RequestContext,
        plan: &RestorePlan,
    ) -> Result<(), RestoreRejection> {
        if context.organization_id != crate::host_request_context().organization_id
            || context.is_delegated()
            || plan.config_revision.get() != self.reviewed.revision
            || RestorePlan::target_fingerprint(&plan.target)
                != RestorePlan::target_fingerprint(&self.reviewed.target)
        {
            return Err(RestoreRejection::NotAuthorized);
        }
        let database = plan
            .target
            .namespace
            .database
            .as_deref()
            .ok_or(RestoreRejection::TargetMismatch)?;
        let current = self
            .host
            .review(plan.target.connection_id.as_str(), database)
            .await
            .map_err(|_| RestoreRejection::NotAuthorized)?;
        if current.revision != self.reviewed.revision
            || current.service_key != self.reviewed.service_key
            || current.capability != self.reviewed.capability
            || RestorePlan::target_fingerprint(&current.target)
                != RestorePlan::target_fingerprint(&self.reviewed.target)
        {
            return Err(RestoreRejection::TargetMismatch);
        }
        Ok(())
    }
}
