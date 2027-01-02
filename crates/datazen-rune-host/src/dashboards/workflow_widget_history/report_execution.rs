//! Recheck the exact Workflow or pending report before executing and publishing.
use super::{list_exact, publish_checked, read_record, Key, RunSummary, Terminal, TerminalSeries};
use datazen_driver_bundle::file as local_db;
use uuid::Uuid;

use super::super::{
    host_scope, workflow_observation::observe_saved_workflow, workflow_projection_recipe,
    FileDashboardStore, FileWorkflowStore, WorkflowDefinitionRepository,
};
use crate::startup_diagnostics_consent::ProfileAnchor;
use datazen::workflow::domain::model::{WorkflowDefinition, WorkflowStep, WorkflowVisibility};
use datazen_driver_api::{ConnectionHandle, DatabaseDriver};
use std::{path::Path, sync::Arc};

/// Opaque to IPC. Only the native adapter can queue it with an exact session owner.
pub(crate) struct RunIntent {
    anchor: ProfileAnchor,
    board: String,
    widget: String,
    workflow: String,
    file_identity: String,
    key: Key,
    pub(crate) pending_report: bool,
}

impl RunIntent {
    pub(crate) fn prepare(
        anchor: ProfileAnchor,
        data: &Path,
        dashboards: &FileDashboardStore,
        workflows: &FileWorkflowStore,
        board: &str,
        widget: &str,
        workflow: &str,
        file_identity: &str,
    ) -> Option<Self> {
        let (key, recipe) = source(
            &anchor,
            data,
            dashboards,
            workflows,
            board,
            widget,
            workflow,
            file_identity,
        )?;
        Some(Self {
            anchor,
            board: board.to_owned(),
            widget: widget.to_owned(),
            workflow: workflow.to_owned(),
            file_identity: file_identity.to_owned(),
            key,
            pending_report: matches!(recipe, GuardedRecipe::Pending { .. }),
        })
    }

    pub(crate) fn ticket(
        &self,
        generation: u32,
        handle_id: &str,
        pool_id: &str,
    ) -> datazen_ui_api::native_dashboard_workflow_widget::Ticket {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(b"datazen-widget-session-ticket-v1");
        hash.update(self.key.prefix().as_bytes());
        hash.update(generation.to_le_bytes());
        for part in [handle_id, pool_id] {
            hash.update((part.len() as u64).to_le_bytes());
            hash.update(part.as_bytes());
        }
        datazen_ui_api::native_dashboard_workflow_widget::Ticket(hash.finalize().into())
    }

    pub(crate) fn admits_recipe(
        &self,
        data: &Path,
        dashboards: &FileDashboardStore,
        workflows: &FileWorkflowStore,
        connection: &str,
    ) -> Option<()> {
        self.projection_columns(data, dashboards, workflows, connection)
            .map(|_| ())
    }

    fn projection_columns(
        &self,
        data: &Path,
        dashboards: &FileDashboardStore,
        workflows: &FileWorkflowStore,
        connection: &str,
    ) -> Option<(String, Vec<String>)> {
        let (key, definition) = source(
            &self.anchor,
            data,
            dashboards,
            workflows,
            &self.board,
            &self.widget,
            &self.workflow,
            &self.file_identity,
        )?;
        if key != self.key {
            return None;
        }
        let projection = definition.project(&self.workflow, connection)?;
        Some((
            projection.column.to_owned(),
            projection
                .additional
                .into_iter()
                .map(str::to_owned)
                .collect(),
        ))
    }

    /// Read only by exact run ID and current widget/recipe, never execute a
    /// recipe or fall back to creation captures or shared Workflow history.
    pub(crate) fn read(
        &self,
        data: &Path,
        dashboards: &FileDashboardStore,
        workflows: &FileWorkflowStore,
        connection: &str,
        execution: Uuid,
        session_still_current: impl Fn() -> bool,
    ) -> Option<datazen_ui_api::native_dashboard_workflow_widget::ProjectionTable> {
        let recheck = || {
            if !session_still_current() {
                return None;
            }
            self.projection_columns(data, dashboards, workflows, connection)
        };
        if execution.get_version_num() != 4 {
            return None;
        }
        let columns = recheck()?;
        let root = self.anchor.try_clone_current_root()?;
        let record = read_record(&root, execution, &self.key).ok()?;
        if recheck()? != columns || !record.matches_series(&columns.1) {
            return None;
        }
        use datazen_ui_api::native_dashboard_workflow_widget::{
            ProjectionNumericSeries, ProjectionTable,
        };
        Some(ProjectionTable {
            column: columns.0,
            rows: record.integer_rows,
            series: record
                .series
                .into_iter()
                .map(|s| ProjectionNumericSeries {
                    column: s.column,
                    values: s.values,
                })
                .collect(),
        })
    }

