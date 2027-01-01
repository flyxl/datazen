use datazen_ui_api::{
    native_schema_deploy::{
        DeployRequest, DeployResult, PlanRequest, ReviewedPlan, Risk, UnifiedDeployRequest,
        UnifiedPlanRequest,
    },
    AdapterJob,
};
use rune::TextEdit;

use crate::{
    native_transfer_state::{MigrationStep, NativeTool},
    state_def::AppState,
};

#[derive(Default)]
pub(crate) struct SchemaDeployForm {
    pub review: Option<ReviewedPlan>,
    pub result: Option<DeployResult>,
    pub error: Option<String>,
    pub confirmation: TextEdit,
    pub saving_profile: bool,
    pub without_transaction: bool,
    pending: Option<Operation>,
    epoch: u32,
    reviewed_scope: Option<ActiveRequest>,
}

#[derive(Clone, PartialEq, Eq)]
enum ActiveRequest {
    Table(PlanRequest),
    Unified(UnifiedPlanRequest),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation {
    Prepare,
    Deploy,
}

impl SchemaDeployForm {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn reset(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.pending = None;
        self.review = None;
        self.result = None;
        self.error = None;
        self.reviewed_scope = None;
        self.confirmation = TextEdit::default();
    }

    /// A fresh reviewed plan can require a transaction even if the user
    /// turned the optional setting off for an earlier plan. The review's
    /// capability still wins: unsupported transactions never run.
    pub(crate) fn reviewed_transaction(&self, review: &ReviewedPlan) -> (bool, bool) {
        let required = review
            .statements
            .iter()
            .any(|statement| statement.requires_transaction);
        (
            required,
            review.transactional && (required || !self.without_transaction),
        )
    }

    pub fn destructive(&self) -> bool {
        self.review.as_ref().is_some_and(|review| {
            review
                .statements
                .iter()
                .any(|statement| matches!(statement.risk, Risk::Destructive | Risk::Rewrite))
        })
    }
}

impl AppState {
    pub(crate) fn open_schema_profile(&mut self, _: &mut rune::Tx) {
        let state = &mut self.native_transfer;
        if state.tool != NativeTool::SchemaDiff
            || state.step != MigrationStep::Plan
            || state.profiles.busy()
            || state.busy()
            || state.schema_config.import_open
        {
            return;
        }
        let profiles = &mut state.profiles;
        profiles.name = profiles
            .selected
            .as_ref()
            .and_then(|revision| {
                profiles
                    .rows
                    .iter()
                    .find(|row| row.revision.id == revision.id)
            })
            .map_or_else(TextEdit::default, |row| TextEdit::new(row.name.clone()));
        profiles.error = None;
        profiles.focus_action = None;
        state.schema_deployment.saving_profile = true;
    }

    pub(crate) fn edit_schema_profile(&mut self) -> &mut TextEdit {
        let profiles = &mut self.native_transfer.profiles;
        profiles.error = None;
        &mut profiles.name
    }

    pub(crate) fn close_schema_profile(&mut self, tx: &mut rune::Tx) {
        let state = &mut self.native_transfer;
        if state.profiles.sending {
            return;
        }
        state.schema_deployment.saving_profile = false;
        state.profiles.error = None;
        state.profiles.name = TextEdit::default();
        tx.focus("schema-diff-profile-save", true);
    }

    pub(crate) fn save_schema_profile(&mut self) {
        let state = &mut self.native_transfer;
        if !state.schema_deployment.saving_profile || state.profiles.busy() {
            return;
        }
        if state.schema_endpoints().is_none()
            || state.schema_cross_dialect()
            || (state.selected_schema_tables().is_empty() && !state.schema_objects.has_selection())
        {
            state.profiles.error = Some("schemaDiff.profileSetupRequired".into());
            return;
        }
        self.save_migration_profile();
        self.native_transfer.profiles.focus_action = None;
    }

    fn active_schema_plan_request(&self) -> Option<ActiveRequest> {
        let state = &self.native_transfer;
        if state.tool != NativeTool::SchemaDiff
            || !self.desktop.supports_native_schema_deploy()
            || state.profiles.busy()
            || state.comparing_schema
        {
            return None;
        }
        let endpoints = state.schema_endpoints()?;
        let options = &state.profiles.schema_options;
        let (source_objects, target_objects) = state.schema_objects.selected();
        let picks = state.selected_schema_tables();
        if picks.is_empty() && source_objects.is_empty() && target_objects.is_empty() {
            return None;
        }
        if let ([pick], Ok(comparison)) = (picks.as_slice(), state.comparison_request()) {
            if !state.schema_objects.has_selection()
                && pick.source_name.as_deref() == Some(comparison.source.table.as_str())
                && pick.target_name.as_deref() == Some(comparison.target.table.as_str())
            {
                return Some(ActiveRequest::Table(PlanRequest {
                    comparison,
                    allow_destructive: options.allow_destructive,
                    include_indexes: options.include_indexes,
                }));
            }
        }
        let mut table_pairs = Vec::new();
        let mut missing_target_tables = Vec::new();
        let mut target_only_tables = Vec::new();
        for pick in picks {
            match (pick.source_name, pick.target_name) {
                (Some(source), Some(target)) => table_pairs.push((source, target)),
                (Some(source), None) => {
                    missing_target_tables.push(source.clone());
                    table_pairs.push((source.clone(), source));
                }
                (None, Some(target)) => target_only_tables.push(target),
                (None, None) => return None,
            }
        }
        Some(ActiveRequest::Unified(UnifiedPlanRequest {
            endpoints,
            table_pairs,
            missing_target_tables,
            target_only_tables,
            source_objects,
            target_objects,
            allow_destructive: options.allow_destructive,
            include_indexes: options.include_indexes,
        }))
    }

