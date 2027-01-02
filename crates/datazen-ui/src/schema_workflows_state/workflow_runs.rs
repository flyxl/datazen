use crate::state_def::WorkflowOperationNotice;

use std::{collections::BTreeMap, rc::Rc, sync::Arc};

use crate::state_def::AppState;
use crate::views::workflow_page::{first_shown_index, WorkflowPanel, WorkflowVariableItem};
use datazen_ui_api::{
    AdapterJob, NativeWorkflowRun, NativeWorkflowRunScope, StepExecutionResult, StepStatus, WorkflowExecutionResult,
    WorkflowStepResult, WorkspaceApi, DESKTOP_NOT_IMPLEMENTED,
};
use serde_json::Value;

pub(crate) enum WorkflowRunReply {
    Saved(Result<NativeWorkflowRun, String>),
    Legacy(Result<Vec<WorkflowStepResult>, String>),
}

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

enum RunOwner {
    Page(String),
    Compact(Rc<NativeWorkflowRunScope>),
}

struct InFlight {
    owner: Option<RunOwner>,
    saved_id: Option<String>,
}

pub(crate) fn workflow_run_fields(
    variables: &[WorkflowVariableItem],
) -> Vec<(WorkflowVariableItem, rune::TextEdit)> {
    variables.iter().cloned().map(|mut definition| {
        let edit = rune::TextEdit::new(definition.default.take().unwrap_or_default());
        (definition, edit)
    }).collect()
}

pub(crate) fn workflow_run_variables(
    fields: &[(WorkflowVariableItem, rune::TextEdit)],
) -> Result<BTreeMap<String, Value>, String> {
    let mut variables = BTreeMap::new();
    for (definition, edit) in fields {
        if edit.text.is_empty() {
            continue;
        }
        let value = if definition.var_type == "number" {
            Value::Number(
                edit.text.parse::<serde_json::Number>()
                    .map_err(|_| format!("Invalid number: {}", definition.name))?,
            )
        } else {
            Value::String(edit.text.clone())
        };
        variables.insert(definition.name.clone(), value);
    }
    Ok(variables)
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
            let _ = run.owner.take_if(|owner| matches!(owner, RunOwner::Page(panel) if panel.as_str() == id));
        }
    }

    pub(crate) fn retire_compact(&mut self, scope: &Rc<NativeWorkflowRunScope>) {
        if let Some(run) = self.pending.as_mut() {
            let _ = run.owner.take_if(|owner| matches!(owner, RunOwner::Compact(current) if Rc::ptr_eq(current, scope)));
        }
    }
}

impl AppState {
    pub fn latest_workflow_report(&self) -> Option<&WorkflowExecutionResult> {
        self.workflow.workflow_runs
            .latest
            .as_ref()
            .map(|(report, _)| report.as_ref())
    }

    pub fn latest_workflow_summaries(&self) -> &[WorkflowStepResult] {
        self.workflow.workflow_runs
            .latest
            .as_ref()
            .map_or(&[], |(_, steps)| steps.as_slice())
    }

    pub fn workflow_run_is_pending(&self) -> bool {
        self.workflow.workflow_runs.pending.is_some()
    }

    pub fn workflow_panel_is_running(&self, id: &str) -> bool {
        matches!(self.workflow.workflow_runs.pending.as_ref().and_then(|run| run.owner.as_ref()),
            Some(RunOwner::Page(panel)) if panel == id)
    }

    pub(crate) fn compact_workflow_pending(&self, scope: &Rc<NativeWorkflowRunScope>) -> bool {
        matches!(self.workflow.workflow_runs.pending.as_ref().and_then(|run| run.owner.as_ref()),
            Some(RunOwner::Compact(current)) if Rc::ptr_eq(current, scope))
    }

    pub(crate) fn start_compact_workflow_run(
        &mut self,
        scope: Rc<NativeWorkflowRunScope>,
        workflow_id: String,
        variables: BTreeMap<String, Value>,
    ) {
        if self.workflow_run_is_pending() {
            return;
        }
        let Some(generation) = self.workflow.workflow_runs.generation.checked_add(1) else {
            self.compact_workflow_error("No more workflows can run in this session.".into());
            return;
        };
        let job = AdapterJob::RunNativeWorkflowById {
            generation,
            workflow_id: workflow_id.clone(),
            scope: Some(scope.as_ref().clone()),
            variables,
        };
        self.workflow.workflow_runs.generation = generation;
        self.workflow.workflow_runs.pending = Some(InFlight {
            owner: Some(RunOwner::Compact(scope)),
            saved_id: Some(workflow_id),
        });
        if !self.desktop.begin_job(job) {
            self.finish_workflow_run(generation, WorkflowRunReply::Saved(Err(
                "Could not start the saved workflow for the current connection.".into(),
            )));
        }
    }

