//! Rune ports for core's MonitorEngine, delegated Runtime policy and delivery.
pub(super) mod execution;
mod store;

use super::LiveAdapter;
use crate::backend::HostProfiles;
use crate::dashboards::{FileDashboardStore, FileWorkflowStore};
use chrono::Utc;
use datazen::{
    connection::{application::ConnectionService, domain::NamespaceTarget},
    dashboard::domain::{
        repository::{self, DashboardRepository},
        types::{Dashboard, DashboardWidget, RefreshMode, WidgetRun},
    },
    execution::{
        ExecutionTarget,
        application::policy::{AuthorizationAction, DelegationGrant},
    },
    monitor::domain::{self, MonitorGrant, MonitorScope},
    shared::{context::RequestContext, error::PortError, id::ConnectionId},
    workflow::domain::repository::decode_definition,
};
use datazen_ui_api::native_dashboard_widget_edit::{ScheduleError as Error, ScheduleGrant, Target};
use std::{path::Path, sync::Arc};
use store::{Approval, Store};

pub(crate) struct Authority {
    store: Store,
    pub(super) dashboards: Arc<FileDashboardStore>,
    workflows: Arc<FileWorkflowStore>,
    service: Arc<ConnectionService>,
    profiles: Arc<HostProfiles>,
    reload: tokio::sync::Notify,
}

struct Recipe {
    scope: MonitorScope,
    sql: String,
    revision: String,
    profile_binding: String,
}

impl Authority {
    pub(super) fn open(
        path: &Path,
        dashboards: Arc<FileDashboardStore>,
        workflows: Arc<FileWorkflowStore>,
        service: Arc<ConnectionService>,
        profiles: Arc<HostProfiles>,
    ) -> Option<Arc<Self>> {
        Some(Arc::new(Self {
            store: Store::open(path).ok()?,
            dashboards,
            workflows,
            service,
            profiles,
            reload: tokio::sync::Notify::new(),
        }))
    }

    pub(super) fn reload(&self) {
        self.reload.notify_one();
    }

    fn enabled_widget(
        &self,
        board: &str,
        widget: &str,
    ) -> Result<(Dashboard, DashboardWidget, String), Error> {
        let current = self
            .dashboards
            .monitored_widget(board, widget)
            .ok_or(Error::Stale)?;
        if !current.0.enabled
            || current.0.refresh_paused
            || !current.1.enabled
            || current.1.refresh.mode != RefreshMode::Interval
        {
            return Err(Error::Disabled);
        }
        Ok(current)
    }

    async fn recipe(&self, workflow: &str) -> Result<Recipe, Error> {
        let record = self
            .workflows
            .workflow_for_monitor(workflow)
            .ok_or(Error::Stale)?;
        let definition =
            decode_definition(&record.definition_yaml).map_err(|_| Error::UnsupportedRecipe)?;
        if definition.id != workflow
            || !definition.variables.is_empty()
            || !definition.blocks.is_empty()
        {
            return Err(Error::UnsupportedRecipe);
        }
        definition
            .clone()
            .into_executable()
            .map_err(|_| Error::UnsupportedRecipe)?;
        let context =
            datazen::workflow::application::context::WorkflowContext::new(&serde_json::json!({}));
        let fixed =
            datazen::monitor::application::fixed_targets::prepare_definition(&definition, &context)
                .map_err(|_| Error::UnsupportedRecipe)?;
        let [
            datazen::workflow::WorkflowStep::Query {
                sql,
                connection,
                database,
                ..
            },
        ] = fixed.steps.as_slice()
        else {
            return Err(Error::UnsupportedRecipe);
        };
        domain::validate_read_only_sql(sql).map_err(|_| Error::UnsupportedRecipe)?;
        let connection = connection
            .as_ref()
            .filter(|value| !value.trim().is_empty())
            .ok_or(Error::UnsupportedRecipe)?;
        let database = database
            .as_ref()
            .filter(|value| !value.trim().is_empty())
            .ok_or(Error::UnsupportedRecipe)?;
        let profile = self
            .service
            .get(&crate::host_connection_scope(), connection)
            .await
            .map_err(|_| Error::Unavailable)?
            .ok_or(Error::Stale)?;
        crate::live_tunnels::require_direct_native_connection(&profile)
            .map_err(|_| Error::UnsupportedRecipe)?;
        if !matches!(profile.database_type.as_str(), "postgresql" | "mysql") {
            return Err(Error::UnsupportedRecipe);
        }
        let profile_binding =
            super::query_dashboard::refresh_binding(&profile, Some(database), sql);
        Ok(Recipe {
            scope: MonitorScope {
                target: ExecutionTarget::new(
                    ConnectionId::new(connection),
                    NamespaceTarget::new(Some(database.clone()), profile.schema, None, vec![]),
                ),
                config_revision: self.profiles.revision_of(connection),
                command: "query".to_owned(),
            },
            sql: sql.clone(),
            revision: domain::revision(&record.definition_yaml),
            profile_binding,
        })
    }