    pub(crate) fn invalidate_schema_plan(&mut self) {
        self.native_transfer.schema_deployment.reset();
        self.desktop.discard_native_schema_plan();
    }

    pub(crate) fn prepare_schema_plan(&mut self) {
        let Some(request) = self.active_schema_plan_request() else {
            return;
        };
        if self.native_transfer.schema_deployment.busy() {
            return;
        }
        self.invalidate_schema_plan();
        let form = &mut self.native_transfer.schema_deployment;
        let job = match request.clone() {
            ActiveRequest::Table(request) => AdapterJob::PrepareNativeSchemaPlan {
                epoch: form.epoch,
                request,
            },
            ActiveRequest::Unified(request) => AdapterJob::PrepareNativeUnifiedSchemaPlan {
                epoch: form.epoch,
                request,
            },
        };
        if self.desktop.begin_job(job) {
            form.pending = Some(Operation::Prepare);
            form.reviewed_scope = Some(request);
        } else {
            form.error = Some("Could not start schema plan review.".into());
        }
    }

    pub(crate) fn schema_plan_prepared(
        &mut self,
        epoch: u32,
        result: Result<ReviewedPlan, String>,
    ) {
        let current = self.active_schema_plan_request();
        let form = &mut self.native_transfer.schema_deployment;
        if epoch != form.epoch || form.pending != Some(Operation::Prepare) {
            return;
        }
        form.pending = None;
        if current.is_none() || current != form.reviewed_scope {
            self.invalidate_schema_plan();
            return;
        }
        match result {
            Ok(review) => form.review = Some(review),
            Err(error) => form.error = Some(error),
        }
    }

    pub(crate) fn schema_deploy_ready(&self) -> bool {
        let state = &self.native_transfer;
        let form = &state.schema_deployment;
        let Some(review) = &form.review else {
            return false;
        };
        let options = &state.profiles.schema_options;
        let (transaction_required, use_transaction) = form.reviewed_transaction(review);
        !form.busy()
            && form.result.is_none()
            && state
                .target
                .catalog
                .as_ref()
                .is_some_and(|catalog| !catalog.read_only)
            && self.active_schema_plan_request() == form.reviewed_scope
            && review.requirements.is_empty()
            && !review.statements.is_empty()
            && (use_transaction || !transaction_required)
            && (!options.require_rollback || (use_transaction && review.rollback_complete))
            && (!form.destructive()
                || (options.allow_destructive && form.confirmation.text == "DEPLOY"))
    }

    pub(crate) fn deploy_schema_plan(&mut self) {
        if !self.schema_deploy_ready() {
            return;
        }
        let state = &mut self.native_transfer;
        let form = &mut state.schema_deployment;
        let (Some(review), Some(plan)) = (&form.review, form.reviewed_scope.clone()) else {
            return;
        };
        form.epoch = form.epoch.wrapping_add(1);
        form.error = None;
        let token = review.token.clone();
        let require_rollback = state.profiles.schema_options.require_rollback;
        let (_, use_transaction) = form.reviewed_transaction(review);
        let confirmation = form.confirmation.text.clone();
        let job = match plan {
            ActiveRequest::Table(plan) => AdapterJob::DeployNativeSchemaPlan {
                epoch: form.epoch,
                request: DeployRequest {
                    plan,
                    token,
                    use_transaction,
                    require_rollback,
                    confirmation,
                },
            },
            ActiveRequest::Unified(plan) => AdapterJob::DeployNativeUnifiedSchemaPlan {
                epoch: form.epoch,
                request: UnifiedDeployRequest {
                    plan,
                    token,
                    use_transaction,
                    require_rollback,
                    confirmation,
                },
            },
        };
        if self.desktop.begin_job(job) {
            form.pending = Some(Operation::Deploy);
        } else {
            form.error =
                Some("Could not start schema deployment. Review the current schema again.".into());
            form.review = None;
        }
    }

    pub(crate) fn schema_plan_deployed(
        &mut self,
        epoch: u32,
        result: Result<DeployResult, String>,
    ) {
        let form = &mut self.native_transfer.schema_deployment;
        if epoch != form.epoch || form.pending != Some(Operation::Deploy) {
            return;
        }
        form.pending = None;
        // Both terminal outcomes consume the approved capability.
        form.reviewed_scope = None;
        match result {
            Ok(result) => form.result = Some(result),
            Err(error) => form.error = Some(error),
        }
    }
}

#[cfg(test)]
mod tests;