    pub(crate) fn list(
        &self,
        data: &Path,
        dashboards: &FileDashboardStore,
        workflows: &FileWorkflowStore,
        connection: &str,
        session_still_current: impl Fn() -> bool,
    ) -> Option<Vec<RunSummary>> {
        if !session_still_current() {
            return None;
        }
        let columns = self.projection_columns(data, dashboards, workflows, connection)?;
        let root = self.anchor.try_clone_current_root()?;
        let history = list_exact(&root, &self.key, &columns.1).ok()?;
        let rechecked = self.projection_columns(data, dashboards, workflows, connection)?;
        (rechecked == columns && session_still_current()).then_some(history)
    }

    pub(crate) async fn preflight(
        &self,
        data: &Path,
        dashboards: &FileDashboardStore,
        workflows: &FileWorkflowStore,
        connection: &str,
        driver: &Arc<dyn DatabaseDriver>,
        handle: &ConnectionHandle,
        session_still_current: impl Fn() -> bool,
    ) -> Option<datazen_driver_bundle::file::ProjectionMainProof> {
        if !session_still_current() {
            return None;
        }
        let (key, definition) = source(
            &self.anchor,
            data,
            dashboards,
            workflows,
            &self.board,
            &self.widget,
            &self.workflow,
            &self.file_identity,
        )?;
        if key != self.key {
            return None;
        }
        let projection = definition.project(&self.workflow, connection)?;
        let proof = datazen_driver_bundle::file::preflight_retained_main_integer_projection(
            driver,
            handle,
            projection.table,
            projection.column,
            &projection.additional,
            projection.limit,
            &self.file_identity,
        )
        .await
        .ok()?;
        self.admits_recipe(data, dashboards, workflows, connection)?;
        (session_still_current() && proof.still_current()).then_some(proof)
    }

    pub(crate) async fn run(
        &self,
        data: &Path,
        dashboards: &FileDashboardStore,
        workflows: &FileWorkflowStore,
        connection: &str,
        driver: &Arc<dyn DatabaseDriver>,
        handle: &ConnectionHandle,
        proof: &datazen_driver_bundle::file::ProjectionMainProof,
        session_still_current: impl Fn() -> bool,
    ) -> Option<Uuid> {
        let recheck = || {
            let (key, definition) = source(
                &self.anchor,
                data,
                dashboards,
                workflows,
                &self.board,
                &self.widget,
                &self.workflow,
                &self.file_identity,
            )?;
            (key == self.key && session_still_current() && proof.still_current())
                .then_some(definition)
        };
        let definition = recheck()?;
        let projection = definition.project(&self.workflow, connection)?;
        let rows = datazen_driver_bundle::file::read_retained_main_integer_projection(
            driver,
            handle,
            projection.table,
            projection.column,
            &projection.additional,
            projection.limit,
            proof,
        )
        .await
        .ok()?;
        recheck()?;
        let root = self.anchor.try_clone_current_root()?;
        let execution = Uuid::new_v4();
        let mut keys = Vec::with_capacity(rows.len());
        let mut series: Vec<TerminalSeries> = projection
            .additional
            .iter()
            .map(|column| TerminalSeries {
                column: (*column).to_owned(),
                values: Vec::with_capacity(rows.len()),
            })
            .collect();
        for row in rows {
            if row.values.len() != series.len() {
                return None;
            }
            keys.push(row.primary_key);
            for (column, value) in series.iter_mut().zip(row.values) {
                column.values.push(value);
            }
        }
        let terminal = Terminal::from_projection(execution, self.key.clone(), keys, series).ok()?;
        publish_checked(&root, terminal, || recheck().is_some()).ok()?;
        // Even a genuinely archived result cannot become current if the
        // workflow or widget changed between revalidation and publication.
        recheck()?;
        Some(execution)
    }
}

enum GuardedRecipe {
    Workflow(WorkflowDefinition),
    Pending { connection: String, sql: String },
}

