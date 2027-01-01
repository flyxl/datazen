//! Detached file schema comparison, using the migration kernel's renderer and executor.
use super::super::live_transfer;
use datazen::connection::application::ConnectionService;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::history::{HistoryService, MigrationRunRecord};
use datazen::migration::schema_diff::{
    build_schema_diff_plan,
    deploy::{
        execute_schema_diff_deploy_with_verification, plan_has_destructive,
        DESTRUCTIVE_CONFIRM_TOKEN,
    },
    reviewed::{identity as profile_identity, validate_snapshot, REVIEWED_PLAN_TTL},
    DeployOptions, DeployStatus as KernelStatus, PlanOptions, PlanRequirement, SchemaDiffPlan,
    StatementRisk,
};
use datazen_driver_api::{ConnectionConfig, DatabaseDriver, SqlTarget, TableSchema};
use datazen_driver_bundle::file as local_db;
use datazen_ui_api::native_schema_deploy::{
    DeployRequest, DeployResult, DeployStatus, PlanRequest, ReviewedPlan, Risk, Statement,
};
use datazen_ui_api::native_transfer::{MigrationOperation, TransferEndpoint};
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

use local_db::{NAME, SCHEMA_CHANGED as STALE};
const READ_ONLY: &str = "The target connection is read-only.";

pub(super) type ReviewSlot = Arc<Mutex<Option<Prepared>>>;

pub(super) struct Prepared {
    request: PlanRequest,
    token: String,
    plan: SchemaDiffPlan,
    source_schema: TableSchema,
    target_schema: TableSchema,
    created: Instant,
}

impl Prepared {
    pub(super) fn admits(&self, request: &DeployRequest) -> bool {
        self.request == request.plan
            && self.token == request.token
            && self.created.elapsed() < REVIEWED_PLAN_TTL
            && admits_execution(
                &self.plan,
                request.use_transaction,
                request.require_rollback,
                self.request.allow_destructive,
                &request.confirmation,
            )
    }
}


// The public review projects each statement and requirement one-for-one;
// the retained kernel plan is sufficient for all execution admission checks.
pub(super) fn admits_execution(
    plan: &SchemaDiffPlan,
    transaction_will_run: bool,
    require_rollback: bool,
    allow_destructive: bool,
    confirmation: &str,
) -> bool {
    !plan.statements.is_empty()
        && plan.requirements.is_empty()
        && (transaction_will_run || !plan.statements.iter().any(|s| s.requires_transaction))
        && (!require_rollback || (transaction_will_run && plan.rollback_completeness.complete))
        && (!plan_has_destructive(plan)
            || (allow_destructive && confirmation == DESTRUCTIVE_CONFIRM_TOKEN))
}

async fn read_profiles(
    service: &ConnectionService,
    request: &PlanRequest,
) -> Result<(ConnectionConfig, ConnectionConfig), String> {
    let pair = &request.comparison;
    live_transfer::require_distinct_files(&pair.source, &pair.target)?;
    if pair.source.sql_scope.is_some() || pair.target.sql_scope.is_some() {
        return Err(format!("Select two different {NAME} files."));
    }
    let source = live_transfer::profile(service, &pair.source.connection_id).await?;
    let target = live_transfer::profile(service, &pair.target.connection_id).await?;
    if target.read_only {
        return Err(READ_ONLY.into());
    }
    verify_profile(&source, &pair.source)?;
    verify_profile(&target, &pair.target)?;
    Ok((source, target))
}

fn verify_profile(config: &ConnectionConfig, selected: &TransferEndpoint) -> Result<(), String> {
    if config
        .schema
        .as_deref()
        .is_some_and(|schema| !matches!(schema, "" | local_db::CATALOG))
    {
        return Err(local_db::WRONG_CATALOG.into());
    }
    local_db::validate_named_file(config, &selected.identity).map_err(|_| STALE.into())
}

