use super::*;
use crate::types::Section;

#[test]
fn retained_workflow_row_cannot_open_after_inventory_or_surface_changes() {
    let mut state = AppState::default();
    state.select(Section::Workflows);
    let previous = Rc::clone(&state.workflow.workflow_list);
    let stale = Rc::downgrade(&previous);
    state.fetch_workflow_list();
    assert_eq!(
        previous, state.workflow.workflow_list,
        "same display data is still a new read owner"
    );
    state.select_rendered_workflow_row(&stale, 0);
    assert!(state.workflow.workflow_panels.is_empty());
    drop(previous);
    assert!(stale.upgrade().is_none());

    let mounted = Rc::downgrade(&state.workflow.workflow_list);
    state.set_workflow_side_tab(WorkflowSideTab::History);
    state.select_rendered_workflow_row(&mounted, 0);
    assert!(state.workflow.workflow_panels.is_empty());
    state.set_workflow_side_tab(WorkflowSideTab::Workflows);
    state.active = Section::Settings;
    state.select_rendered_workflow_row(&mounted, 0);
    assert!(state.workflow.workflow_panels.is_empty());

    state.active = Section::Workflows;
    let saved_row = |id: &str, limit: u32| {
        WorkflowListItem::from_native(datazen_ui_api::WorkflowListItem {
            id: id.into(),
            name: "Same workflow title".into(),
            description: "Show the saved input default".into(),
            variables: vec![datazen_ui_api::WorkflowVariable {
                name: "limit".into(),
                r#type: "number".into(),
                description: "Result limit".into(),
                required: Some(true),
                default: Some(serde_json::json!(limit)),
            }],
            scheduled: Some(false),
        })
    };
    state.workflow.workflow_list = [saved_row("other-row", 99), saved_row("saved-row", 7)].into();
    let mounted = Rc::downgrade(&state.workflow.workflow_list);
    state.select_rendered_workflow_row(&mounted, 2);
    assert!(state.workflow.workflow_panels.is_empty());

    let weak = mounted.weak_count();
    let mut rt = rune::Runtime::new(
        state,
        crate::view,
        (960.0, 720.0),
        rune::Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    assert!(
        mounted.weak_count() > weak,
        "mounted callbacks use this inventory"
    );
    assert_eq!(
        mounted.strong_count(),
        1,
        "paint cannot extend its lifetime"
    );
    let (x, y) = rt
        .find("saved-workflow-73617665642d726f77")
        .expect("live saved inventory row");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0);
    let run = rt
        .state
        .workflow.active_workflow_run_panel()
        .expect("live row opens its run panel");
    assert_eq!(run.workflow_id, rt.state.workflow.workflow_list[1].id);
    assert_eq!(run.workflow_name, rt.state.workflow.workflow_list[1].name);
    assert_eq!(run.saved_id.as_deref(), Some("saved-row"));
    assert_eq!(run.variables.len(), 1);
    assert_eq!(run.variables[0].0.name, "limit");
    assert_eq!(run.variables[0].1.text, "7");
}