    pub(crate) fn start_workflow_run(
        &mut self,
        slot: usize,
        variables: BTreeMap<String, Value>,
    ) {
        let Some(generation) = self.workflow.workflow_runs.generation.checked_add(1) else {
            self.workflow.workflow_operation_notice =
                Some(WorkflowOperationNotice::Operation("No more workflows can run in this session.".into()));
            return;
        };
        let demo = self.demo_fallback_allowed();
        let Some(WorkflowPanel::Run(run)) = self.workflow.workflow_panels.get_mut(slot) else {
            return;
        };
        let panel = run.id.clone();
        let name = &run.workflow_id;
        let saved_id = run.saved_id.clone();
        let job = if let Some(id) = saved_id.as_ref() {
            run.history_run_id = None;
            AdapterJob::RunNativeWorkflowById {
                generation,
                workflow_id: id.clone(),
                scope: None,
                variables,
            }
        } else {
            AdapterJob::RunWorkflow {
                generation,
                name: name.clone(),
                variables,
            }
        };
        self.workflow.workflow_operation_notice = None;
        self.workflow.workflow_active_step = None;
        self.workflow.workflow_runs.clear_latest();
        self.workflow.workflow_runs.generation = generation;
        let saved = saved_id.is_some();
        self.workflow.workflow_runs.pending = Some(InFlight {
            owner: Some(RunOwner::Page(panel)),
            saved_id,
        });
        if self.desktop.begin_job(job) {
            return;
        }
        let reply = if saved {
            WorkflowRunReply::Saved(Err("Could not start the saved workflow by ID.".into()))
        } else {
            let result = match self.desktop.run_workflow(name) {
                Err(error) if error == DESKTOP_NOT_IMPLEMENTED && demo => {
                    self.workspace.run_workflow(name)
                }
                other => other,
            };
            WorkflowRunReply::Legacy(result)
        };
        self.finish_workflow_run(generation, reply);
    }

    pub(crate) fn finish_workflow_run(&mut self, generation: u32, reply: WorkflowRunReply) {
        let store = &mut self.workflow.workflow_runs;
        if generation != store.generation
            || !store.pending.as_ref().is_some_and(|run| {
                run.saved_id.is_some() == matches!(reply, WorkflowRunReply::Saved(_))
            })
        {
            return;
        }
        let Some(InFlight {
            owner: Some(owner),
            saved_id,
        }) = store.pending.take()
        else {
            return;
        };
        let id = match owner {
            RunOwner::Page(id) => id,
            RunOwner::Compact(scope) => {
                if let (Some(saved_id), WorkflowRunReply::Saved(reply)) = (saved_id, reply) {
                    self.finish_compact_workflow_run(&scope, &saved_id, reply);
                }
                return;
            }
        };
        let legacy_error = match &reply {
            WorkflowRunReply::Legacy(Err(error)) => {
                Some(self.legacy_workflow_error(error, "workflows.legacyRunFailed"))
            }
            _ => None,
        };
        let Some(WorkflowPanel::Run(run)) = self
            .workflow.workflow_panels
            .iter_mut()
            .find(|panel| panel.id() == id)
        else {
            return;
        };
        let result = match reply {
            WorkflowRunReply::Saved(Ok(answer))
                if saved_id.as_ref() == Some(&answer.workflow_id)
                    && run.saved_id == saved_id =>
            {
                Some((answer.report, Vec::new(), answer.history_run_id))
            }
            WorkflowRunReply::Saved(Ok(_)) => {
                self.workflow.workflow_operation_notice =
                    Some(WorkflowOperationNotice::Operation("The workflow result did not match the saved ID.".into()));
                None
            }
            WorkflowRunReply::Saved(Err(error)) => {
                self.workflow.workflow_operation_notice = Some(WorkflowOperationNotice::Operation(error));
                None
            }
            WorkflowRunReply::Legacy(Ok(summaries)) => Some((
                Arc::new(legacy_summary_report(&summaries)),
                summaries,
                None,
            )),
            WorkflowRunReply::Legacy(Err(_)) => {
                self.workflow.workflow_operation_notice = legacy_error.map(WorkflowOperationNotice::Operation);
                None
            }
        };
        run.history_run_id = None;
        let steps = result.map(|(report, summaries, run_id)| {
            let steps = report.steps.len();
            run.history_run_id = run_id.filter(|_| report.success);
            run.result = Some(Arc::clone(&report));
            self.workflow.workflow_runs.latest = Some((report, summaries));
            steps
        });
        if self.workflow.workflow_active_panel.as_deref() == Some(id.as_str()) {
            self.retire_workflow_csv_picker();
            if let Some(steps) = steps {
                self.workflow.workflow_active_step = first_shown_index(steps, self.workflow_step_order());
            }
        }
    }
}

#[cfg(test)]
#[path = "workflow_runs_tests.rs"]
mod workflow_runs_tests;
