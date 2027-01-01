use super::*;
use crate::types::Section;
use crate::views::workflow_page::WorkflowRunPanel;
use datazen_ui_api::{
    AdapterDelivery, NativeWorkflowRun, StepExecutionResult, StepStatus,
    WorkflowExecutionResult as WireReport,
};

fn report(saved_id: &str, steps: usize) -> NativeWorkflowRun {
    NativeWorkflowRun {
        workflow_id: saved_id.into(),
        history_run_id: Some("history-owner".into()),
        summaries: vec![WorkflowStepResult {
            step: "select".into(),
            ok: true,
            summary: "fixture row".into(),
        }],
        report: WireReport {
            success: true,
            final_output: "complete".into(),
            total_time_ms: 4,
            error: None,
            steps: (0..steps)
                .map(|i| StepExecutionResult {
                    step_id: format!("step-{i}"),
                    step_type: "query".into(),
                    status: StepStatus::Success,
                    result: Some(serde_json::json!({
                        "columns": [{"name": "value"}],
                        "rows": [["kept allocation"]]
                    })),
                    execution_time_ms: 2,
                    error: None,
                    connection_name: None,
                    sql_executed: None,
                })
                .collect(),
        },
    }
}

fn run(id: &str, executing: bool, result: Option<Arc<WorkflowExecutionResult>>) -> WorkflowPanel {
    WorkflowPanel::Run(WorkflowRunPanel {
        id: id.into(),
        workflow_id: "same fixture title".into(),
        workflow_name: "same fixture title".into(),
        started_at: String::new(),
        result,
        is_executing: executing,
        variables: Vec::new(),
    })
}

fn two_panels() -> (AppState, Arc<WorkflowExecutionResult>) {
    let mut state = AppState::default();
    state.active = Section::Workflows;
    let visible: Arc<_> =
        WorkflowExecutionResult::from_native_report(report("visible-saved", 1).report).into();
    state.workflow_panels = vec![
        run("owner", true, None),
        run("visible", false, Some(Arc::clone(&visible))),
    ];
    state.workflow_active_panel = Some("visible".into());
    state.workflow_active_step = Some(0);
    state.workflow_generation = 42;
    state.workflow_loading = Some(42);
    state
        .workflow_saved_panel_ids
        .insert("owner".into(), "owner-saved".into());
    state
        .workflow_saved_panel_ids
        .insert("visible".into(), "visible-saved".into());
    state.workflow_pending_native_run = Some(("owner".into(), "owner-saved".into()));
    (state, visible)
}

fn deliver(state: &mut AppState, generation: u32, reply: NativeWorkflowRun) {
    state.deliver_host_job(AdapterDelivery::NativeWorkflowRun {
        generation,
        results: Ok(reply),
    });
}

#[test]
fn workflow_report_allocation_is_shared_by_its_owner_and_last_result() {
    let (mut state, visible) = two_panels();
    deliver(&mut state, 41, report("owner-saved", 1));
    assert!(state.latest_workflow_report().is_none());
    assert_eq!(state.workflow_loading, Some(42));

    let reply = report("owner-saved", 2);
    let source_rows = reply.report.steps[0].result.as_ref().unwrap()["rows"]
        .as_array()
        .unwrap()
        .as_ptr();
    deliver(&mut state, 42, reply);
    let WorkflowPanel::Run(owner) = &state.workflow_panels[0] else {
        panic!("the original owner is a live run panel");
    };
    assert!(!owner.is_executing);
    let accepted = owner.result.as_ref().unwrap();
    let last = state.workflow_run_results.latest.as_ref().unwrap();
    assert!(Arc::ptr_eq(accepted, last));
    assert_eq!(
        accepted.steps[0].result.as_ref().unwrap()["rows"]
            .as_array()
            .unwrap()
            .as_ptr(),
        source_rows,
        "the run tab must not deep-copy the host result rows"
    );
    assert_eq!(state.latest_workflow_summaries()[0].summary, "fixture row");
    assert_eq!(state.workflow_active_step, Some(0));
    assert!(Arc::ptr_eq(
        state
            .active_workflow_run_panel()
            .unwrap()
            .result
            .as_ref()
            .unwrap(),
        &visible
    ));
    assert!(state.workflow_loading.is_none());

    let kept = Arc::clone(last);
    state.close_workflow_panel("owner");
    assert!(Arc::ptr_eq(
        state.workflow_run_results.latest.as_ref().unwrap(),
        &kept
    ));
}

#[test]
fn closed_or_mismatched_run_cannot_adopt_the_visible_panels_result() {
    for close_first in [false, true] {
        let (mut state, visible) = two_panels();
        if close_first {
            state.close_workflow_panel("owner");
        }
        let replied_id = if close_first {
            "owner-saved"
        } else {
            "visible-saved"
        };
        deliver(&mut state, 42, report(replied_id, 3));
        assert!(state.latest_workflow_report().is_none());
        assert!(state.latest_workflow_summaries().is_empty());
        assert!(state.workflow_loading.is_none());
        assert_eq!(state.workflow_active_step, Some(0));
        assert!(Arc::ptr_eq(
            state
                .active_workflow_run_panel()
                .unwrap()
                .result
                .as_ref()
                .unwrap(),
            &visible
        ));
    }
}
