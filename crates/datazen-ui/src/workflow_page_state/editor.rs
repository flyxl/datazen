//! Workflow edit-tab lifecycle and the host's saved/create document contract.

use crate::i18n::t;
use crate::sql_editor::SqlEditor;
use crate::state_def::AppState;
use crate::types::Section;
use crate::views::page_model::{
    parse_lite_workflow_yaml, workflow_definition_to_draft, workflow_draft_to_steps,
    WorkflowEditPanel, WorkflowEditorDocument, WorkflowEditorMode, WorkflowPanel, WorkflowSideTab,
};
use crate::views::workflow_form::{WorkflowDraft, WorkflowVariableDraft};
use crate::views::workflow_yaml;
use datazen_ui_api::native_workflow_edit::{CreateInput, Document, Draft, Error, Input, Variable};
use rune::TextEdit;

fn saved_edit_draft(document: &Document) -> WorkflowDraft {
    let mut draft = WorkflowDraft::empty();
    draft.id = TextEdit::new(document.id.clone());
    draft.name = TextEdit::new(document.title.clone());
    let Some(saved) = &document.draft else {
        return draft;
    };
    draft.name = TextEdit::new(saved.name.clone());
    draft.description = TextEdit::new(saved.description.clone());
    draft.connection = saved.connection.clone();
    draft.database = saved.database.clone();
    draft.create_database_text = TextEdit::new(saved.database.clone().unwrap_or_default());
    draft.steps = saved
        .steps
        .iter()
        .map(crate::views::native_edit_step::from_saved)
        .collect();
    draft.variables = saved
        .variables
        .iter()
        .map(|variable| WorkflowVariableDraft {
            name: TextEdit::new(variable.name.clone()),
            var_type: variable.kind.clone(),
            description: TextEdit::new(variable.description.clone()),
            required: variable.required,
        })
        .collect();
    draft.schedule_enabled = saved.schedule_enabled;
    if let Some(interval) = saved.schedule_interval_secs {
        draft.schedule_interval = TextEdit::new(interval.to_string());
    }
    draft
}

fn native_draft(
    draft: &WorkflowDraft,
    name: String,
    schedule_enabled: bool,
    schedule_interval_secs: Option<u64>,
) -> Draft {
    Draft {
        name,
        description: draft.description.text.clone(),
        connection: draft.connection.clone(),
        database: draft.database.clone(),
        variables: draft
            .variables
            .iter()
            .map(|variable| Variable {
                name: variable.name.text.clone(),
                kind: variable.var_type.clone(),
                description: variable.description.text.clone(),
                required: variable.required,
            })
            .collect(),
        schedule_enabled,
        schedule_interval_secs,
        steps: draft
            .steps
            .iter()
            .map(crate::views::native_edit_step::into_saved)
            .collect(),
    }
}

impl WorkflowEditorDocument {
    fn saved_input(&self, origin: &Document) -> Result<Input, Error> {
        let opened = origin.draft.as_ref().ok_or(Error::Unsupported)?;
        if self.mode == WorkflowEditorMode::Yaml {
            return Ok(Input::Yaml(self.yaml.doc().to_owned()));
        }
        let draft = &self.draft;
        if draft.id.text != origin.id
            || draft.schedule_enabled != opened.schedule_enabled
            || draft.schedule_interval.text
                != opened.schedule_interval_secs.unwrap_or(3600).to_string()
        {
            return Err(Error::Unsupported);
        }
        Ok(Input::Visual(native_draft(
            draft,
            draft.name_trimmed().to_owned(),
            opened.schedule_enabled,
            opened.schedule_interval_secs,
        )))
    }

    fn create_input(&self) -> Result<CreateInput, Error> {
        if self.mode == WorkflowEditorMode::Yaml {
            return Ok(CreateInput::Yaml(self.yaml.doc().to_owned()));
        }
        if self.draft.schedule_enabled {
            return Err(Error::Unsupported);
        }
        Ok(CreateInput::Visual {
            id: self.draft.id.text.clone(),
            draft: native_draft(&self.draft, self.draft.name.text.clone(), false, None),
        })
    }
}