    async fn authorize(&self, target: &Target, revision: &str) -> Result<ScheduleGrant, Error> {
        use crate::dashboards::report_edit::editor_revision;
        let (_, widget, widget_created_at) =
            self.enabled_widget(&target.board_id, &target.widget_id)?;
        let row = self
            .dashboards
            .widget_row(&crate::dashboards::host_scope(), &target.widget_id)
            .map_err(|_| Error::Stale)?;
        if widget.workflow_id != target.workflow_id
            || editor_revision(&row).as_deref() != Some(revision)
        {
            return Err(Error::Stale);
        }
        let recipe = self.recipe(&widget.workflow_id).await?;
        let ctx = crate::host_request_context();
        let id = uuid::Uuid::new_v4().to_string();
        let next = Approval {
            grant: MonitorGrant {
                service_principal: format!("native-monitor:{id}"),
                id,
                organization_id: ctx.organization_id.to_string(),
                approved_by: ctx.principal_id.to_string(),
                dashboard_id: target.board_id.clone(),
                widget_id: widget.id,
                workflow_id: widget.workflow_id,
                workflow_revision: recipe.revision,
                scopes: vec![recipe.scope],
                actions: vec!["connect".into(), "query".into()],
                read_only: true,
                expires_at: Utc::now() + chrono::Duration::hours(1),
                revocation_version: 1,
                revoked: false,
            },
            profile_binding: recipe.profile_binding,
            widget_created_at,
        };
        let approved = self.store.authorize(next).map_err(|_| Error::Unavailable)?;
        self.reload();
        Ok(summary(&approved.grant, false))
    }

    async fn reviewed(&self, ctx: &RequestContext) -> Result<(Approval, Recipe), PortError> {
        let id = ctx.delegation_id.as_ref().ok_or(PortError::TokenInvalid)?;
        let approval = self
            .store
            .by_id(id.as_str())
            .map_err(|_| PortError::TokenInvalid)?
            .ok_or(PortError::TokenInvalid)?;
        approval
            .grant
            .validate(ctx, Utc::now())
            .map_err(|_| PortError::TokenInvalid)?;
        let (_, widget, incarnation) = self
            .enabled_widget(&approval.grant.dashboard_id, &approval.grant.widget_id)
            .map_err(|_| PortError::TokenInvalid)?;
        if approval.widget_created_at != incarnation
            || widget.workflow_id != approval.grant.workflow_id
        {
            return Err(PortError::TokenInvalid);
        }
        let recipe = self
            .recipe(&widget.workflow_id)
            .await
            .map_err(|_| PortError::TokenInvalid)?;
        if recipe.revision != approval.grant.workflow_revision
            || approval.grant.scopes.len() != 1
            || approval.grant.scopes.first() != Some(&recipe.scope)
            || recipe.profile_binding != approval.profile_binding
        {
            return Err(PortError::TokenInvalid);
        }
        Ok((approval, recipe))
    }

    pub(crate) async fn delegation(
        &self,
        ctx: &RequestContext,
    ) -> Result<DelegationGrant, PortError> {
        let (approval, _) = self.reviewed(ctx).await?;
        Ok(DelegationGrant {
            delegation: approval.grant.delegation(),
            actions: vec![AuthorizationAction::Connect, AuthorizationAction::Query],
        })
    }

