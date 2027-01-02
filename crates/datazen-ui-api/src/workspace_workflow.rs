//! Workflow run results and the original compact workspace workflow contracts.

use crate::WorkflowExecutionResult;
use std::sync::Arc;

/// Exact displayed loaded rows of a retained Workflow statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowCsvTable {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<serde_json::Value>>,
}

/// One step's run result: the step name, success, a one-line summary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowStepResult {
    pub step: String,
    pub ok: bool,
    pub summary: String,
}

/// A native saved-ID run shares the original typed report with local history.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeWorkflowRun {
    pub report: Arc<WorkflowExecutionResult>,
    pub workflow_id: String,
    /// The immutable original result, if workflow history persisted it.
    pub history_run_id: Option<String>,
}

/// One workflow: a name and its steps, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workflow {
    pub name: String,
    pub steps: Vec<String>,
}
