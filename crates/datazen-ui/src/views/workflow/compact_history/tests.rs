use super::*;
use crate::views::workflow::{StepExecutionResult, StepUiChange, WorkflowStepStatus};

#[test]
fn a_retired_history_report_cannot_update_the_next_reports_same_step() {
    let report = Arc::new(WorkflowExecutionResult {
        success: true,
        final_output: String::new(),
        total_time_ms: 9,
        error: None,
        steps: vec![StepExecutionResult {
            step_id: "same-step".into(),
            step_type: "query".into(),
            status: WorkflowStepStatus::Success,
            result: Some(serde_json::json!([{"v": 5}])),
            execution_time_ms: 3,
            error: None,
            connection_name: None,
            sql_executed: Some("SELECT 5".into()),
        }],
    });
    let mut first = HistoryDetail::new(Arc::clone(&report));
    assert!(Arc::ptr_eq(&first.report, &report));
    let retired = Rc::clone(&first.lease);
    first.change(&retired, 0, StepUiChange::ToggleStep);
    first.change(&retired, 0, StepUiChange::ShowChart(true));
    assert!(first.steps[&0].chart_mode);
    drop(first);
    let mut next = HistoryDetail::new(Arc::clone(&report));
    assert!(Arc::ptr_eq(&next.report, &report));
    let current = Rc::clone(&next.lease);
    assert!(!next.change(&retired, 0, StepUiChange::ToggleStep));
    assert!(!next.change(&current, 1, StepUiChange::ToggleStep));
    assert!(next.steps.is_empty());
    assert!(next.change(&current, 0, StepUiChange::ToggleStep));
    assert!(next.steps[&0].expanded);
    assert!(!next.steps[&0].chart_mode);
}
