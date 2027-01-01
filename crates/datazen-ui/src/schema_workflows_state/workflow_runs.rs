//! One admission token for a workflow run, and its immutable retained report.

use std::{collections::BTreeMap, sync::Arc};

use crate::state_def::AppState;
use crate::views::workflow_page::{first_shown_index, WorkflowPanel};
use datazen_ui_api::{
    AdapterJob, NativeWorkflowRun, StepExecutionResult, StepStatus, WorkflowExecutionResult,
    WorkflowStepResult, WorkspaceApi, DESKTOP_NOT_IMPLEMENTED,
};
use serde_json::Value;

pub(crate) enum WorkflowRunReply {
    Saved(Result<NativeWorkflowRun, String>),
    Legacy(Result<Vec<WorkflowStepResult>, String>),
}

// Only the admitted legacy reply needs a projection. An actual saved run
// moves its canonical report straight into the panel's shared result.
fn legacy_summary_report(summaries: &[WorkflowStepResult]) -> WorkflowExecutionResult {
    WorkflowExecutionResult {
        success: summaries.iter().all(|step| step.ok),
        final_output: String::new(),
        steps: summaries
            .iter()
            .map(|step| StepExecutionResult {
                step_id: step.step.clone(),
                step_type: String::new(),
                status: if step.ok {
                    StepStatus::Success
                } else {
                    StepStatus::Failed
                },
                result: None,
                execution_time_ms: 0,
                error: (!step.ok).then(|| step.summary.clone()),
                connection_name: None,
                sql_executed: None,
            })
            .collect(),
        total_time_ms: 0,
        error: None,
    }
}

struct InFlight {
    // Closing the panel retires delivery, not the worker or disconnect guard.
    panel: Option<String>,
    saved_id: Option<String>,
}

#[derive(Default)]
pub(crate) struct WorkflowRuns {
    generation: u32,
    pending: Option<InFlight>,
    latest: Option<(Arc<WorkflowExecutionResult>, Vec<WorkflowStepResult>)>,
}

impl WorkflowRuns {
    pub(crate) fn clear_latest(&mut self) {
        self.latest = None;
    }

    pub(crate) fn retire_panel(&mut self, id: &str) {
        if let Some(run) = self.pending.as_mut() {
            let _ = run.panel.take_if(|panel| panel.as_str() == id);
        }
    }
}

impl AppState {
    pub fn latest_workflow_report(&self) -> Option<&WorkflowExecutionResult> {
        self.workflow_runs
            .latest
            .as_ref()
            .map(|(report, _)| report.as_ref())
    }

    pub fn latest_workflow_summaries(&self) -> &[WorkflowStepResult] {
        self.workflow_runs
            .latest
            .as_ref()
            .map_or(&[], |(_, steps)| steps.as_slice())
    }

    pub fn workflow_run_is_pending(&self) -> bool {
        self.workflow_runs.pending.is_some()
    }

    pub fn workflow_panel_is_running(&self, id: &str) -> bool {
        self.workflow_runs
            .pending
            .as_ref()
            .and_then(|run| run.panel.as_deref())
            == Some(id)
    }

    pub(crate) fn start_workflow_run(
        &mut self,
        panel: String,
        name: String,
        saved_id: Option<String>,
        variables: BTreeMap<String, Value>,
    ) {
        let Some(generation) = self.workflow_runs.generation.checked_add(1) else {
            self.workflow_operation_error =
                Some("No more workflows can run in this session.".into());
            return;
        };
        let job = if let Some(id) = saved_id.as_ref() {
            self.workflow_add_dashboard.forget_panel(&panel);
            AdapterJob::RunNativeWorkflowById {
                generation,
                workflow_id: id.clone(),
                variables,
            }
        } else {
            AdapterJob::RunWorkflow {
                generation,
                name: name.clone(),
                variables,
            }
        };
        self.workflow_operation_error = None;
        self.workflow_active_step = None;
        self.workflow_runs.clear_latest();
        self.workflow_runs.generation = generation;
        let saved = saved_id.is_some();
        self.workflow_runs.pending = Some(InFlight {
            panel: Some(panel),
            saved_id,
        });
        if self.desktop.begin_job(job) {
            return;
        }
        let reply = if saved {
            WorkflowRunReply::Saved(Err("Could not start the saved workflow by ID.".into()))
        } else {
            let result = match self.desktop.run_workflow(&name) {
                Err(error) if error == DESKTOP_NOT_IMPLEMENTED => {
                    self.workspace.run_workflow(&name)
                }
                other => other,
            };
            WorkflowRunReply::Legacy(result)
        };
        self.finish_workflow_run(generation, reply);
    }

    pub(crate) fn finish_workflow_run(&mut self, generation: u32, reply: WorkflowRunReply) {
        let store = &mut self.workflow_runs;
        if generation != store.generation
            || !store.pending.as_ref().is_some_and(|run| {
                run.saved_id.is_some() == matches!(reply, WorkflowRunReply::Saved(_))
            })
        {
            return;
        }
        let Some(InFlight {
            panel: Some(id),
            saved_id,
        }) = store.pending.take()
        else {
            return;
        };
        let Some(WorkflowPanel::Run(run)) = self
            .workflow_panels
            .iter_mut()
            .find(|panel| panel.id() == id)
        else {
            return;
        };
        let result = match reply {
            WorkflowRunReply::Saved(Ok(answer))
                if saved_id.as_ref() == Some(&answer.workflow_id)
                    && self.workflow_saved_panel_ids.get(&id) == saved_id.as_ref() =>
            {
                Some((answer.report, answer.summaries, answer.history_run_id))
            }
            WorkflowRunReply::Saved(Ok(_)) => {
                self.workflow_operation_error =
                    Some("The workflow result did not match the saved ID.".into());
                None
            }
            WorkflowRunReply::Saved(Err(error)) => {
                self.workflow_operation_error = Some(error);
                None
            }
            WorkflowRunReply::Legacy(Ok(summaries)) => Some((
                legacy_summary_report(&summaries),
                summaries,
                None,
            )),
            WorkflowRunReply::Legacy(Err(_)) => None,
        };
        let steps = result.map(|(report, summaries, run_id)| {
            let steps = report.steps.len();
            self.workflow_add_dashboard
                .set_run_provenance(id.clone(), run_id.filter(|_| report.success));
            let shared = Arc::new(report);
            run.result = Some(Arc::clone(&shared));
            self.workflow_runs.latest = Some((shared, summaries));
            steps
        });
        if steps.is_none() {
            self.workflow_add_dashboard.forget_panel(&id);
        }
        if self.workflow_active_panel.as_deref() == Some(id.as_str()) {
            self.retire_workflow_csv_picker();
            if let Some(steps) = steps {
                self.workflow_active_step = first_shown_index(steps, self.workflow_step_order());
            }
        }
    }
}

#[cfg(test)]
#[path = "workflow_runs_tests.rs"]
mod workflow_runs_tests;
