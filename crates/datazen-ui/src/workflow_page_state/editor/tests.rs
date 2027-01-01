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

fn saved_review(draft: Option<Draft>) -> Document {
    Document {
        id: "sales-review".into(),
        title: "Sales Review".into(),
        revision: "observed revision 7".into(),
        draft,
        editable_variable_metadata: true,
        renamable_variable_rows: vec![0],
        removable_variable_rows: vec![1],
        can_append_variable: true,
        yaml: "id: sales-review\nname: 'Sales Review'\n# unedited YAML stays exact\n".into(),
    }
}

#[test]
fn saved_workflow_moves_payload_and_keeps_only_original_edit_rules() {
    use datazen_ui_api::native_workflow_edit::{Step, StepKind};
    use serde_json::json;
    let mut command = Step::query("command", "");
    command.kind = StepKind::Command;
    command.command = Some("query".into());
    command.input.insert(
        "nested".into(),
        json!({"rows": [{"note": "hold the existing allocation"}]}),
    );
    let reviewed = saved_review(Some(Draft {
        name: "Report of the week".into(),
        description: " description remains exact ".into(),
        connection: Some("fixture".into()),
        database: Some("main".into()),
        steps: vec![Step::query("lookup", "SELECT 17 AS reviewed"), command],
        variables: vec![
            Variable {
                name: "month".into(),
                kind: "number".into(),
                description: "Exact variable description".into(),
                required: true,
            },
            Variable {
                name: "category".into(),
                kind: "string".into(),
                description: "Optional text".into(),
                required: false,
            },
        ],
        schedule_enabled: true,
        schedule_interval_secs: Some(7200),
    }));
    let yaml_ptr = reviewed.yaml.as_ptr();
    let original = reviewed.draft.as_ref().unwrap();
    let name_ptr = original.name.as_ptr();
    let sql_ptr = original.steps[0].sql.as_ptr();
    let var_ptr = original.variables[0].description.as_ptr();
    let cell_ptr = original.steps[1].input["nested"]["rows"][0]["note"]
        .as_str()
        .unwrap()
        .as_ptr();
    let (origin, mut document) = open_saved_document(reviewed);
    assert_eq!(origin.id, "sales-review");
    assert_eq!(origin.revision, "observed revision 7");
    assert_eq!(document.mode, WorkflowEditorMode::Visual);
    assert_eq!(document.yaml.doc().as_ptr(), yaml_ptr);
    assert_eq!(document.draft.name.text.as_ptr(), name_ptr);
    assert_eq!(document.draft.steps[0].sql.text.as_ptr(), sql_ptr);
    assert_eq!(
        document.draft.variables[0].description.text.as_ptr(),
        var_ptr
    );
    assert_eq!(
        document.draft.steps[1].input["nested"]["rows"][0]["note"]
            .as_str()
            .unwrap()
            .as_ptr(),
        cell_ptr
    );
    let rules = origin.rules.as_ref().unwrap();
    assert_eq!(rules.step_ids.as_ref(), ["lookup", "command"]);
    assert_eq!(rules.variable_count, 2);
    assert_eq!(rules.renamable_variables, [0]);
    assert_eq!(rules.removable_variables, [1]);
    assert!(rules.can_edit_variable_metadata && rules.can_append_variable);
    let Ok(Input::Visual(saved)) = document.saved_input(&origin) else {
        panic!("the original valid settings retain visual Save authority");
    };
    assert_eq!(saved.name, "Report of the week");
    assert_eq!(saved.database.as_deref(), Some("main"));
    assert_eq!(saved.steps[0].sql, "SELECT 17 AS reviewed");
    assert_eq!(
        saved.steps[1].input["nested"]["rows"][0]["note"],
        "hold the existing allocation"
    );
    assert!(saved.schedule_enabled);
    assert_eq!(saved.schedule_interval_secs, Some(7200));
    document.draft.id = TextEdit::new("foreign-target");
    assert!(matches!(
        document.saved_input(&origin),
        Err(Error::Unsupported)
    ));
    document.draft.id = TextEdit::new("sales-review");
    document.draft.schedule_interval = TextEdit::new("3600");
    assert!(matches!(
        document.saved_input(&origin),
        Err(Error::Unsupported)
    ));
    document.mode = WorkflowEditorMode::Yaml;
    assert!(
        matches!(document.saved_input(&origin), Ok(Input::Yaml(yaml)) if yaml == document.yaml.doc())
    );
}

#[test]
fn display_only_saved_review_has_one_yaml_buffer_and_no_save_authority() {
    let reviewed = saved_review(None);
    let yaml_ptr = reviewed.yaml.as_ptr();
    let (origin, document) = open_saved_document(reviewed);
    assert!(origin.rules.is_none());
    assert_eq!(document.mode, WorkflowEditorMode::Yaml);
    assert_eq!(document.yaml.doc().as_ptr(), yaml_ptr);
    assert!(document
        .yaml
        .doc()
        .ends_with("# unedited YAML stays exact\n"));
    assert_eq!(document.draft.name.text, "Sales Review");
    assert!(matches!(
        document.saved_input(&origin),
        Err(Error::Unsupported)
    ));
    let mut state = AppState::default();
    state.select(Section::Workflows);
    state.mount_workflow_edit(WorkflowEditTarget::Saved(origin), document);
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
    assert!(rt.find("workflow-edit-read-only-notice").is_some());
    let nodes = rt.elements();
    let yaml = nodes
        .iter()
        .find(|node| node.key.as_deref() == Some("workflow-read-only-yaml"))
        .unwrap();
    assert_eq!(
        yaml.text.as_deref(),
        rt.state.workflow_yaml().map(SqlEditor::doc)
    );
    let save = nodes
        .iter()
        .find(|node| node.key.as_deref() == Some("workflow-yaml-save"))
        .unwrap();
    assert!(!save.focusable);
    assert!(rt.state.workflow_yaml_mut().is_none());
    assert!(rt.state.focused_workflow_yaml_mut().is_none());
    rt.state
        .set_workflow_editor_mode(WorkflowEditorMode::Visual);
    assert_eq!(
        rt.state.active_workflow_edit().unwrap().document.mode,
        WorkflowEditorMode::Yaml
    );
    assert_eq!(rt.state.workflow_yaml().unwrap().doc().as_ptr(), yaml_ptr);
}