impl GuardedRecipe {
    fn project<'a>(
        &'a self,
        id: &str,
        connection: &str,
    ) -> Option<workflow_projection_recipe::Projection<'a>> {
        match self {
            Self::Workflow(definition) => {
                workflow_projection_recipe::parse(select_recipe(definition, id, connection)?)
            }
            Self::Pending {
                connection: owner,
                sql,
            } if owner == connection => workflow_projection_recipe::parse_pending(sql),
            Self::Pending { .. } => None,
        }
    }
}

fn source(
    anchor: &ProfileAnchor,
    data: &Path,
    dashboards: &FileDashboardStore,
    workflows: &FileWorkflowStore,
    board: &str,
    widget: &str,
    workflow: &str,
    file_identity: &str,
) -> Option<(Key, GuardedRecipe)> {
    if !anchor.app_root_matches(data) {
        return None;
    }
    let store_revision = anchor.workflow_projection_store_revision()?;
    if let Some((birth, revision, connection, sql)) =
        dashboards.pending_projection(board, widget, workflow, store_revision, file_identity)
    {
        let key = Key::from_observations(birth, revision, store_revision, file_identity);
        return Some((key, GuardedRecipe::Pending { connection, sql }));
    }
    let birth = dashboards.workflow_table_lifetime(board, widget, workflow)?;
    let cached = workflows.get_workflow(&host_scope(), workflow).ok()??;
    let saved = observe_saved_workflow(anchor, data, workflow, &cached).ok()?;
    let definition = decode_projection_workflow(&saved.record.definition_yaml)?;
    Some((
        Key::from_observations(
            birth.digest(),
            saved.content_revision,
            store_revision,
            file_identity,
        ),
        GuardedRecipe::Workflow(definition),
    ))
}

pub(crate) fn manual_report_source_revision(
    anchor: &ProfileAnchor,
    data: &Path,
    workflows: &FileWorkflowStore,
    workflow: &str,
    connection: &str,
) -> Option<[u8; 32]> {
    let cached = workflows.get_workflow(&host_scope(), workflow).ok()??;
    let saved = observe_saved_workflow(anchor, data, workflow, &cached).ok()?;
    let definition = decode_projection_workflow(&saved.record.definition_yaml)?;
    workflow_projection_recipe::parse(select_recipe(&definition, workflow, connection)?)?;
    Some(saved.content_revision)
}

fn select_recipe<'a>(d: &'a WorkflowDefinition, id: &str, connection: &str) -> Option<&'a str> {
    if d.id != id
        || d.visibility != WorkflowVisibility::User
        || !matches!(d.version.as_deref(), None | Some("1"))
        || d.schedule.is_some()
        || !d.variables.is_empty()
        || !d.blocks.is_empty()
        || d.output.is_some()
        || d.timeout_secs.is_some()
        || d.error_handling.is_some()
        || d.connection.as_deref() != Some(connection)
        || d.database.as_deref() != Some(local_db::CATALOG)
    {
        return None;
    }
    let [WorkflowStep::Query {
        sql,
        connection: None,
        database: None,
        timeout_secs: None,
        on_error: None,
        ..
    }] = d.steps.as_slice()
    else {
        return None;
    };
    Some(sql)
}

fn decode_projection_workflow(raw: &str) -> Option<WorkflowDefinition> {
    use serde_yaml::Value;
    let document: Value = serde_yaml::from_str(raw).ok()?;
    let root = document.as_mapping()?;
    let allowed = [
        "id",
        "name",
        "description",
        "version",
        "author",
        "variables",
        "connection",
        "database",
        "steps",
        "blocks",
        "output",
        "timeout_secs",
        "error_handling",
        "schedule",
        "visibility",
    ];
    if root
        .keys()
        .any(|key| !key.as_str().is_some_and(|s| allowed.contains(&s)))
    {
        return None;
    }
    let [step] = root
        .get(Value::String("steps".into()))?
        .as_sequence()?
        .as_slice()
    else {
        return None;
    };
    let allowed_step = [
        "type",
        "id",
        "sql",
        "connection",
        "database",
        "timeout_secs",
        "on_error",
    ];
    if step
        .as_mapping()?
        .keys()
        .any(|k| !k.as_str().is_some_and(|s| allowed_step.contains(&s)))
    {
        return None;
    }
    serde_yaml::from_value(document).ok()
}