fn active_edit_mut<'a>(
    panels: &'a mut [WorkflowPanel],
    active: Option<&str>,
) -> Option<&'a mut WorkflowEditPanel> {
    let id = active?;
    panels.iter_mut().find_map(|panel| match panel {
        WorkflowPanel::Edit(edit) if edit.id == id => Some(edit),
        _ => None,
    })
}

impl AppState {
    pub(super) fn active_workflow_edit(&self) -> Option<&WorkflowEditPanel> {
        match self.active_workflow_panel()? {
            WorkflowPanel::Edit(edit) => Some(edit),
            _ => None,
        }
    }

    fn active_workflow_edit_mut(&mut self) -> Option<&mut WorkflowEditPanel> {
        active_edit_mut(
            &mut self.workflow_panels,
            self.workflow_active_panel.as_deref(),
        )
    }

    /// The form's infallible read slot; a standalone form has no tab.
    pub fn workflow_draft(&self) -> &WorkflowDraft {
        self.active_workflow_edit()
            .map_or(&self.compact_workflow_draft, |edit| &edit.document.draft)
    }

    /// The form's write slot follows the same owner as its read slot.
    pub fn workflow_draft_mut(&mut self) -> &mut WorkflowDraft {
        active_edit_mut(
            &mut self.workflow_panels,
            self.workflow_active_panel.as_deref(),
        )
        .map_or(&mut self.compact_workflow_draft, |edit| {
            &mut edit.document.draft
        })
    }

    /// There is no YAML document outside an edit tab.
    pub fn workflow_yaml(&self) -> Option<&SqlEditor> {
        self.active_workflow_edit().map(|edit| &edit.document.yaml)
    }

    pub fn workflow_yaml_mut(&mut self) -> Option<&mut SqlEditor> {
        self.active_workflow_edit_mut()
            .map(|edit| &mut edit.document.yaml)
    }

    pub(crate) fn retire_workflow_editor_mount(&mut self) {
        if let Some(edit) = self.active_workflow_edit_mut() {
            edit.document.draft.retire_visual_mount();
        }
    }

    /// Window-level input fallback belongs only to a visible, editable YAML tab.
    pub(crate) fn focused_workflow_yaml_mut(&mut self) -> Option<&mut SqlEditor> {
        if self.active != Section::Workflows {
            return None;
        }
        let edit = self.active_workflow_edit_mut()?;
        (edit.document.mode == WorkflowEditorMode::Yaml
            && edit
                .native_edit
                .as_ref()
                .is_none_or(|doc| doc.draft.is_some()))
        .then_some(&mut edit.document.yaml)
    }

    fn set_saved_edit_feedback(&mut self, status: Option<Result<(), Error>>) {
        self.workflow_feedback.clear();
        self.saved_edit_feedback = status;
    }

    /// React's `handleEdit` press — the registry lookup (`workflowGet`) then
    /// `openEditPanel(editingId, workflowDefinitionToDraft(workflow))`. The
    /// lookup's miss is React's catch branch (the feedback line).
    pub fn edit_workflow_from_list(&mut self, workflow_id: &str) {
        let Some(flow) = self
            .host_workflows()
            .into_iter()
            .find(|flow| flow.name == workflow_id)
        else {
            self.workflow_feedback = format!("workflow not found: {workflow_id}");
            return;
        };
        let draft = workflow_definition_to_draft(&flow);
        self.open_workflow_edit_panel_with(Some(workflow_id), draft);
    }

