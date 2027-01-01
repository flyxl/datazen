//! The run panel and the last-run slot own one immutable report.

use std::sync::Arc;

use crate::state_def::AppState;
use crate::views::workflow_page::{first_shown_index, WorkflowPanel};
use crate::views::WorkflowExecutionResult;
use datazen_ui_api::WorkflowStepResult;

/// The last accepted run survives closing its tab. It shares the immutable
/// report with that tab rather than retaining a second copy of its results.
#[derive(Default)]
pub(crate) struct WorkflowRunResults {
    latest: Option<Arc<WorkflowExecutionResult>>,
    summaries: Vec<WorkflowStepResult>,
}

impl WorkflowRunResults {
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }
}

impl AppState {
    pub fn latest_workflow_report(&self) -> Option<&WorkflowExecutionResult> {
        self.workflow_run_results.latest.as_deref()
    }

    pub fn latest_workflow_summaries(&self) -> &[WorkflowStepResult] {
        &self.workflow_run_results.summaries
    }

    /// The lite adapter's result reaches only its executing run panel.
    pub fn set_workflow_results(&mut self, results: Vec<WorkflowStepResult>) {
        let report = WorkflowExecutionResult::from_step_results(&results);
        self.set_workflow_report(results, report, None);
    }

    pub(crate) fn set_native_workflow_report(&mut self, result: datazen_ui_api::NativeWorkflowRun) {
        let Some((panel_id, saved_id)) = self.workflow_pending_native_run.take() else {
            return; // canceled/closed pane, never deliver to a new or legacy pane
        };
        if saved_id != result.workflow_id
            || self.workflow_saved_panel_ids.get(&panel_id) != Some(&saved_id)
        {
            self.clear_workflow_results();
            self.workflow_operation_error =
                Some("The workflow result did not match the saved ID.".into());
            return;
        }
        let report = WorkflowExecutionResult::from_native_report(result.report);
        self.set_workflow_report(
            result.summaries,
            report,
            Some((panel_id, result.history_run_id)),
        );
    }

    fn set_workflow_report(
        &mut self,
        results: Vec<WorkflowStepResult>,
        report: WorkflowExecutionResult,
        delivery: Option<(String, Option<String>)>,
    ) {
        let Some(panel) = self
            .workflow_panels
            .iter_mut()
            .find_map(|panel| match panel {
                WorkflowPanel::Run(run)
                    if run.is_executing
                        && delivery
                            .as_ref()
                            .is_none_or(|(panel_id, _)| panel_id == &run.id) =>
                {
                    Some(run)
                }
                _ => None,
            })
        else {
            return;
        };
        let active = self.workflow_active_panel.as_deref() == Some(panel.id.as_str());
        let run_id = delivery.and_then(|(_, id)| id).filter(|_| report.success);
        let steps = report.steps.len();
        let report = Arc::new(report);
        self.workflow_add_dashboard
            .set_run_provenance(panel.id.clone(), run_id);
        panel.is_executing = false;
        panel.result = Some(Arc::clone(&report));
        self.workflow_run_results = WorkflowRunResults {
            latest: Some(report),
            summaries: results,
        };
        if active {
            self.retire_workflow_csv_picker();
            self.workflow_active_step = first_shown_index(steps, self.workflow_step_order());
        }
    }

    /// T019: a failed run reports nothing; both reads of it go together.
    /// T145: the catch branch resets the executing panel (React's
    /// `isExecuting: false`).
    pub fn clear_workflow_results(&mut self) {
        self.retire_workflow_csv_picker();
        self.workflow_pending_native_run = None;
        self.workflow_run_results.clear();
        for panel in &mut self.workflow_panels {
            if let crate::views::workflow_page::WorkflowPanel::Run(run) = panel {
                if run.is_executing {
                    self.workflow_add_dashboard.forget_panel(&run.id);
                }
                run.is_executing = false;
            }
        }
    }
}

#[cfg(test)]
#[path = "workflow_runs_tests.rs"]
mod workflow_runs_tests;
