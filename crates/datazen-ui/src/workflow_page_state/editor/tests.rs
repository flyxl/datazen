use super::*;
use crate::views::workflow_form::WorkflowQueryStepOwner;

#[test]
fn boxed_workflow_documents_keep_their_owner_and_undo_without_touching_compact_form() {
    let mut state = AppState::default();
    let slots = state.workflow_form_slots();
    (slots.draft_mut)(&mut state).name = TextEdit::new("compact only");
    assert!(state.workflow_yaml().is_none());
    state.select(Section::Workflows);
    state.open_workflow_edit_panel(Some("alpha"));
    let alpha = state.workflow_active_panel.clone().unwrap();
    state.workflow_draft_mut().name = TextEdit::new("alpha draft");
    let stale_step = WorkflowQueryStepOwner::capture(state.workflow_draft(), 0).unwrap();
    state.set_workflow_editor_mode(WorkflowEditorMode::Yaml);
    let alpha_address = std::ptr::from_ref(&*state.active_workflow_edit().unwrap().document);
    let yaml = state.focused_workflow_yaml_mut().unwrap();
    let alpha_before = yaml.doc().to_owned();
    yaml.focus();
    yaml.insert("# α draft\n");
    let alpha_edited = yaml.doc().to_owned();
    assert_ne!(alpha_edited, alpha_before);
    yaml.preedit("候选");

    // Inserting enough panels reallocates the panel Vec but not an owned document.
    for n in 0..8 {
        state.open_workflow_edit_panel(Some(&format!("other-{n}")));
        assert!(
            state.focused_workflow_yaml_mut().is_none(),
            "other tab starts Visual"
        );
    }
    let other = state.workflow_active_panel.clone().unwrap();
    state.workflow_draft_mut().name = TextEdit::new("other draft");
    state.set_workflow_editor_mode(WorkflowEditorMode::Yaml);
    let other_yaml = state.focused_workflow_yaml_mut().unwrap();
    assert!(other_yaml.composition().is_none());
    let other_before = other_yaml.doc().to_owned();
    other_yaml.insert("# β draft\n");
    let other_edited = other_yaml.doc().to_owned();
    assert_ne!(other_edited, other_before);

    // Reopening the same workflow selects its existing document, not a second owner.
    state.open_workflow_edit_panel(Some("alpha"));
    assert_eq!(state.workflow_active_panel.as_deref(), Some(alpha.as_str()));
    assert_eq!(state.workflow_panels.len(), 9);
    assert_eq!(
        std::ptr::from_ref(&*state.active_workflow_edit().unwrap().document),
        alpha_address
    );
    assert_eq!((slots.draft)(&state).name.text, "alpha draft");
    assert!(!stale_step.owns(state.workflow_draft()));
    let yaml = state.focused_workflow_yaml_mut().unwrap();
    assert!(yaml.focused());
    assert_eq!(yaml.doc(), alpha_edited);
    assert_eq!(yaml.composition(), Some("候选"));
    yaml.preedit("");
    assert!(yaml.undo());
    assert_eq!(yaml.doc(), alpha_before);

    state.select_workflow_panel(&other);
    assert_eq!(
        state.focused_workflow_yaml_mut().unwrap().doc(),
        other_edited
    );
    state.close_workflow_panel(&alpha);
    assert_eq!(state.workflow_active_panel.as_deref(), Some(other.as_str()));
    assert_eq!(state.workflow_yaml().unwrap().doc(), other_edited);
    assert_eq!((slots.draft)(&state).name.text, "other draft");
    let panels: Vec<_> = state
        .workflow_panels
        .iter()
        .map(|panel| panel.id().to_owned())
        .collect();
    for id in panels {
        state.close_workflow_panel(&id);
    }
    assert!(state.workflow_yaml().is_none());
    assert!(state.focused_workflow_yaml_mut().is_none());
    assert_eq!((slots.draft)(&state).name.text, "compact only");
}