pub(super) async fn prepare(
    service: &ConnectionService,
    registry: &DriverRegistry,
    request: PlanRequest,
    slot: ReviewSlot,
) -> Result<ReviewedPlan, String> {
    read_profiles(service, &request).await?;
    let (source_schema, target_schema) = live_transfer::with_read_tables(
        service,
        registry,
        request.comparison.clone(),
        async |_, source, target| Ok((source.schema, target.schema)),
    )
    .await?;
    let mut plan = build_schema_diff_plan(
        &[(
            request.comparison.target.table.clone(),
            source_schema.clone(),
            target_schema.clone(),
        )],
        local_db::ENGINE,
        local_db::ENGINE,
        PlanOptions {
            allow_destructive: request.allow_destructive,
            include_indexes: request.include_indexes,
            ..PlanOptions::default()
        },
    );
    if plan
        .statements
        .iter()
        .any(|statement| statement.requires_transaction)
    {
        plan.requirements.push(PlanRequirement::Unsupported {
            operation: local_db::REBUILD_OPERATION.into(),
            reason: local_db::REBUILD_LIMIT.into(),
        });
    }
    let visible = public_plan(&plan, true);
    *slot
        .lock()
        .map_err(|_| "Could not retain the reviewed plan.")? = Some(Prepared {
        request,
        token: visible.token.clone(),
        plan,
        source_schema,
        target_schema,
        created: Instant::now(),
    });
    Ok(visible)
}

pub(super) fn public_plan(plan: &SchemaDiffPlan, transactional: bool) -> ReviewedPlan {
    ReviewedPlan {
        token: uuid::Uuid::new_v4().to_string(),
        statements: plan
            .statements
            .iter()
            .map(|statement| Statement {
                sql: statement.sql.clone(),
                summary: statement.summary.clone(),
                risk: match statement.risk {
                    StatementRisk::Additive => Risk::Additive,
                    StatementRisk::Rewrite => Risk::Rewrite,
                    StatementRisk::Destructive => Risk::Destructive,
                },
                rollback_sql: statement.rollback_sql.clone(),
                requires_transaction: statement.requires_transaction,
            })
            .collect(),
        warnings: plan.warnings.clone(),
        requirements: plan
            .requirements
            .iter()
            .map(|requirement| match requirement {
                PlanRequirement::Backfill { reason, .. }
                | PlanRequirement::Unsupported { reason, .. } => reason.clone(),
            })
            .collect(),
        rollback_complete: plan.rollback_completeness.complete && transactional,
        transactional,
    }
}

async fn verify_schema(
    driver: &dyn DatabaseDriver,
    handle: &datazen_driver_api::ConnectionHandle,
    selected: &TransferEndpoint,
    reviewed: &TableSchema,
) -> Result<(), String> {
    if live_transfer::identity(driver, handle).await? != selected.identity
        || !live_transfer::tables(driver, handle)
            .await?
            .iter()
            .any(|table| table.name == selected.table)
    {
        return Err(STALE.into());
    }
    let current = driver
        .get_table_schema(handle, &selected.table, local_db::CATALOG, None)
        .await
        .map_err(|_| STALE)?;
    validate_snapshot(&selected.table, reviewed, &current).map_err(|_| STALE.into())
}

pub(super) async fn deploy(
    service: &ConnectionService,
    registry: &DriverRegistry,
    history: &HistoryService,
    request: DeployRequest,
    prepared: Prepared,
) -> Result<DeployResult, String> {
    if !prepared.admits(&request) {
        return Err("Review the current schema plan before deploying.".into());
    }
    let started_at = chrono::Utc::now();
    let result = execute(service, registry, &prepared, request.use_transaction).await;
    save_history(
        history,
        &prepared.request.comparison.source.connection_id,
        &prepared.request.comparison.target.connection_id,
        1,
        started_at,
        &result,
    )
    .await;
    result
}

