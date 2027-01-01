//! The two reply contracts of one native workflow runner. A saved-ID run
//! transfers the canonical report; only the by-name compatibility rail formats summaries.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use datazen::connection::domain::ConnectionRepository;
use datazen::workflow::{
    application::registry::WorkflowRegistry,
    domain::model::{StepStatus, WorkflowExecutionResult as CoreWorkflowResult, WorkflowVisibility},
    engine::executor::WorkflowExecutor,
};
use datazen_ui_api::{
    AdapterDelivery, NativeWorkflowRun, StepExecutionResult, StepStatus as UiStatus,
    WorkflowExecutionResult, WorkflowStepResult,
};

use super::{workflow_host::{LiveWorkflowHost, WorkflowAttachment}, LiveSession};
use crate::workflow_run_history::FileWorkflowRunHistory;

pub(super) enum WorkflowRunTarget {
    LegacyName(String),
    SavedId(String),
}

impl WorkflowRunTarget {
    pub(super) fn into_delivery(
        self,
        generation: u32,
        results: Result<NativeWorkflowRun, String>,
    ) -> AdapterDelivery {
        match self {
            Self::LegacyName(_) => AdapterDelivery::WorkflowRun {
                generation,
                results: results.map(|answer| {
                    answer
                        .report
                        .steps
                        .iter()
                        .map(legacy_summary)
                        .collect()
                }),
            },
            Self::SavedId(_) => AdapterDelivery::NativeWorkflowRun {
                generation,
                results,
            },
        }
    }
}

fn legacy_summary(step: &StepExecutionResult) -> WorkflowStepResult {
    WorkflowStepResult {
        step: step.sql_executed.as_ref().unwrap_or(&step.step_id).clone(),
        ok: step.status == UiStatus::Success,
        summary: match (&step.error, &step.result) {
            (Some(error), _) => error.clone(),
            (None, Some(value)) => {
                if let Some(rows) = value.get("rows_count").and_then(|rows| rows.as_u64()) {
                    format!("{rows} rows")
                } else {
                    value.to_string()
                }
            }
            (None, None) => format!("{:?}", step.status),
        },
    }
}

/// Move the Core payload into the single immutable UI/history report.
pub(crate) fn share_native_workflow_report(
    result: CoreWorkflowResult,
) -> Arc<WorkflowExecutionResult> {
    let steps = result
        .steps
        .into_iter()
        .map(|step| StepExecutionResult {
            step_id: step.step_id,
            step_type: step.step_type,
            status: match step.status {
                StepStatus::Success => UiStatus::Success,
                StepStatus::Failed => UiStatus::Failed,
                StepStatus::Skipped => UiStatus::Skipped,
                StepStatus::TimedOut => UiStatus::TimedOut,
            },
            result: step.result,
            execution_time_ms: step.execution_time_ms,
            error: step.error,
            connection_name: step.connection_name,
            sql_executed: step.sql_executed,
        })
        .collect();
    Arc::new(WorkflowExecutionResult {
        success: result.success,
        final_output: result.final_output,
        steps,
        total_time_ms: result.total_time_ms,
        error: result.error,
    })
}

/// Run the Core workflow once against the live session and persist its original report.
pub(super) async fn run_workflow_engine(
    workflows: &Arc<WorkflowRegistry>,
    repository: &Arc<dyn ConnectionRepository>,
    session: &Arc<Mutex<LiveSession>>,
    history: &FileWorkflowRunHistory,
    target: &WorkflowRunTarget,
    attachment: WorkflowAttachment<'_>,
    mut variables: BTreeMap<String, serde_json::Value>,
) -> Result<NativeWorkflowRun, String> {
    let scope = crate::dashboards::host_scope();
    let definition = match target {
        WorkflowRunTarget::LegacyName(name) => workflows
            .list_definitions(&scope)
            .await
            .into_iter()
            .find(|definition| definition.name == *name)
            .ok_or_else(|| format!("no workflow {name}"))?,
        WorkflowRunTarget::SavedId(id) => {
            // Resolve only a unique visible record by stable ID. A hidden or
            // duplicate ID is not a second meaning for the selected workflow.
            let store = workflows.store();
            let mut records = store
                .list_workflows(&scope, WorkflowVisibility::User)?
                .into_iter()
                .filter(|record| record.id == *id);
            records
                .next()
                .ok_or("The selected workflow is no longer available.")?;
            if records.next().is_some()
                || store
                    .list_workflows(&scope, WorkflowVisibility::DashboardHidden)?
                    .iter()
                    .any(|other| other.id == *id)
            {
                return Err("Several workflow records have that ID; no workflow was run.".into());
            }
            workflows
                .get(&scope, id)
                .await
                .filter(|definition| definition.id == *id)
                .ok_or("The selected workflow is no longer available.")?
        }
    };
    let connection = {
        let session = session.lock().map_err(|_| "the live session is not open")?;
        if !session.is_open() {
            return Err("the live session is not open".into());
        }
        if !attachment.owns(&session) {
            return Err("The workflow's live attachment changed.".into());
        }
        session.connection.clone()
    };
    let host = LiveWorkflowHost {
        session: Arc::clone(session),
        attachment,
        repository: Arc::clone(repository),
    };
    // Only currently declared parameters can bind into the production context.
    let bindings = definition
        .variables
        .iter()
        .filter_map(|definition| {
            variables
                .remove(&definition.name)
                .map(|value| (definition.name.clone(), value))
        })
        .collect();
    let result = WorkflowExecutor::execute(
        &definition,
        &host,
        connection.as_deref(),
        &serde_json::Value::Object(bindings),
    )
    .await?;
    let report = share_native_workflow_report(result);
    // The SQL may already have committed. Don't turn a history write failure
    // into a retryable operation failure or run the workflow twice.
    let workflow_id = definition.id;
    let history_run_id =
        match history.record(workflow_id.clone(), definition.name, Arc::clone(&report)) {
            Ok(id) => Some(id),
            Err(error) => {
                eprintln!("Could not record native workflow history: {error}");
                None
            }
        };
    Ok(NativeWorkflowRun {
        report,
        workflow_id,
        history_run_id,
    })
}