    pub(crate) async fn target_allowed(
        &self,
        ctx: &RequestContext,
        action: AuthorizationAction,
        target: &ExecutionTarget,
        command: &str,
        input: &serde_json::Value,
    ) -> Result<bool, PortError> {
        let (_, recipe) = self.reviewed(ctx).await?;
        Ok(&recipe.scope.target == target
            && match action {
                AuthorizationAction::Connect => true,
                AuthorizationAction::Query => {
                    command == recipe.scope.command
                        && *input == serde_json::json!({ "sql": recipe.sql })
                }
                _ => false,
            })
    }

    pub(super) fn runs(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
        limit: u32,
    ) -> Vec<WidgetRun> {
        let Some((_, row, incarnation)) = self.dashboards.monitored_widget(board, widget) else {
            return vec![];
        };
        if row.workflow_id != workflow {
            return vec![];
        }
        self.store
            .runs(board, widget, workflow, &incarnation, limit)
            .unwrap_or_default()
    }
}

impl LiveAdapter {
    pub(super) fn scheduled_runs_for_scope(
        &self,
        scope: &datazen_ui_api::NativeDashboardQueryRunScope,
    ) -> Option<Vec<datazen_ui_api::native_dashboard_widget_edit::ScheduledRun>> {
        let (board, widget, workflow) = self.dashboard_store.monitored_scope_target(scope)?;
        Some(
            self.report_monitor
                .as_ref()?
                .runs(&board, &widget, &workflow, 200)
                .into_iter()
                .filter_map(execution::project)
                .collect(),
        )
    }

    pub(super) fn newer_scheduled_chart_run(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
        scope: &datazen_ui_api::NativeDashboardQueryRunScope,
    ) -> Option<datazen_ui_api::native_dashboard_widget_edit::ScheduledRun> {
        let run = execution::project(
            self.report_monitor
                .as_ref()?
                .runs(board, widget, workflow, 1)
                .into_iter()
                .next()?,
        )?;
        let newer = self
            .dashboard_store
            .query_run_index(scope)
            .ok()?
            .first()
            .is_none_or(|manual| manual.observed_at_ms <= run.summary.observed_at_ms);
        newer.then_some(run)
    }

    pub(super) fn report_schedule_grant(
        &self,
        target: &Target,
    ) -> Result<Option<ScheduleGrant>, Error> {
        let monitor = self.report_monitor.as_ref().ok_or(Error::Unavailable)?;
        let Some(grant) = monitor
            .store
            .get(&target.board_id, &target.widget_id)
            .map_err(|_| Error::Unavailable)?
        else {
            return Ok(None);
        };
        let valid = self
            .sync_runtime
            .block_on(monitor.reviewed(&grant.grant.context()))
            .is_ok();
        Ok(Some(summary(
            &grant.grant,
            !valid && grant.grant.expires_at > Utc::now(),
        )))
    }

    pub(super) fn authorize_report_schedule(
        &self,
        target: &Target,
        revision: &str,
    ) -> Result<ScheduleGrant, Error> {
        let monitor = self.report_monitor.as_ref().ok_or(Error::Unavailable)?;
        self.sync_runtime
            .block_on(monitor.authorize(target, revision))
    }

    pub(super) fn revoke_report_schedule(&self, target: &Target) -> Result<(), Error> {
        let monitor = self.report_monitor.as_ref().ok_or(Error::Unavailable)?;
        let (_, widget, _) = monitor
            .dashboards
            .monitored_widget(&target.board_id, &target.widget_id)
            .ok_or(Error::Stale)?;
        if widget.workflow_id != target.workflow_id {
            return Err(Error::Stale);
        }
        monitor
            .store
            .revoke(&target.board_id, &target.widget_id)
            .map_err(|_| Error::Unavailable)?;
        monitor.reload();
        Ok(())
    }
}

fn summary(grant: &MonitorGrant, invalid: bool) -> ScheduleGrant {
    ScheduleGrant {
        expires_at: grant.expires_at.to_rfc3339(),
        revoked: grant.revoked || invalid,
    }
}
