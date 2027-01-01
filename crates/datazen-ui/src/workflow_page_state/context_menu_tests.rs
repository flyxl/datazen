use super::*;
use crate::{sql_editor::SqlEditor, views::page_model::WorkflowEditorMode};

#[test]
fn native_create_keeps_ordered_variables_and_scope_and_never_retries_duplicate_through_legacy_save()
{
    use crate::test_support::{
        ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage,
    };
    use crate::views::workflow_form::WorkflowVariableDraft;
    use datazen_ui_api::native_workflow_edit::{CreateInput, Document, Draft, Error, Variable};
    use std::cell::RefCell;
    const YAML: &str = "variables: [count, grapheme]";
    const BAD_YAML: &str = "variables: [";
    fn expected_variables() -> Vec<Variable> {
        vec![
            Variable {
                name: "count".into(),
                kind: "number".into(),
                description: "  Keep original spacing  ".into(),
                required: true,
            },
            Variable {
                name: "grapheme".into(),
                kind: "string".into(),
                description: "中文说明".into(),
                required: false,
            },
        ]
    }
    #[derive(Default)]
    struct Adapter {
        preview: RefCell<Option<Draft>>,
    }
    datazen_ui_api::default_desktop_ports!(Adapter, except WorkflowPort);

    impl datazen_ui_api::ports::ConnectionPort for Adapter {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(Vec::new())
        }
    }

    impl datazen_ui_api::ports::TablePort for Adapter {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("create cannot read a table")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("create cannot write a table")
        }
    }

    impl datazen_ui_api::ports::WorkflowPort for Adapter {
        fn native_workflow_list(&self) -> Result<Vec<datazen_ui_api::WorkflowListItem>, String> {
            Ok(["peer-a", "peer-b"]
                .into_iter()
                .map(|id| datazen_ui_api::WorkflowListItem {
                    id: id.into(),
                    name: "same".into(),
                    description: String::new(),
                    variables: Vec::new(),
                    scheduled: None,
                })
                .collect())
        }

        fn preview_native_workflow_create(&self, input: CreateInput) -> Result<Document, Error> {
            let draft = match input {
                CreateInput::Visual { id, draft } => {
                    assert_eq!(id, "peer-a");
                    assert_eq!(draft.variables, expected_variables());
                    *self.preview.borrow_mut() = Some(draft.clone());
                    draft
                }
                CreateInput::Yaml(yaml) if yaml == BAD_YAML => return Err(Error::Invalid),
                CreateInput::Yaml(yaml) => {
                    assert_eq!(yaml, YAML);
                    self.preview.borrow().as_ref().unwrap().clone()
                }
            };
            Ok(Document {
                id: "peer-a".into(),
                title: "same".into(),
                revision: String::new(),
                draft: Some(draft),
                editable_variable_metadata: false,
                renamable_variable_rows: vec![],
                removable_variable_rows: vec![],
                can_append_variable: false,
                yaml: YAML.into(),
            })
        }

        fn create_native_workflow(&mut self, input: CreateInput) -> Result<(), Error> {
            let CreateInput::Visual { id, draft } = input else {
                panic!("expected visual")
            };
            assert_eq!(id, "peer-a");
            assert_eq!(draft.connection.as_deref(), Some("default-profile"));
            assert_eq!(draft.steps[0].database.as_deref(), Some("archive"));
            assert_eq!(draft.steps[0].id, "step1");
            assert_eq!(draft.variables, expected_variables());
            assert!(!draft.schedule_enabled && draft.schedule_interval_secs.is_none());
            Err(Error::DuplicateId)
        }

        fn save_workflow(&mut self, _: &str, _: &[String]) -> Result<(), String> {
            panic!("typed failure cannot enter name-based Save")
        }
    }

    impl DesktopAdapter for Adapter {}
    let mut rt = crate::test_support::runtime();
    rt.state.desktop = Box::new(Adapter::default());
    rt.state.select(crate::types::Section::Workflows);
    rt.frame(0.0);
    let click = |rt: &mut rune::Runtime<AppState>, key: &str| {
        let (x, y) = rt.find(key).expect(key);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0);
    };
    let state = &mut rt.state;
    for id in ["peer-a", "peer-b"] {
        assert_eq!(state.saved_workflow_menu_target(id), Ok(Some(id.into())));
    }
    assert_eq!(state.saved_workflow_menu_target("same"), Err(()));
    click(&mut rt, "workflow-create");
    let save = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("workflow-yaml-save"))
        .expect("the mounted action bar owns Save");
    assert!(!save.focusable);
    click(&mut rt, "workflow-yaml-save");
    assert!(rt.state.active_workflow_edit().is_some());
    assert_eq!(
        rt.state.saved_edit_feedback,
        None,
        "disabled Save must not hit the writer"
    );
    let state = &mut rt.state;
    state.workflow_draft_mut().id = TextEdit::new("peer-a");
    state.workflow_draft_mut().name = TextEdit::new("same");
    state.workflow_draft_mut().connection = Some("default-profile".into());
    state.workflow_draft_mut().steps[0].sql = TextEdit::new("SELECT 1");
    state.workflow_draft_mut().steps[0].database = Some("archive".into());
    state.workflow_draft_mut().variables = expected_variables()
        .into_iter()
        .map(|variable| WorkflowVariableDraft {
            name: TextEdit::new(variable.name),
            var_type: variable.kind,
            description: TextEdit::new(variable.description),
            required: variable.required,
        })
        .collect();

    state.set_workflow_editor_mode(WorkflowEditorMode::Yaml);
    assert_eq!(
        state.active_workflow_edit().unwrap().document.mode,
        WorkflowEditorMode::Yaml,
    );
    assert_eq!(state.workflow_yaml().unwrap().doc(), YAML);
    *state.workflow_yaml_mut().unwrap() = SqlEditor::from_doc(BAD_YAML);
    state.set_workflow_editor_mode(WorkflowEditorMode::Visual);
    assert_eq!(
        state.active_workflow_edit().unwrap().document.mode,
        WorkflowEditorMode::Yaml,
    );
    assert_eq!(state.workflow_yaml().unwrap().doc(), BAD_YAML);
    assert_eq!(state.saved_edit_feedback, Some(Err(Error::Invalid)));

    *state.workflow_yaml_mut().unwrap() = SqlEditor::from_doc(YAML);
    state.set_workflow_editor_mode(WorkflowEditorMode::Visual);
    assert_eq!(
        state.active_workflow_edit().unwrap().document.mode,
        WorkflowEditorMode::Visual,
    );
    assert_eq!(state.saved_edit_feedback, None);
    rt.settle_all();
    rt.frame(0.0);
    click(&mut rt, "workflow-yaml-save");
    assert!(rt.state.active_workflow_edit().is_some_and(|edit| edit.is_native_create()));
    assert_eq!(rt.state.saved_edit_feedback, Some(Err(Error::DuplicateId)));
    assert_eq!(rt.state.workflow_draft().id.text, "peer-a");
    let message = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("workflow-feedback"))
        .expect("the host error is visible");
    assert_eq!(
        message.text.as_deref(),
        Some(crate::i18n::t("workflows.nativeCreate.duplicateId"))
    );
}

#[test]
fn stale_close_and_delete_cannot_consume_the_reopened_saved_row_popup() {
    let mut state = AppState::default();
    state.active = crate::types::Section::Workflows;
    state.workflow_side_tab = WorkflowSideTab::Workflows;
    // A previously rendered same-row request and its successor carry the
    // same saved identity, but distinct opening leases.
    let request = || WorkflowContextMenuRequest {
        workflow_id: "Same row".into(),
        saved_id: Some("saved-id".into()),
        point: (10.0, 20.0),
        lease: std::rc::Rc::new(()),
    };
    let first = request();
    let first_lease = first.lease.clone();
    state.workflow_context_menu = Some(first);
    let second = request();
    let second_lease = second.lease.clone();
    state.workflow_context_menu = Some(second);

    state.dismiss_workflow_context_menu(&first_lease);
    state.choose_workflow_context_action(
        "Same row",
        &first_lease,
        WorkflowRowMenuAction::Delete,
        &mut Tx::default(),
    );
    assert!(state.owns_workflow_context_menu(&second_lease));
    assert!(state.workflow_confirm_request.is_none());

    state.dismiss_workflow_context_menu(&second_lease);
    assert!(state.workflow_context_menu.is_none());
}
