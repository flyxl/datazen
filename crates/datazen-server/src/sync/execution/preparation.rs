//! Data Sync comparison admission and preparation of the reviewed ChangeSet.
use std::collections::{HashMap, HashSet};
use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use datazen::jobs::domain::job::{JobState, JobView};
use datazen::migration::data_sync::artifact_view::comparison_from_artifact;
use datazen::migration::data_sync::comparison_store::ComparisonStorage;
use datazen::migration::data_sync::job::body::{
    PrepareSpec, CHECKPOINT_VERSION, HANDLER_VERSION, PLAN_VERSION, PREPARE_KIND,
};
use datazen::migration::data_sync::job::DataSyncHandler;
use datazen::migration::data_sync::plan_store::{self as plans, SyncPlanIssue};
use datazen::migration::data_sync::{
    api, require_data_sync_family, Endpoint, SyncOptions, SyncSourceFilter, TableMapping,
    TableResult,
};
use datazen::services::migration_endpoint::EndpointIdentity;
use datazen::services::schema_scope::metadata_schema;
use datazen::shared::context::RequestContext;
use datazen::shared::scope::OrganizationScope;
use futures_util::FutureExt;

use super::super::host::server_execution_host;
use super::super::sessions::{own_sessions, release_sessions, scope_of};
use super::{
    dispatch, endpoint_unavailable, SyncExecution, SyncExecutionError, SyncPrepareRequest, Worker,
};

impl SyncExecution {
    // ── compare / prepare（durable Job 受理面）────────────────────────────

    /// `compareDataSync`：statement-only 预检后由 `dataSyncPrepare` Job 冻结
    /// ChangeSet，终态后读复核投影（桌面 `run_comparison` 同步语义）。
    pub async fn compare(
        &self,
        ctx: &RequestContext,
        request: &SyncPrepareRequest,
    ) -> Result<datazen::migration::data_sync::plan_store::SyncComparisonPreview, SyncExecutionError>
    {
        let job_id = request
            .job_id
            .clone()
            .filter(|id| !id.trim().is_empty())
            .unwrap_or_else(|| format!("data-sync-{}", uuid::Uuid::new_v4()));
        let accepted = self.start_prepare(ctx, request, job_id.clone()).await?;
        let finished = self
            .wait_for_terminal(ctx, accepted.job_id.as_str())
            .await?;
        if finished.state != JobState::Succeeded {
            return Err(SyncExecutionError::Validation(
                finished.error.unwrap_or_else(|| {
                    "the Data Sync comparison job did not complete; compare again".to_string()
                }),
            ));
        }
        self.preview_of(ctx, finished.job_id.as_str()).await
    }

