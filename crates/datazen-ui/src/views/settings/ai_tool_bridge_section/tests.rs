use super::*;

#[test]
fn tool_write_clears_the_error_without_rebuilding_the_workflow_catalog() {
    let mut state = AiToolBridgeSectionState::new();
    state.note_workflow_rows(Some(vec![BridgeWorkflowVm {
        id: "fixture-workflow".into(),
        name: "Fixture".into(),
        description: "Preserve this existing catalog".into(),
    }]));
    let original = state.workflows().as_ptr();
    let description = state.workflows()[0].description.as_ptr();
    state.note_workflow_error("previous error".into());
    state.clear_workflow_error();
    assert_eq!(state.workflows().as_ptr(), original);
    assert_eq!(state.workflows()[0].description.as_ptr(), description);
    assert!(state.workflow_error().is_none());
}
