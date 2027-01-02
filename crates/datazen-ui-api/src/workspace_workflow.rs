
use crate::WorkflowExecutionResult;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowCsvTable {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<serde_json::Value>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowStepResult {
    pub step: String,
    pub ok: bool,
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeWorkflowRun {
    pub report: Arc<WorkflowExecutionResult>,
    pub workflow_id: String,
    pub history_run_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workflow {
    pub name: String,
    pub steps: Vec<String>,
}