    /// `startDataSyncPrepareJob`：受理 durable prepare Job，受理回执先于任何
    /// 读取返回，分离的派发 worker 做行比较并物化进程内复核投影。
    pub async fn start_prepare(
        &self,
        ctx: &RequestContext,
        request: &SyncPrepareRequest,
        job_id: String,
    ) -> Result<JobView, SyncExecutionError> {
        let source = self
            .endpoints
            .resolve(
                ctx,
                &request.source_db_session_id,
                datazen::execution::application::LivePurpose::Inspection,
            )
            .await
            .map_err(endpoint_unavailable)?;
        let target = self
            .endpoints
            .resolve(
                ctx,
                &request.target_db_session_id,
                datazen::execution::application::LivePurpose::Inspection,
            )
            .await
            .map_err(endpoint_unavailable)?;
        let source_config = source.config.clone();
        let target_config = target.config.clone();
        let source_database_name = api::resolve_db_name(
            request.source_database.as_deref(),
            source_config.database.as_deref(),
        );
        let target_database_name = api::resolve_db_name(
            request.target_database.as_deref(),
            target_config.database.as_deref(),
        );
        require_data_sync_family(&source_config.database_type, &target_config.database_type)
            .map_err(|error| SyncExecutionError::Validation(error.to_string()))?;
        let source_schema_name = metadata_schema(
            source.driver.as_ref(),
            request.source_schema.as_deref(),
            None,
            source_config.schema.as_deref(),
        );
        let target_schema_name = metadata_schema(
            target.driver.as_ref(),
            request.target_schema.as_deref(),
            None,
            target_config.schema.as_deref(),
        );

        let options = api::resolve_options(request.options.clone());
        let source_filters = request.filters.clone().unwrap_or_default();
        let sessions = own_sessions(
            &self.endpoints,
            ctx,
            &request.source_db_session_id,
            &request.target_db_session_id,
            &source_database_name,
            &target_database_name,
            source_schema_name.as_deref(),
            target_schema_name.as_deref(),
        )
        .await?;

        let mapping_overrides = request.mappings.clone().unwrap_or_default();
        let preflight = async {
            let inspected = self
                .inspect_sessions(
                    ctx,
                    &sessions.source_id,
                    &sessions.target_id,
                    Some(source_database_name.as_str()),
                    Some(target_database_name.as_str()),
                    source_schema_name.as_deref(),
                    target_schema_name.as_deref(),
                    &mapping_overrides,
                )
                .await?;
            self.adapters
                .ensure_pair(&source_config.database_type, &target_config.database_type)
                .map_err(|error| SyncExecutionError::Validation(error))?;
            if self
                .adapters
                .get_source(&source_config.database_type)
                .is_none()
                || self
                    .adapters
                    .get_source(&target_config.database_type)
                    .is_none()
            {
                return Err(SyncExecutionError::Validation(
                    "a Data Sync endpoint has no compatible key contract".into(),
                ));
            }
            options
                .validate()
                .map_err(|error| SyncExecutionError::Validation(error.to_string()))?;
            let wanted = request
                .tables
                .clone()
                .unwrap_or_default()
                .into_iter()
                .collect::<HashSet<_>>();
            let order = inspected
                .iter()
                .map(|table| (table.source_table.clone(), table.target_table.clone()))
                .collect::<Vec<_>>();
            let selected = inspected
                .iter()
                .filter(|table| {
                    table.status == datazen::migration::data_sync::TableMappingStatus::Matched
                        && (wanted.is_empty() || wanted.contains(&table.source_table))
                })
                .map(|table| (table.source_table.clone(), table.target_table.clone()))
                .collect::<Vec<_>>();
            let skipped = inspected
                .into_iter()
                .filter(|table| {
                    table.status != datazen::migration::data_sync::TableMappingStatus::Matched
                        || (!wanted.is_empty() && !wanted.contains(&table.source_table))
                })
                .collect::<Vec<_>>();
            let mappings = selected
                .iter()
                .map(|pair| {
                    let mut mapping = mapping_overrides
                        .iter()
                        .find(|mapping| {
                            mapping.enabled
                                && mapping.source_table == pair.0
                                && mapping.target_table == pair.1
                        })
                        .cloned()
                        .unwrap_or_else(|| mapping_of(pair, &source_filters));
                    if let Some(filter) = source_filters.get(&pair.0) {
                        mapping.source_filter = Some(filter.clone());
                    }
                    mapping
                })
                .collect::<Vec<_>>();
            Ok::<_, SyncExecutionError>((order, skipped, mappings))
        }
        .await;
        let (order, skipped, mappings) = match preflight {
            Ok(value) => value,
            Err(error) => {
                release_sessions(&self.endpoints, ctx, &sessions.ids()).await;
                return Err(error);
            }
        };

        let plan_id = uuid::Uuid::new_v4().to_string();
        let source_endpoint = Endpoint {
            db_session_id: sessions.source_id.clone(),
            database: source_database_name.clone(),
            schema: source_schema_name.clone(),
        };
        let target_endpoint = Endpoint {
            db_session_id: sessions.target_id.clone(),
            database: target_database_name.clone(),
            schema: target_schema_name.clone(),
        };
        let spec = PrepareSpec {
            source: source_endpoint.clone(),
            target: target_endpoint.clone(),
            mappings,
            options: options.clone(),
            filters: source_filters.clone(),
            plan_id: Some(plan_id.clone()),
        };
        let handler = server_execution_host(
            &self.endpoints,
            ctx,
            self.connections.clone(),
            self.plans.clone(),
            self.runtime_state.clone(),
            self.adapters.clone(),
            source_endpoint,
            target_endpoint,
            source_filters,
            &job_id,
        )
        .await
        .map_err(SyncExecutionError::unavailable)?;
        let handler = Arc::new(DataSyncHandler::for_prepare(spec, handler));
        let endpoints = sessions.endpoints();
        let payload = serde_json::json!({
            "planVersion": PLAN_VERSION,
            "handlerVersion": HANDLER_VERSION,
            "checkpointVersion": CHECKPOINT_VERSION,
            "planId": plan_id.clone(),
            "recoveryTargets": sessions.recovery_targets(),
            "recoveryPolicy": "verify-only",
        });
        let admission = match self
            .admit(
                ctx,
                &job_id,
                PREPARE_KIND,
                payload,
                &format!("data-sync-prepare:{job_id}"),
                &endpoints,
            )
            .await
        {
            Ok(admission) => admission,
            Err(error) => {
                release_sessions(&self.endpoints, ctx, &sessions.ids()).await;
                return Err(error);
            }
        };
        if !admission.dispatch {
            release_sessions(&self.endpoints, ctx, &sessions.ids()).await;
            return Ok(admission.view);
        }

        let runtime_state = self.runtime_state.clone();
        let prepared_job_id = admission.job_id.as_str().to_string();
        runtime_state.preview_started(&prepared_job_id);
        let worker = Worker {
            host: Arc::clone(&self.host),
            plans: Arc::clone(&self.plans),
            comparison_root: Arc::clone(&self.comparison_root),
            endpoints: self.endpoints.clone(),
            ctx: ctx.clone(),
        };
        let owned_ids = sessions.ids();
        let source_plan_session_id = request.source_db_session_id.clone();
        let target_plan_session_id = request.target_db_session_id.clone();
        let source_identity = sessions.source_identity.clone();
        let target_identity = sessions.target_identity.clone();
        let target_read_only = target_config.read_only;
        tokio::spawn(async move {
            let work = AssertUnwindSafe(async {
                dispatch(
                    &worker.host,
                    &worker.ctx,
                    admission.job_id.clone(),
                    &admission.endpoints,
                    handler,
                )
                .await;
                match worker.host.get(&worker.ctx, admission.job_id.clone()).await {
                    Ok(record) if record.view.state == JobState::Succeeded => {
                        if finish_prepare_preview(
                            &worker,
                            &prepared_job_id,
                            &plan_id,
                            &source_plan_session_id,
                            &target_plan_session_id,
                            &owned_ids[0],
                            &owned_ids[1],
                            &source_database_name,
                            &target_database_name,
                            source_schema_name.as_deref(),
                            target_schema_name.as_deref(),
                            options,
                            skipped,
                            order,
                            target_read_only,
                            source_identity,
                            target_identity,
                        )
                        .await
                        .is_err()
                        {
                            runtime_state.record_failure(
                                &prepared_job_id,
                                "preparePreviewUnavailable".to_string(),
                            );
                        }
                    }
                    _ => {}
                }
            })
            .catch_unwind()
            .await;
            if work.is_err() {
                runtime_state.record_failure(&prepared_job_id, "prepareWorkerPanicked".to_string());
            }
            runtime_state.preview_finished(&prepared_job_id);
            release_sessions(&worker.endpoints, &worker.ctx, &owned_ids).await;
        });
        Ok(admission.view)
    }