    /// The list's saved ID, not its display title, owns this edit.
    pub(crate) fn edit_saved_workflow_from_list(&mut self, saved_id: &str) {
        if self.active != Section::Workflows
            || self.workflow_side_tab != WorkflowSideTab::Workflows
            || self
                .workflow_list
                .iter()
                .filter(|row| row.saved_id.as_deref() == Some(saved_id))
                .count()
                != 1
        {
            return;
        }
        if let Some(existing) = self.workflow_panels.iter().find(|panel| {
            matches!(panel, WorkflowPanel::Edit(edit) if
                edit.native_edit.as_ref().is_some_and(|origin| origin.id == saved_id))
        }) {
            self.activate_workflow_panel(Some(existing.id().to_owned()));
            return;
        }
        let original = match self.desktop.open_native_workflow_edit(saved_id) {
            Ok(document) if document.id == saved_id => document,
            Ok(_) => {
                self.set_saved_edit_feedback(Some(Err(Error::Changed)));
                return;
            }
            Err(error) => {
                self.set_saved_edit_feedback(Some(Err(error)));
                return;
            }
        };
        let document = Box::new(WorkflowEditorDocument {
            draft: saved_edit_draft(&original),
            yaml: SqlEditor::from_doc(original.yaml.clone()),
            mode: if original.draft.is_some() {
                WorkflowEditorMode::Visual
            } else {
                WorkflowEditorMode::Yaml
            },
        });
        let id = self.next_workflow_panel_id("edit");
        self.workflow_panels
            .push(WorkflowPanel::Edit(WorkflowEditPanel {
                id: id.clone(),
                editing_id: Some(saved_id.to_owned()),
                native_create: false,
                native_edit: Some(original),
                document,
            }));
        self.activate_workflow_panel(Some(id));
        self.set_saved_edit_feedback(None);
    }

    /// React's `handleCreate` press — the create flow over `emptyDraft()`.
    pub fn open_workflow_edit_panel(&mut self, editing_id: Option<&str>) {
        self.open_workflow_edit_panel_with(editing_id, WorkflowDraft::empty());
    }

    /// React's `openEditPanel`: reactivate that exact draft or create a new one.
    fn open_workflow_edit_panel_with(&mut self, editing_id: Option<&str>, draft: WorkflowDraft) {
        if let Some(existing) = self.workflow_panels.iter().find(|panel| {
            matches!(panel, WorkflowPanel::Edit(edit) if edit.editing_id.as_deref() == editing_id)
        }) {
            self.activate_workflow_panel(Some(existing.id().to_owned()));
            return;
        }
        // A live host's list can fail (e.g. corrupt storage). Only the explicit
        // not-implemented adapter can select the legacy create route.
        let native_create = editing_id.is_none()
            && !matches!(self.desktop.native_workflow_list(),
            Err(ref error) if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED);
        let yaml = if native_create {
            self.set_saved_edit_feedback(None);
            SqlEditor::new()
        } else {
            let steps = if editing_id.is_some() {
                workflow_draft_to_steps(&draft)
            } else {
                vec!["SELECT 1".to_owned()]
            };
            SqlEditor::from_doc(workflow_yaml(&draft.name.text, &steps))
        };
        let id = self.next_workflow_panel_id("edit");
        self.workflow_panels
            .push(WorkflowPanel::Edit(WorkflowEditPanel {
                id: id.clone(),
                editing_id: editing_id.map(str::to_owned),
                native_create,
                native_edit: None,
                document: Box::new(WorkflowEditorDocument {
                    draft,
                    yaml,
                    mode: WorkflowEditorMode::Visual,
                }),
            }));
        self.activate_workflow_panel(Some(id));
    }