async fn execute(
    service: &ConnectionService,
    registry: &DriverRegistry,
    prepared: &Prepared,
    use_transaction: bool,
) -> Result<DeployResult, String> {
    let (mut source, target) = read_profiles(service, &prepared.request).await?;
    let pair = &prepared.request.comparison;
    // Reject a stale review using read-only handles before opening a connection
    // with write permission. Check both snapshots again in the write transaction.
    live_transfer::with_read_tables(
        service,
        registry,
        pair.clone(),
        async |_, source, target| {
            validate_snapshot(&pair.source.table, &prepared.source_schema, &source.schema)
                .map_err(|_| STALE)?;
            validate_snapshot(&pair.target.table, &prepared.target_schema, &target.schema)
                .map_err(|_| STALE)?;
            Ok(())
        },
    )
    .await?;
    source.read_only = true;
    let driver = crate::live::transfer_support::file_driver(registry).await?;
    let source_handle = driver
        .connect(&source)
        .await
        .map_err(|_| format!("Could not open the source {NAME} file."))?;
    let result = async {
        let target_handle = driver
            .connect(&target)
            .await
            .map_err(|_| format!("Could not open the target {NAME} file for deployment."))?;
        let kernel = execute_schema_diff_deploy_with_verification(
            driver.as_ref(),
            &target_handle,
            &prepared.plan,
            DeployOptions {
                use_transaction,
                ..DeployOptions::default()
            },
            None,
            SqlTarget::new(Some(local_db::CATALOG), None),
            async || {
                let (current_source, current_target) =
                    read_profiles(service, &prepared.request).await?;
                if profile_identity(&current_source) != profile_identity(&source)
                    || profile_identity(&current_target) != profile_identity(&target)
                {
                    return Err(STALE.into());
                }
                verify_schema(
                    driver.as_ref(),
                    &source_handle,
                    &pair.source,
                    &prepared.source_schema,
                )
                .await?;
                verify_schema(
                    driver.as_ref(),
                    &target_handle,
                    &pair.target,
                    &prepared.target_schema,
                )
                .await
            },
        )
        .await;
        let _ = driver.disconnect(target_handle).await;
        Ok(deployment_result(kernel, STALE, READ_ONLY))
    }
    .await;
    let _ = driver.disconnect(source_handle).await;
    result
}

pub(super) fn deployment_result(
    kernel: datazen::migration::schema_diff::SchemaDiffDeployResult,
    stale: &str,
    read_only: &str,
) -> DeployResult {
    let status = match kernel.status {
        KernelStatus::Committed => DeployStatus::Committed,
        KernelStatus::RolledBack => DeployStatus::RolledBack,
        KernelStatus::Failed | KernelStatus::Cancelled => DeployStatus::Failed,
        KernelStatus::Mixed | KernelStatus::Unknown => DeployStatus::Unknown,
    };
    let error = match status {
            DeployStatus::Committed => None,
            DeployStatus::RolledBack if kernel.errors.first().is_some_and(|message| message == stale || message == read_only) => kernel.errors.first().cloned(),
            DeployStatus::RolledBack => Some("Deployment did not commit. The transaction was rolled back.".into()),
            DeployStatus::Failed => Some("Could not start schema deployment.".into()),
            DeployStatus::Unknown => Some("The commit or rollback outcome could not be confirmed. Compare again before deploying.".into()),
        };
    DeployResult {
        status,
        error,
        executed_count: kernel.executed_count,
        statement_count: kernel.statement_count,
    }
}

pub(super) async fn save_history(
    history: &HistoryService,
    source_connection_id: &str,
    target_connection_id: &str,
    selected_count: u64,
    started_at: chrono::DateTime<chrono::Utc>,
    result: &Result<DeployResult, String>,
) {
    let (status, outcome, rollback, committed, failed) =
        match result.as_ref().map(|result| result.status) {
            Ok(DeployStatus::Committed) => ("completed", "success", "notRequired", 1, 0),
            Ok(DeployStatus::RolledBack) => ("failed", "rolled_back", "rolledBack", 0, 1),
            Ok(DeployStatus::Unknown) => ("failed", "unknown", "unknown", 0, 0),
            Ok(DeployStatus::Failed) | Err(_) => ("failed", "not_started", "notStarted", 0, 1),
        };
    let run = MigrationRunRecord {
        id: uuid::Uuid::new_v4().to_string(),
        operation: MigrationOperation::SchemaDiff.as_str().into(),
        status: status.into(),
        outcome: outcome.into(),
        phase: "finished".into(),
        profile_id: None,
        profile_revision: None,
        source_connection_id: Some(source_connection_id.to_owned()),
        target_connection_id: Some(target_connection_id.to_owned()),
        started_at: started_at.to_rfc3339(),
        finished_at: Some(chrono::Utc::now().to_rfc3339()),
        selected_count,
        committed_count: committed,
        failed_count: failed,
        conflict_count: 0,
        cancelled: false,
        rollback_outcome: rollback.into(),
        error_summary: None,
        confirmed_data_rows: Vec::new(),
        recovery_target_digest: None,
        transfer_recovery_scope: None,
    };
    if history.save_migration_run(&run).await.is_err() {
        tracing::warn!(run_id = %run.id, "Could not save terminal native schema deployment history");
    }
}

#[cfg(test)]
#[path = "live_schema_deploy_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "live_schema_deploy_ownership_tests.rs"]
mod ownership_tests;