    /// `getDataSyncJobPreview` 的执行面共享实现（读面 [`super::super::jobs::SyncJobs`]
    /// 的 `preview` 同语义——60s 物化等待窗口）。
    async fn preview_of(
        &self,
        ctx: &RequestContext,
        job_id: &str,
    ) -> Result<datazen::migration::data_sync::plan_store::SyncComparisonPreview, SyncExecutionError>
    {
        let details = self.details(ctx, job_id).await?;
        if details.job.kind != PREPARE_KIND {
            return Err(SyncExecutionError::Validation(
                "job is not a Data Sync prepare job".into(),
            ));
        }
        let Some(plan_id) = details.plan_id else {
            return Err(SyncExecutionError::Validation(
                "Data Sync prepare job has no durable plan receipt".into(),
            ));
        };
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
        while self.runtime_state.preview_pending(job_id) {
            if tokio::time::Instant::now() >= deadline {
                return Err(SyncExecutionError::Validation(
                    "Data Sync review projection is still being prepared; retry loading the preview"
                        .into(),
                ));
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        plans::preview_for_plan(self.plans.as_ref(), &scope_of(ctx), &plan_id)
            .map_err(SyncExecutionError::Validation)
    }
}

/// Project one already-inspected matched table back into the frozen
/// `TableMapping` carried by the prepare Job（桌面 `mapping_of` 同款）。
fn mapping_of(
    table: &(String, String),
    source_filters: &HashMap<String, SyncSourceFilter>,
) -> TableMapping {
    TableMapping {
        source_table: table.0.clone(),
        target_table: table.1.clone(),
        enabled: true,
        matching_columns: Vec::new(),
        source_filter: source_filters.get(&table.0).cloned(),
    }
}

/// prepare 成功后的复核投影物化（桌面 `finish_async_prepare_preview`
/// 逐字对齐：工件 → Comparison 重建 → 跳过表合并 → 顺序恢复 → 指纹 →
/// 计划签发 → 端点身份绑定）。
#[allow(clippy::too_many_arguments)]
async fn finish_prepare_preview(
    worker: &Worker,
    job_id: &str,
    plan_id: &str,
    source_plan_session_id: &str,
    target_plan_session_id: &str,
    source_job_session_id: &str,
    target_job_session_id: &str,
    source_database: &str,
    target_database: &str,
    source_schema: Option<&str>,
    target_schema: Option<&str>,
    options: SyncOptions,
    skipped: Vec<TableResult>,
    order: Vec<(String, String)>,
    target_read_only: bool,
    source_identity: EndpointIdentity,
    target_identity: EndpointIdentity,
) -> Result<(), SyncExecutionError> {
    let scope = OrganizationScope {
        organization_id: worker.ctx.organization_id.clone(),
    };
    let artifact = worker.plans.load_artifact(&scope, plan_id).ok_or_else(|| {
        SyncExecutionError::Validation("the prepare job produced no frozen ChangeSet".into())
    })?;
    let mut rebuilt = comparison_from_artifact(&artifact);
    rebuilt.tables.extend(skipped);
    rebuilt.tables.sort_by_key(|table| {
        order
            .iter()
            .position(|(source, target)| {
                *source == table.source_table && *target == table.target_table
            })
            .unwrap_or(usize::MAX)
    });
    // 一次调用只取一次作用域：比较存储与计划注册表必须落在同一个组织维度上。
    let comparison =
        ComparisonStorage::from_comparison(rebuilt, worker.comparison_root.as_ref(), &scope)
            .map_err(SyncExecutionError::Validation)?;
    let source = worker
        .endpoints
        .resolve(
            &worker.ctx,
            source_job_session_id,
            datazen::execution::application::LivePurpose::Inspection,
        )
        .await
        .map_err(endpoint_unavailable)?;
    let target = worker
        .endpoints
        .resolve(
            &worker.ctx,
            target_job_session_id,
            datazen::execution::application::LivePurpose::Inspection,
        )
        .await
        .map_err(endpoint_unavailable)?;
    let source_driver = source.driver.clone();
    let target_driver = target.driver.clone();
    let mut source_entries = Vec::new();
    let mut target_entries = Vec::new();
    for table in comparison
        .summaries()
        .map_err(SyncExecutionError::Validation)?
        .into_iter()
        .filter(|table| {
            table.table.status == datazen::migration::data_sync::TableMappingStatus::Matched
        })
    {
        let source_schema_snapshot = source_driver
            .get_table_schema(
                &source.handle,
                &table.table.source_table,
                source_database,
                source_schema,
            )
            .await
            .map_err(|error| SyncExecutionError::Validation(error.to_string()))?;
        let target_schema_snapshot = target_driver
            .get_table_schema(
                &target.handle,
                &table.table.target_table,
                target_database,
                target_schema,
            )
            .await
            .map_err(|error| SyncExecutionError::Validation(error.to_string()))?;
        source_entries.push((
            table.table.source_table.clone(),
            Some(source_schema_snapshot),
            table.table.source_filter.clone(),
        ));
        target_entries.push((
            table.table.target_table.clone(),
            Some(target_schema_snapshot),
            table.table.source_filter.clone(),
        ));
    }
    let source_fingerprint =
        plans::fingerprint_relations_with_filters(source_database, source_schema, source_entries)
            .map_err(SyncExecutionError::Validation)?;
    let target_fingerprint =
        plans::fingerprint_relations_with_filters(target_database, target_schema, target_entries)
            .map_err(SyncExecutionError::Validation)?;
    worker
        .plans
        .issue(
            &scope,
            source_driver.as_ref(),
            target_driver.as_ref(),
            SyncPlanIssue {
                plan_id: Some(plan_id.to_string()),
                selection_revision: 1,
                source_db_session_id: source_plan_session_id.to_string(),
                target_db_session_id: target_plan_session_id.to_string(),
                source_database: source_database.to_string(),
                target_database: target_database.to_string(),
                source_schema: source_schema.map(str::to_string),
                target_schema: target_schema.map(str::to_string),
                source_schema_fingerprint: source_fingerprint,
                target_schema_fingerprint: target_fingerprint,
                comparison,
                options,
                target_read_only_at_preview: target_read_only,
            },
        )
        .map_err(SyncExecutionError::Validation)?;
    worker
        .plans
        .attach_endpoint_identities(&scope, plan_id, source_identity, target_identity)
        .map_err(SyncExecutionError::Validation)?;
    tracing::debug!(job_id, "Data Sync review plan is ready");
    Ok(())
}