    /// Preview the conversion in the owning editor; a rejected preview keeps
    /// its mode, document, and any unsaved fields.
    pub fn set_workflow_editor_mode(&mut self, mode: WorkflowEditorMode) {
        let Some(edit) = self.active_workflow_edit() else {
            return;
        };
        let document = &edit.document;
        if document.mode == mode {
            return;
        }
        let preview = if edit.native_create {
            Some(
                document
                    .create_input()
                    .and_then(|input| self.desktop.preview_native_workflow_create(input)),
            )
        } else {
            edit.native_edit.as_ref().map(|origin| {
                document.saved_input(origin).and_then(|input| {
                    self.desktop
                        .preview_native_workflow_edit(&origin.id, &origin.revision, input)
                })
            })
        };
        let Some(edit) = self.active_workflow_edit_mut() else {
            return;
        };
        let document = &mut edit.document;
        if let Some(result) = preview {
            match result {
                Ok(next) => {
                    document.draft.retire_visual_mount();
                    match mode {
                        WorkflowEditorMode::Yaml => document.yaml = SqlEditor::from_doc(next.yaml),
                        WorkflowEditorMode::Visual => document.draft = saved_edit_draft(&next),
                    }
                    document.mode = mode;
                    self.set_saved_edit_feedback(None);
                    self.reset_workflow_form_caches();
                }
                Err(error) => self.set_saved_edit_feedback(Some(Err(error))),
            }
            return;
        }
        match mode {
            WorkflowEditorMode::Yaml => {
                document.draft.retire_visual_mount();
                let steps = workflow_draft_to_steps(&document.draft);
                document.yaml =
                    SqlEditor::from_doc(workflow_yaml(&document.draft.name.text, &steps));
                document.mode = mode;
            }
            WorkflowEditorMode::Visual => {
                if let Some((name, steps)) = parse_lite_workflow_yaml(document.yaml.doc()) {
                    document.draft =
                        workflow_definition_to_draft(&datazen_ui_api::Workflow { name, steps });
                    document.mode = mode;
                    self.reset_workflow_form_caches();
                } else {
                    self.workflow_operation_error = Some(t("workflows.editor.parseError").replace(
                        "{error}",
                        "the document is not the lite yaml writer's shape (T646's \
                         parseWorkflowYaml lands the full grammar)",
                    ));
                }
            }
        }
    }

    /// Save only the active edit owner.
    pub fn save_workflow_edit_panel(&mut self) {
        let Some(edit) = self.active_workflow_edit() else {
            return;
        };
        let document = &edit.document;
        if edit.native_create {
            let input = document.create_input();
            let result = input.and_then(|input| self.desktop.create_native_workflow(input));
            self.finish_typed_workflow_save(result);
            return;
        }
        if let Some(origin) = &edit.native_edit {
            let (id, revision, input) = (
                origin.id.clone(),
                origin.revision.clone(),
                document.saved_input(origin),
            );
            let result = input.and_then(|input| {
                self.desktop
                    .save_native_workflow_edit(&id, &revision, input)
            });
            self.finish_typed_workflow_save(result);
            return;
        }
        let (name, steps) = if document.mode == WorkflowEditorMode::Visual {
            (
                document.draft.name_trimmed().to_owned(),
                workflow_draft_to_steps(&document.draft),
            )
        } else if let Some(parsed) = parse_lite_workflow_yaml(document.yaml.doc()) {
            parsed
        } else {
            self.workflow_feedback = t("workflows.editor.parseError").replace(
                "{error}",
                "the document is not the lite yaml writer's shape",
            );
            return;
        };
        match self.save_workflow_through_host(&name, &steps) {
            Ok(()) => {
                self.close_edit_panel();
                self.workflow_feedback = t("workflows.saved").to_owned();
                self.fetch_workflow_list();
            }
            Err(error) if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED => {
                self.set_saved_edit_feedback(Some(Err(Error::Unavailable)));
            }
            Err(error) => self.workflow_feedback = error,
        }
    }

    fn finish_typed_workflow_save(&mut self, result: Result<(), Error>) {
        match result {
            Ok(()) => {
                self.close_edit_panel();
                self.set_saved_edit_feedback(Some(Ok(())));
                self.fetch_workflow_list();
            }
            Err(error) => self.set_saved_edit_feedback(Some(Err(error))),
        }
    }

    /// React's shared action bar's Cancel (`onCancel` → `closePanel`).
    pub fn close_edit_panel(&mut self) {
        if let Some(id) = self.active_workflow_edit().map(|edit| edit.id.clone()) {
            self.close_workflow_panel(&id);
        }
    }
}

#[cfg(test)]
mod tests;
