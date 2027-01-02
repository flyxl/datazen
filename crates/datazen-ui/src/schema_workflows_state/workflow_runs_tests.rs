use crate::state_def::WorkflowOperationNotice;
use super::*;
use crate::types::Section;
use crate::views::workflow_page::WorkflowRunPanel;
use datazen_ui_api::AdapterDelivery;

fn report(saved_id: &str, steps: usize) -> NativeWorkflowRun {
    NativeWorkflowRun {
        workflow_id: saved_id.into(),
        history_run_id: Some("history-owner".into()),
        report: Arc::new(WorkflowExecutionResult {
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
        }),
    }
}

fn run(id: &str, saved_id: &str, result: Option<Arc<WorkflowExecutionResult>>) -> WorkflowPanel {
    let mut run = WorkflowRunPanel::new(
        id.into(),
        "same fixture title".into(),
        "same fixture title".into(),
        String::new(),
        result,
        Vec::new(),
    );
    run.saved_id = Some(saved_id.into());
    if run.result.is_some() {
        run.history_run_id = Some("visible-original".into());
    }
    WorkflowPanel::Run(run)
}

fn two_panels() -> (AppState, Arc<WorkflowExecutionResult>) {
    let mut state = AppState::default();
    state.active = Section::Workflows;
    let visible = report("visible-saved", 1).report;
    state.workflow.workflow_panels = vec![
        run("owner", "owner-saved", None),
        run("visible", "visible-saved", Some(Arc::clone(&visible))),
    ];
    state.workflow.workflow_active_panel = Some("visible".into());
    state.workflow.workflow_active_step = Some(0);
    state.workflow.workflow_runs.generation = 42;
    state.workflow.workflow_runs.pending = Some(InFlight {
        owner: Some(RunOwner::Page("owner".into())),
        saved_id: Some("owner-saved".into()),
    });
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
    assert!(state.workflow_run_is_pending());
    assert!(state.workflow_panel_is_running("owner"));
    assert!(!state.workflow_panel_is_running("visible"));

    let reply = report("owner-saved", 2);
    let original = Arc::clone(&reply.report);
    let source_steps = original.steps.as_ptr();
    let source_rows = reply.report.steps[0].result.as_ref().unwrap()["rows"]
        .as_array()
        .unwrap()
        .as_ptr();
    deliver(&mut state, 42, reply);
    let WorkflowPanel::Run(owner) = &state.workflow.workflow_panels[0] else {
        panic!("the original owner is a live run panel");
    };
    assert!(!state.workflow_panel_is_running(&owner.id));
    assert_eq!(owner.saved_id.as_deref(), Some("owner-saved"));
    assert_eq!(owner.history_run_id.as_deref(), Some("history-owner"));
    assert_eq!(state.workflow.active_workflow_run_panel().unwrap().history_run_id.as_deref(), Some("visible-original"));
    let accepted = owner.result.as_ref().unwrap();
    let (last, _) = state.workflow.workflow_runs.latest.as_ref().unwrap();
    assert!(Arc::ptr_eq(accepted, last));
    assert!(Arc::ptr_eq(accepted, &original));
    assert_eq!(accepted.steps.as_ptr(), source_steps, "delivery moves the original API DTO");
    assert_eq!(
        accepted.steps[0].result.as_ref().unwrap()["rows"]
            .as_array()
            .unwrap()
            .as_ptr(),
        source_rows,
        "the run tab must not deep-copy the host result rows"
    );
    assert!(state.latest_workflow_summaries().is_empty(), "saved reports have no legacy projection");
    assert_eq!(state.workflow.workflow_active_step, Some(0));
    assert!(Arc::ptr_eq(
        state
            .workflow.active_workflow_run_panel()
            .unwrap()
            .result
            .as_ref()
            .unwrap(),
        &visible
    ));
    assert!(!state.workflow_run_is_pending());

    let kept = Arc::clone(last);
    state.close_workflow_panel("owner");
    assert!(Arc::ptr_eq(
        &state.workflow.workflow_runs.latest.as_ref().unwrap().0,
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
        assert!(!state.workflow_run_is_pending());
        assert_eq!(state.workflow.workflow_active_step, Some(0));
        assert_eq!(state.workflow.active_workflow_run_panel().unwrap().history_run_id.as_deref(), Some("visible-original"));
        assert!(Arc::ptr_eq(
            state
                .workflow.active_workflow_run_panel()
                .unwrap()
                .result
                .as_ref()
                .unwrap(),
            &visible
        ));
    }
}

#[test]
fn retired_run_keeps_disconnect_busy_until_its_own_worker_settles() {
    for saved in [false, true] {
        let (mut state, visible) = two_panels();
        if !saved {
            state.workflow.workflow_runs.pending.as_mut().unwrap().saved_id = None;
        }
        state.workflow.workflow_operation_notice = Some(WorkflowOperationNotice::Operation("front warning".into()));
        assert!(!state.sql_disconnect_idle());
        state.close_workflow_panel("owner");
        assert!(!state.workflow_panel_is_running("owner"));
        assert!(
            !state.sql_disconnect_idle(),
            "closing retires only the consumer"
        );
        let reply = |generation, saved| {
            let error = String::from("old worker must not replace the current warning");
            if saved {
                AdapterDelivery::NativeWorkflowRun {
                    generation,
                    results: Err(error),
                }
            } else {
                AdapterDelivery::WorkflowRun {
                    generation,
                    results: Err(error),
                }
            }
        };
        state.deliver_host_job(reply(41, saved));
        state.deliver_host_job(reply(42, !saved));
        assert!(
            state.workflow_run_is_pending(),
            "wrong generation or reply kind cannot release the guard"
        );
        state.deliver_host_job(reply(42, saved));
        assert!(state.sql_disconnect_idle());
        assert!(state.latest_workflow_report().is_none());
        assert_eq!(state.workflow.workflow_active_step, Some(0));
        assert_eq!(
            state.workflow.workflow_operation_error(),
            Some("front warning")
        );
        assert!(Arc::ptr_eq(
            state
                .workflow.active_workflow_run_panel()
                .unwrap()
                .result
                .as_ref()
                .unwrap(),
            &visible
        ));
    }
}

#[test]
fn accepted_legacy_summary_remains_a_report_without_inventing_step_data() {
    let (mut state, _) = two_panels();
    let WorkflowPanel::Run(run) = &mut state.workflow.workflow_panels[0] else {
        panic!("the pending fixture is a run tab");
    };
    run.saved_id = None;
    state.workflow.workflow_runs.pending.as_mut().unwrap().saved_id = None;
    state.deliver_host_job(AdapterDelivery::WorkflowRun {
        generation: 42,
        results: Ok(vec![
            WorkflowStepResult { step: "SELECT 1".into(), ok: true, summary: "ok".into() },
            WorkflowStepResult { step: "apply plan".into(), ok: false, summary: "refused".into() },
        ]),
    });
    assert_eq!(state.latest_workflow_summaries()[0].summary, "ok");
    assert_eq!(state.latest_workflow_summaries()[1].summary, "refused");
    let report = state.latest_workflow_report().expect("legacy reply is mounted");
    assert!(!report.success);
    assert_eq!(report.steps.len(), 2);
    assert_eq!(report.steps[0].step_id, "SELECT 1");
    assert_eq!(report.steps[0].status, StepStatus::Success);
    assert_eq!(report.steps[0].error, None);
    assert_eq!(report.steps[1].status, StepStatus::Failed);
    assert_eq!(report.steps[1].error.as_deref(), Some("refused"));
    assert_eq!(report.total_time_ms, 0);
    assert!(report.final_output.is_empty());
    assert!(report.error.is_none());
    for step in &report.steps {
        assert!(step.step_type.is_empty());
        assert!(step.result.is_none());
        assert!(step.connection_name.is_none());
        assert!(step.sql_executed.is_none());
        assert_eq!(step.execution_time_ms, 0);
    }
    assert!(!state.workflow_run_is_pending());
}
