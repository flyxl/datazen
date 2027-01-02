use crate::state_def::AppState;
use crate::types::Section;
use crate::views::workflow_form::WorkflowQueryStepOwner;

#[test]
fn visual_step_ownership_is_not_restored_on_panel_or_rail_return() {
    let mut state = AppState::default();
    state.select(Section::Workflows);
    state.open_workflow_edit_panel(None);
    let original = state.workflow.workflow_active_panel.clone().unwrap();
    let first = WorkflowQueryStepOwner::capture(state.workflow_draft(), 0).unwrap();
    state.open_workflow_edit_panel(Some("other"));
    assert!(!first.owns(state.workflow_draft()));
    state.close_edit_panel();
    assert_eq!(
        state.workflow.workflow_active_panel.as_deref(),
        Some(original.as_str())
    );
    assert!(!first.owns(state.workflow_draft()));

    let rail = WorkflowQueryStepOwner::capture(state.workflow_draft(), 0).unwrap();
    state.select(Section::Connections);
    state.select(Section::Workflows);
    assert!(!rail.owns(state.workflow_draft()));

    let settings = WorkflowQueryStepOwner::capture(state.workflow_draft(), 0).unwrap();
    state.open_settings(None);
    state.leave_settings();
    assert_eq!(state.active, Section::Workflows);
    assert!(!settings.owns(state.workflow_draft()));

    let canceled = WorkflowQueryStepOwner::capture(state.workflow_draft(), 0).unwrap();
    state.close_edit_panel();
    state.open_workflow_edit_panel(None);
    assert!(!canceled.owns(state.workflow_draft()));
}
