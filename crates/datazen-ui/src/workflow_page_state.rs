//! AppState method implementations for the workflow page port (T145) —
//! `packages/frontend/src/windows/workflow/WorkflowPage.tsx`'s state halves:
//! the panels, the run flow, the edit flow (visual/yaml), the confirm asks and
//! the seams the module docs in `views/workflow/workflow_page.rs` name. The
//! lite inline editor's state half it replaces lived in
//! `schema_workflows_state.rs` (`workflow_editing` and its three methods).
//!
//! The view halves read these through `AppState` directly; the React → Rune
//! state mapping is the table in `workflow_page.rs`'s module docs.

use crate::i18n::t;
use crate::sql_editor::SqlEditor;
use crate::state_def::AppState;
use crate::views::page_model::{
    first_shown_index, parse_lite_workflow_yaml, workflow_definition_to_draft,
    workflow_draft_to_steps, HistorySurface, WorkflowConfirmKind, WorkflowConfirmRequest,
    WorkflowContextMenuRequest, WorkflowEditPanel, WorkflowEditorMode, WorkflowHistoryPanel,
    WorkflowListItem, WorkflowPanel, WorkflowRowMenuAction, WorkflowRunPanel, WorkflowSideTab,
    WorkflowStepOrder,
};
use crate::views::workflow_yaml;
use crate::views::HistoryListItem;
use crate::views::WorkflowConnectionOption;

use datazen_ui_api::{AdapterJob, WorkspaceApi};
use rune::el::PointerPress;
use rune::{TextEdit, Tx};

pub(crate) struct WorkflowEditSnapshot {
    pub(crate) draft: crate::views::workflow_form::WorkflowDraft,
    yaml: SqlEditor,
    mode: WorkflowEditorMode,
}

fn saved_edit_draft(
    document: &datazen_ui_api::native_workflow_edit::Document,
) -> crate::views::workflow_form::WorkflowDraft {
    use crate::views::workflow_form::{WorkflowDraft, WorkflowVariableDraft};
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

impl AppState {
    // Replace whichever feedback was visible. Legacy operations continue to
    // populate their original text slot; native Edit never localizes in a callback.
    fn set_saved_edit_feedback(
        &mut self,
        status: Option<Result<(), datazen_ui_api::native_workflow_edit::Error>>,
    ) {
        self.workflow_feedback.clear();
        self.saved_edit_feedback = status;
    }

    /// Keep each open editor's draft, YAML document and mode. The form
    /// controls still bind to the single mounted editor, not to a hidden tab.
    fn activate_workflow_panel(&mut self, next: Option<String>) {
        if self.workflow_active_panel == next {
            return;
        }
        self.retire_workflow_csv_picker();
        self.workflow_draft.retire_visual_mount();
        self.workflow_chart_axis_open.clear();
        // React keeps the result detail's local chart state only while its
        // StepDetailView is mounted. Switching directly to another result
        // can reuse that view; a pane without retained steps cannot.
        let had_detail = self
            .active_workflow_panel()
            .and_then(WorkflowPanel::execution_result)
            .zip(self.workflow_active_step)
            .is_some_and(|(result, index)| result.steps.get(index).is_some());
        let next_can_show_detail = next
            .as_deref()
            .and_then(|id| self.workflow_panels.iter().find(|panel| panel.id() == id))
            .and_then(WorkflowPanel::execution_result)
            .is_some_and(|result| !result.steps.is_empty());
        if had_detail && !next_can_show_detail {
            self.workflow_step_chart.clear();
            self.workflow_chart_configs.clear();
            self.workflow_chart_expanded.clear();
            self.workflow_chart_split.clear();
            self.workflow_chart_export_open.clear();
            self.workflow_chart_axes_collapsed = false;
            *self.workflow_chart_renderers.get_mut() = None;
        }
        let old = self.workflow_active_panel.take();
        if let Some(id) = old.filter(|id| {
            self.workflow_panels
                .iter()
                .any(|panel| matches!(panel, WorkflowPanel::Edit(edit) if edit.id == *id))
        }) {
            let snapshot = WorkflowEditSnapshot {
                draft: std::mem::replace(
                    &mut self.workflow_draft,
                    crate::views::workflow_form::WorkflowDraft::empty(),
                ),
                yaml: std::mem::replace(&mut self.workflow_yaml, SqlEditor::new()),
                mode: self.workflow_editor_mode,
            };
            self.workflow_edit_snapshots.insert(id, snapshot);
        }
        self.workflow_active_panel = next;
        self.reset_workflow_form_caches();
        if let Some(snapshot) = self
            .workflow_active_panel
            .as_ref()
            .and_then(|id| self.workflow_edit_snapshots.remove(id))
        {
            self.workflow_draft = snapshot.draft;
            self.workflow_draft.retire_visual_mount();
            self.workflow_yaml = snapshot.yaml;
            self.workflow_editor_mode = snapshot.mode;
        }
    }

    // ── the mount-time halves (React's page `useEffect`) ─────────────────────

    /// React's `loadWorkflows` (the store's fetch): the host registry's lite
    /// projection becomes the page's list. The adapter answers in memory, so
    /// the loading flag's window is this call (React's `await` has no async
    /// boundary to cross here) — the store's error slot clears with the
    /// answer, the wapps fetch's shape.
    pub fn fetch_workflow_list(&mut self) {
        self.workflow_context_menu = None;
        self.workflow_list_loading = true;
        self.workflow_store_error = None;
        match self.desktop.native_workflow_list() {
            Ok(flows) => {
                self.workflow_list = flows
                    .into_iter()
                    .map(WorkflowListItem::from_native)
                    .collect()
            }
            Err(error) if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED => {
                self.workflow_list = self
                    .host_workflows()
                    .iter()
                    .map(WorkflowListItem::from_workflow)
                    .collect();
            }
            Err(error) => {
                self.workflow_list.clear();
                self.workflow_store_error = Some(error.clone());
                self.workflow_operation_error = Some(error);
            }
        }
        self.workflow_list_loading = false;
    }

    /// React's `reloadConnections` (the page's `savedConnections`): the
    /// adapter's connection list mapped onto the form's options (the lite
    /// profile carries no database, so the multi-db rule reads it as absent —
    /// the projection the keys table documents). The unwired adapter's fixed
    /// error keeps the previous list (React's unhandled rejection).
    pub fn reload_workflow_connections(&mut self) {
        let profiles = self
            .desktop
            .list_connections()
            .unwrap_or_else(|_| {
                // Never publish demo scopes for a native host that failed to enumerate profiles.
                if matches!(self.desktop.native_workflow_list(), Err(error) if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED) {
                    self.workspace.connections().to_vec()
                } else { Vec::new() }
            });
        self.workflow_form_connections = profiles
            .into_iter()
            .map(|profile| WorkflowConnectionOption {
                id: profile.id,
                name: profile.name,
                database_type: profile.engine,
                database: None,
            })
            .collect();
        self.workflow_form_commands.clear();
        self.workflow_form_commands_loading.clear();
        let mut definitions_by_driver = std::collections::BTreeMap::new();
        for connection in &self.workflow_form_connections {
            let definitions = definitions_by_driver
                .entry(connection.database_type.clone())
                .or_insert_with(|| {
                    self.desktop
                        .workflow_driver_command_definitions(&connection.database_type)
                        .map(crate::views::native_command_catalog::from_driver_catalog)
                        .unwrap_or_default()
                })
                .clone();
            self.workflow_form_commands
                .insert(connection.id.clone(), definitions);
        }
    }

    /// React's `handleReload` press: `workflowReload()` (the host's dir
    /// rescan command — no adapter method, the seam) then `loadWorkflows()`.
    /// This port runs the refetch half it owns; the rescan command lands with
    /// the workflow host wiring.
    pub fn reload_workflows(&mut self) {
        self.fetch_workflow_list();
    }

    // ── the panel lifecycle ──────────────────────────────────────────────────

    /// React's `nextPanelId(prefix)` — the module-scope counter's next id.
    fn next_workflow_panel_id(&mut self, prefix: &str) -> String {
        self.workflow_panel_counter += 1;
        format!("{prefix}-{}", self.workflow_panel_counter)
    }

    /// The active panel (React's `activePanel` — the find by id, `None` when
    /// the active id names no open panel).
    pub fn active_workflow_panel(&self) -> Option<&WorkflowPanel> {
        let id = self.workflow_active_panel.as_deref()?;
        self.workflow_panels.iter().find(|panel| panel.id() == id)
    }

    /// The active run panel (React's `isWorkflowRunPanel(activePanel)` read).
    pub fn active_workflow_run_panel(&self) -> Option<&WorkflowRunPanel> {
        match self.active_workflow_panel() {
            Some(WorkflowPanel::Run(run)) => Some(run),
            _ => None,
        }
    }

    /// React's `openRunPanel` — a run panel for the workflow is reactivated;
    /// a new one opens as the active panel with the store's last result
    /// cleared (`clearWorkflowResult`).
    fn open_workflow_run_panel(&mut self, workflow: &WorkflowListItem) {
        if let Some(existing) = self.workflow_panels.iter().find(|panel| {
            matches!(panel, WorkflowPanel::Run(run) if run.workflow_id == workflow.id
                && self.workflow_saved_panel_ids.get(&run.id) == workflow.saved_id.as_ref())
        }) {
            self.activate_workflow_panel(Some(existing.id().to_owned()));
            return;
        }
        let id = self.next_workflow_panel_id("wf");
        if let Some(saved_id) = workflow.saved_id.as_ref().filter(|id| !id.is_empty()) {
            self.workflow_saved_panel_ids
                .insert(id.clone(), saved_id.clone());
        } else if workflow.saved_id.is_some() {
            // An invalid native identity is never converted to a demo/name job.
            self.workflow_operation_error = Some("The selected workflow has no saved ID.".into());
            return;
        }
        self.workflow_panels
            .push(WorkflowPanel::Run(WorkflowRunPanel {
                workflow_id: workflow.id.clone(),
                workflow_name: workflow.name.clone(),
                // React's `new Date().toISOString()` at open time.
                started_at: chrono::Local::now().to_rfc3339(),
                result: None,
                is_executing: false,
                variables: workflow
                    .variables
                    .iter()
                    .cloned()
                    .map(|definition| {
                        let initial = TextEdit::new(definition.default.clone().unwrap_or_default());
                        (definition, initial)
                    })
                    .collect(),
                id,
            }));
        let active = self
            .workflow_panels
            .last()
            .map(|panel| panel.id().to_owned());
        self.activate_workflow_panel(active);
        self.workflow_active_step = None;
        // React's `clearWorkflowResult()` — the store's slot (the page's other
        // panels keep their own results).
        self.workflow_results.clear();
        self.workflow_execution = None;
    }

    /// Each run tab keeps its own input state when another tab is selected.
    pub fn select_workflow_list_item(&mut self, workflow: &WorkflowListItem) {
        self.workflow_variable_select = None;
        self.open_workflow_run_panel(workflow);
    }

    /// React's `handleAiCreate` — the ai-create panel opens once; a second
    /// press reactivates the open one.
    pub fn open_workflow_ai_create_panel(&mut self) {
        if let Some(existing) = self
            .workflow_panels
            .iter()
            .find(|panel| matches!(panel, WorkflowPanel::AiCreate { .. }))
        {
            self.activate_workflow_panel(Some(existing.id().to_owned()));
            return;
        }
        let id = self.next_workflow_panel_id("ai");
        self.workflow_panels
            .push(WorkflowPanel::AiCreate { id: id.clone() });
        self.activate_workflow_panel(Some(id));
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
        if self.active != crate::types::Section::Workflows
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
                self.set_saved_edit_feedback(Some(Err(
                    datazen_ui_api::native_workflow_edit::Error::Changed,
                )));
                return;
            }
            Err(error) => {
                self.set_saved_edit_feedback(Some(Err(error)));
                return;
            }
        };
        let id = self.next_workflow_panel_id("edit");
        self.workflow_panels
            .push(WorkflowPanel::Edit(WorkflowEditPanel {
                id: id.clone(),
                editing_id: Some(saved_id.to_owned()),
                native_create: false,
                native_edit: Some(original.clone()),
            }));
        self.activate_workflow_panel(Some(id));
        self.workflow_yaml = SqlEditor::from_doc(original.yaml.clone());
        self.workflow_draft = saved_edit_draft(&original);
        self.workflow_editor_mode = if original.draft.is_some() {
            WorkflowEditorMode::Visual
        } else {
            WorkflowEditorMode::Yaml
        };
        self.set_saved_edit_feedback(None);
        self.reset_workflow_form_caches();
    }

    fn saved_edit_origin(&self) -> Option<&datazen_ui_api::native_workflow_edit::Document> {
        match self.active_workflow_panel()? {
            WorkflowPanel::Edit(edit) => edit.native_edit.as_ref(),
            _ => None,
        }
    }

    fn saved_edit_input(
        &self,
        origin: &datazen_ui_api::native_workflow_edit::Document,
    ) -> Result<
        datazen_ui_api::native_workflow_edit::Input,
        datazen_ui_api::native_workflow_edit::Error,
    > {
        use datazen_ui_api::native_workflow_edit::{Draft, Error, Input, Variable};
        let opened = origin.draft.as_ref().ok_or(Error::Unsupported)?;
        if self.workflow_editor_mode == WorkflowEditorMode::Yaml {
            return Ok(Input::Yaml(self.workflow_yaml.doc().to_owned()));
        }
        let draft = &self.workflow_draft;
        let interval_text = opened.schedule_interval_secs.unwrap_or(3600).to_string();
        if draft.id.text != origin.id
            || draft.schedule_enabled != opened.schedule_enabled
            || draft.schedule_interval.text != interval_text
        {
            return Err(Error::Unsupported);
        }
        Ok(Input::Visual(Draft {
            name: draft.name.text.trim().to_owned(),
            description: draft.description.text.clone(),
            connection: draft.connection.clone(),
            database: draft.database.clone(),
            variables: draft
                .variables
                .iter()
                .map(|v| Variable {
                    name: v.name.text.clone(),
                    kind: v.var_type.clone(),
                    description: v.description.text.clone(),
                    required: v.required,
                })
                .collect(),
            schedule_enabled: opened.schedule_enabled,
            schedule_interval_secs: opened.schedule_interval_secs,
            steps: draft
                .steps
                .iter()
                .map(crate::views::native_edit_step::into_saved)
                .collect(),
        }))
    }

    fn creating_native_workflow(&self) -> bool {
        matches!(self.active_workflow_panel(), Some(WorkflowPanel::Edit(edit)) if edit.native_create)
    }

    fn native_create_input(
        &self,
    ) -> Result<
        datazen_ui_api::native_workflow_edit::CreateInput,
        datazen_ui_api::native_workflow_edit::Error,
    > {
        use datazen_ui_api::native_workflow_edit::{CreateInput, Draft, Error, Variable};
        if self.workflow_editor_mode == WorkflowEditorMode::Yaml {
            return Ok(CreateInput::Yaml(self.workflow_yaml.doc().to_owned()));
        }
        let draft = &self.workflow_draft;
        if draft.schedule_enabled {
            return Err(Error::Unsupported);
        }
        Ok(CreateInput::Visual {
            id: draft.id.text.clone(),
            draft: Draft {
                name: draft.name.text.clone(),
                description: draft.description.text.clone(),
                connection: draft.connection.clone(),
                database: draft.database.clone(),
                variables: draft
                    .variables
                    .iter()
                    .map(|v| Variable {
                        name: v.name.text.clone(),
                        kind: v.var_type.clone(),
                        description: v.description.text.clone(),
                        required: v.required,
                    })
                    .collect(),
                schedule_enabled: false,
                schedule_interval_secs: None,
                steps: draft
                    .steps
                    .iter()
                    .map(crate::views::native_edit_step::into_saved)
                    .collect(),
            },
        })
    }

    /// React's `handleCreate` press — the create flow over `emptyDraft()`.
    pub fn open_workflow_edit_panel(&mut self, editing_id: Option<&str>) {
        let draft = crate::views::workflow_form::WorkflowDraft::empty();
        self.open_workflow_edit_panel_with(editing_id, draft);
    }

    /// React's `openEditPanel(editingId, draft)` — a panel for the same
    /// editing id is reactivated; a new one opens as the active panel with
    /// the yaml text the mode switch reads. React's `workflowGetYaml` has no
    /// adapter method, so the document is the lite writer over the same
    /// projection (the create stub's shape — the name and one `SELECT 1`
    /// step — is the writer's too).
    fn open_workflow_edit_panel_with(
        &mut self,
        editing_id: Option<&str>,
        draft: crate::views::workflow_form::WorkflowDraft,
    ) {
        if let Some(existing) = self.workflow_panels.iter().find(|panel| {
            matches!(panel, WorkflowPanel::Edit(edit) if edit.editing_id.as_deref() == editing_id)
        }) {
            self.activate_workflow_panel(Some(existing.id().to_owned()));
            return;
        }
        let name = if editing_id.is_some() {
            draft.name.text.clone()
        } else {
            // React's create stub serializes the empty draft as written
            // (`name: draft.name`), so the empty name writes empty.
            draft.name.text.clone()
        };
        let steps = if editing_id.is_some() {
            workflow_draft_to_steps(&draft)
        } else {
            // React's stub: one `SELECT 1` query step, not the draft's empty
            // first step.
            vec!["SELECT 1".to_owned()]
        };
        // A live host's list can fail (e.g. corrupt storage). Only the explicit
        // not-implemented adapter can select the legacy create route.
        let native_create = editing_id.is_none()
            && !matches!(self.desktop.native_workflow_list(),
            Err(ref error) if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED);
        let id = self.next_workflow_panel_id("edit");
        self.workflow_panels
            .push(WorkflowPanel::Edit(WorkflowEditPanel {
                native_create,
                editing_id: editing_id.map(str::to_owned),
                id,
                native_edit: None,
            }));
        let active = self
            .workflow_panels
            .last()
            .map(|panel| panel.id().to_owned());
        self.activate_workflow_panel(active);
        if native_create {
            self.workflow_editor_mode = WorkflowEditorMode::Visual;
            self.workflow_yaml = SqlEditor::new();
            self.set_saved_edit_feedback(None);
        } else {
            self.workflow_yaml = SqlEditor::from_doc(workflow_yaml(&name, &steps));
        }
        self.workflow_draft = draft;
        // React's fresh mount: the form's interaction state starts clean.
        self.reset_workflow_form_caches();
        self.workflow_editor_mode = WorkflowEditorMode::Visual;
    }

    /// React's `openHistoryPanel` — a history panel for the id is reactivated
    /// (and re-seeded at the order's first step); a new one opens from the
    /// entry `workflowHistoryGet` would answer. The lean list item is the
    /// entry this build holds (the success flag and the total time — no step
    /// detail; the full entry is the history use case's seam).
    pub fn open_workflow_history_detail(&mut self, history_id: &str, name: &str) {
        self.retire_workflow_csv_picker();
        if let Some(existing) = self
            .workflow_panels
            .iter()
            .find(|panel| matches!(panel, WorkflowPanel::History(history) if history.history_id == history_id))
        {
            let reseed = existing
                .execution_result()
                .and_then(|result| first_shown_index(result.steps.len(), self.workflow_step_order()));
            self.activate_workflow_panel(Some(existing.id().to_owned()));
            self.workflow_active_step = reseed;
            return;
        }
        let (created_at, result) = match self.desktop.get_native_workflow_history(history_id) {
            Ok(Some(run)) => (
                run.created_at,
                crate::views::WorkflowExecutionResult::from_native_report(run.result),
            ),
            Ok(None) => {
                self.workflow_feedback = format!("history entry not found: {history_id}");
                return;
            }
            Err(error) if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED => {
                let Some(item) = self
                    .workflow_history_items
                    .iter()
                    .find(|item| item.id == history_id)
                else {
                    self.workflow_feedback = format!("history entry not found: {history_id}");
                    return;
                };
                (
                    item.created_at.clone(),
                    crate::views::WorkflowExecutionResult {
                        success: item.success,
                        total_time_ms: item.total_time_ms,
                        steps: Vec::new(),
                        final_output: String::new(),
                        error: None,
                    },
                )
            }
            Err(error) => {
                self.workflow_operation_error = Some(error);
                return;
            }
        };
        let id = self.next_workflow_panel_id("hist");
        let first = first_shown_index(result.steps.len(), self.workflow_step_order());
        let panel = WorkflowHistoryPanel {
            id,
            history_id: history_id.to_owned(),
            workflow_name: name.to_owned(),
            created_at,
            result,
        };
        let active = panel.id.clone();
        self.workflow_panels.push(WorkflowPanel::History(panel));
        self.activate_workflow_panel(Some(active));
        self.workflow_active_step = first;
    }

    /// React's `closePanel(panelId)` — the panel leaves the list; the active
    /// id follows to the neighbour at the closed tab's slot (or none when the
    /// last one closed). Closing the *active* panel unmounts its content —
    /// the S-owned interaction slots reset with it (React's per-mount row
    /// state); closing an edit panel resets the form's interaction state
    /// either way (the form unmounts inside it).
    pub fn close_workflow_panel(&mut self, panel_id: &str) {
        let Some(index) = self
            .workflow_panels
            .iter()
            .position(|panel| panel.id() == panel_id)
        else {
            return;
        };
        let was_active = self.workflow_active_panel.as_deref() == Some(panel_id);
        let closed = self.workflow_panels.remove(index);
        self.workflow_saved_panel_ids.remove(panel_id);
        self.workflow_add_dashboard.forget_panel(panel_id);
        if self
            .workflow_pending_native_run
            .as_ref()
            .is_some_and(|(pending, _)| pending == panel_id)
        {
            self.workflow_pending_native_run = None;
        }
        if was_active {
            // React: `next[Math.min(idx, next.length - 1)].id`, else `null`.
            let neighbour = self
                .workflow_panels
                .get(index.min(self.workflow_panels.len().saturating_sub(1)))
                .map(|panel| panel.id().to_owned())
                .or_else(|| {
                    self.workflow_panels
                        .last()
                        .map(|panel| panel.id().to_owned())
                });
            self.activate_workflow_panel(neighbour);
            // The active panel's content unmounts with it.
            self.workflow_variable_select = None;
            self.workflow_step_expanded.clear();
            self.workflow_step_chart.clear();
            self.workflow_chart_expanded.clear();
            self.workflow_chart_split.clear();
            self.workflow_chart_export_open.clear();
        }
        if matches!(closed, WorkflowPanel::Edit(_)) {
            self.workflow_edit_snapshots.remove(panel_id);
        }
    }

    /// React's panel-tab click — the panel becomes the active one and the
    /// step view re-seeds at the result's first shown step.
    pub fn select_workflow_panel(&mut self, panel_id: &str) {
        self.retire_workflow_csv_picker();
        self.activate_workflow_panel(Some(panel_id.to_owned()));
        self.workflow_variable_select = None;
        self.workflow_active_step = self
            .workflow_panels
            .iter()
            .find(|panel| panel.id() == panel_id)
            .and_then(|panel| panel.execution_result())
            .and_then(|result| first_shown_index(result.steps.len(), self.workflow_step_order()));
    }

    // ── the run flow ──────────────────────────────────────────────────────────

    /// React's `handleExecute` → `runWorkflowInPanel(panelId, workflowId,
    /// vars)`: the native job uses only this panel's declarations and inputs.
    /// Empty inputs are left to the engine's default/required handling.
    pub fn execute_active_workflow(&mut self) {
        self.retire_workflow_csv_picker();
        if self.workflow_loading.is_some() {
            return;
        }
        let Some(run) = self.active_workflow_run_panel() else {
            return;
        };
        let panel_id = run.id.clone();
        let workflow_id = run.workflow_id.clone();
        let saved_id = self.workflow_saved_panel_ids.get(&panel_id).cloned();
        if saved_id.is_none()
            && !matches!(self.desktop.native_workflow_list(),
            Err(error) if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED)
        {
            self.workflow_operation_error =
                Some("The selected workflow has no verified saved ID.".into());
            return;
        }
        let mut variables = std::collections::BTreeMap::new();
        for (definition, edit) in &run.variables {
            if edit.text.is_empty() {
                continue;
            }
            let value = if definition.var_type == "number" {
                match edit.text.parse::<serde_json::Number>() {
                    Ok(number) => serde_json::Value::Number(number),
                    Err(_) => {
                        self.workflow_operation_error =
                            Some(format!("Invalid number: {}", definition.name));
                        return;
                    }
                }
            } else {
                serde_json::Value::String(edit.text.clone())
            };
            variables.insert(definition.name.clone(), value);
        }
        self.workflow_operation_error = None;
        if let Some(panel) = self
            .workflow_panels
            .iter_mut()
            .find(|panel| panel.id() == panel_id)
        {
            if let WorkflowPanel::Run(run) = panel {
                run.is_executing = true;
            }
        }
        self.workflow_active_step = None;
        // React's `clearWorkflowResult()` before the run.
        self.workflow_results.clear();
        self.workflow_execution = None;
        if let Some(saved_id) = saved_id {
            self.workflow_add_dashboard.forget_panel(&panel_id);
            let generation = self.next_workflow_generation();
            if self.desktop.begin_job(AdapterJob::RunNativeWorkflowById {
                generation,
                workflow_id: saved_id.clone(),
                variables,
            }) {
                self.workflow_pending_native_run = Some((panel_id, saved_id));
                self.workflow_loading = Some(generation);
            } else {
                self.clear_workflow_results();
                self.workflow_operation_error =
                    Some("Could not start the saved workflow by ID.".into());
            }
            return;
        }
        self.run_workflow_by_name(&workflow_id, variables);
    }

    /// The run's engine half (the lite editor's `run_edited_workflow` core,
    /// renamed): the job path first, the sync fallback under it (the host's
    /// N13 runner, then the memory port's demo runner). The answer lands
    /// through `set_workflow_results` (the delivery arm and this fallback
    /// share it), which also resolves the executing panel.
    fn run_workflow_by_name(
        &mut self,
        name: &str,
        variables: std::collections::BTreeMap<String, serde_json::Value>,
    ) {
        let generation = self.next_workflow_generation();
        let job = AdapterJob::RunWorkflow {
            generation,
            name: name.to_owned(),
            variables,
        };
        if self.desktop.begin_job(job) {
            self.workflow_loading = Some(generation);
            return;
        }
        let ran = match self.desktop.run_workflow(name) {
            Ok(results) => Ok(results),
            Err(error) if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED => {
                self.workspace.run_workflow(name)
            }
            Err(error) => Err(error),
        };
        match ran {
            Ok(results) => self.set_workflow_results(results),
            Err(_) => self.clear_workflow_results(),
        }
    }

    pub fn workflow_variable(&self, name: &str) -> Option<&str> {
        self.active_workflow_run_panel()?
            .variables
            .iter()
            .find(|(definition, _)| definition.name == name)
            .map(|(_, edit)| edit.text.as_str())
    }

    pub fn set_workflow_variable(&mut self, name: &str, value: String) {
        if let Some(panel_id) = self.workflow_active_panel.clone() {
            *self.edit_workflow_variable(&panel_id, name) = TextEdit::new(value);
        }
    }

    pub(crate) fn edit_workflow_variable(&mut self, panel_id: &str, name: &str) -> &mut TextEdit {
        self.workflow_panels
            .iter_mut()
            .find_map(|panel| match panel {
                WorkflowPanel::Run(run) if run.id == panel_id => run
                    .variables
                    .iter_mut()
                    .find(|(definition, _)| definition.name == name)
                    .map(|(_, edit)| edit),
                _ => None,
            })
            .unwrap_or(&mut self.detached_input)
    }

    // ── the edit flow ─────────────────────────────────────────────────────────

    /// React's `setEditMode(panelId, editorMode)` — the switch is real in both
    /// directions: yaml writes the lite document over the draft's projection
    /// (`draftToYamlObject` + `YAML.stringify`), visual parses the document
    /// back (`parseWorkflowYaml` + `yamlObjectToDraft` — the lean parse of
    /// exactly the writer's shape). A document the lean parse refuses is
    /// React's parse-error branch: the mode stays, the operation error names
    /// it.
    pub fn set_workflow_editor_mode(&mut self, mode: WorkflowEditorMode) {
        if self.workflow_editor_mode == mode {
            // React: `if (p.editorMode === editorMode) return p;`.
            return;
        }
        let preview = if self.creating_native_workflow() {
            Some(
                self.native_create_input()
                    .and_then(|input| self.desktop.preview_native_workflow_create(input)),
            )
        } else {
            self.saved_edit_origin().map(|origin| {
                self.saved_edit_input(origin).and_then(|input| {
                    self.desktop
                        .preview_native_workflow_edit(&origin.id, &origin.revision, input)
                })
            })
        };
        if let Some(result) = preview {
            match result {
                Ok(document) => {
                    self.workflow_draft.retire_visual_mount();
                    match mode {
                        WorkflowEditorMode::Yaml => {
                            self.workflow_yaml = SqlEditor::from_doc(document.yaml)
                        }
                        WorkflowEditorMode::Visual => {
                            self.workflow_draft = saved_edit_draft(&document)
                        }
                    }
                    self.workflow_editor_mode = mode;
                    self.set_saved_edit_feedback(None);
                    self.reset_workflow_form_caches();
                }
                Err(error) => self.set_saved_edit_feedback(Some(Err(error))),
            }
            return;
        }
        match mode {
            WorkflowEditorMode::Yaml => {
                self.workflow_draft.retire_visual_mount();
                let name = self.workflow_draft.name.text.clone();
                let steps = workflow_draft_to_steps(&self.workflow_draft);
                self.workflow_yaml = SqlEditor::from_doc(workflow_yaml(&name, &steps));
                self.workflow_editor_mode = mode;
            }
            WorkflowEditorMode::Visual => {
                match parse_lite_workflow_yaml(self.workflow_yaml.doc()) {
                    Some((name, steps)) => {
                        let flow = datazen_ui_api::Workflow { name, steps };
                        self.workflow_draft = workflow_definition_to_draft(&flow);
                        // React's remounted form starts its interaction clean.
                        self.reset_workflow_form_caches();
                        self.workflow_editor_mode = mode;
                    }
                    None => {
                        self.workflow_operation_error =
                            Some(t("workflows.editor.parseError").replace(
                                "{error}",
                                "the document is not the lite yaml writer's shape (T646's \
                                 parseWorkflowYaml lands the full grammar)",
                            ));
                    }
                }
            }
        }
    }

    /// Whether the workflow page's yaml document should hold the keyboard
    /// (`app_key`/`app_ime`'s routing condition — the lite editor's
    /// `workflow_editing` gate this replaces): the section is showing, the
    /// active panel is the edit pane and the mode is yaml.
    pub fn workflow_yaml_focused(&self) -> bool {
        self.active == crate::types::Section::Workflows
            && matches!(self.active_workflow_panel(), Some(WorkflowPanel::Edit(edit))
                if edit.native_edit.as_ref().is_none_or(|document| document.draft.is_some()))
            && self.workflow_editor_mode == WorkflowEditorMode::Yaml
    }

    /// React's shared action bar's Save — the visual mode saves the draft
    /// (`handleSave` → `workflowDraftToDefinition` → `workflowSave`), the
    /// yaml mode the document (`handleSaveYaml` → `parseWorkflowYaml` →
    /// `workflowSaveYaml`; the lean parse reads what this build writes, and
    /// the save rides the registry surface both halves share). A successful
    /// save closes the panel, writes the feedback line and reloads the list;
    /// a failure writes the feedback line (React's catch).
    pub fn save_workflow_edit_panel(&mut self) {
        let typed = if self.creating_native_workflow() {
            Some(
                self.native_create_input()
                    .and_then(|input| self.desktop.create_native_workflow(input)),
            )
        } else if let Some(origin) = self.saved_edit_origin() {
            let (id, revision, input) = (
                origin.id.clone(),
                origin.revision.clone(),
                self.saved_edit_input(origin),
            );
            Some(input.and_then(|input| {
                self.desktop
                    .save_native_workflow_edit(&id, &revision, input)
            }))
        } else {
            None
        };
        if let Some(result) = typed {
            match result {
                Ok(()) => {
                    if let Some(panel_id) = self.workflow_active_panel.clone() {
                        self.close_workflow_panel(&panel_id);
                    }
                    self.set_saved_edit_feedback(Some(Ok(())));
                    self.fetch_workflow_list();
                }
                Err(error) => self.set_saved_edit_feedback(Some(Err(error))),
            }
            return;
        }
        let (name, steps) = if self.workflow_editor_mode == WorkflowEditorMode::Visual {
            (
                self.workflow_draft.name.text.trim().to_owned(),
                workflow_draft_to_steps(&self.workflow_draft),
            )
        } else {
            match parse_lite_workflow_yaml(self.workflow_yaml.doc()) {
                Some((name, steps)) => (name, steps),
                None => {
                    self.workflow_feedback = t("workflows.editor.parseError")
                        .replace(
                            "{error}",
                            "the document is not the lite yaml writer's shape",
                        )
                        .to_owned();
                    return;
                }
            }
        };
        match self.save_workflow_through_host(&name, &steps) {
            Ok(()) => {
                let active = self.workflow_active_panel.clone();
                if let Some(id) = active {
                    self.close_workflow_panel(&id);
                }
                // React's 2s feedback reset is the timer seam — the line
                // stays until the next feedback write.
                self.workflow_feedback = t("workflows.saved").to_owned();
                self.fetch_workflow_list();
            }
            Err(error) => {
                self.workflow_feedback = error;
            }
        }
    }

    /// React's shared action bar's Cancel (`onCancel` → `closePanel`).
    pub fn close_edit_panel(&mut self) {
        let Some(id) = self.workflow_active_panel.clone() else {
            return;
        };
        self.close_workflow_panel(&id);
    }

    // ── the confirm asks ─────────────────────────────────────────────────────

    /// React's `handleDelete` ask — the `useConfirmDialog` gate holds the
    /// pending request (the wapps remove pattern; a new ask is a fresh
    /// dialog mount through the epoch).
    pub fn ask_workflow_delete(&mut self, workflow_id: &str) {
        self.ask_workflow_delete_kind(WorkflowConfirmKind::DeleteWorkflow(workflow_id.to_owned()));
    }

    pub(crate) fn ask_workflow_row_delete(&mut self, row_key: &str, expected_id: Option<&str>) {
        if self.active != crate::types::Section::Workflows
            || self.workflow_side_tab != WorkflowSideTab::Workflows
        {
            return;
        }
        match self.saved_workflow_menu_target(row_key) {
            Ok(Some(saved_id)) if Some(saved_id.as_str()) == expected_id => {
                self.ask_workflow_delete_kind(WorkflowConfirmKind::DeleteSavedWorkflow {
                    row_key: row_key.to_owned(),
                    saved_id,
                });
            }
            // Only the explicitly legacy adapter may proceed by name.
            Ok(None) if expected_id.is_none() => self.ask_workflow_delete(row_key),
            _ => self.report_unavailable_workflow_for_delete(),
        }
    }

    fn report_unavailable_workflow_for_delete(&mut self) {
        // Delete actions run outside the view's render-language scope.
        self.workflow_operation_error =
            Some(crate::i18n::with_language(self.builtin_language(), || {
                t("workflows.operationFailed")
                    .replace("{error}", t("workflow.deleteTargetUnavailable"))
            }));
    }

    pub(crate) fn ask_workflow_delete_kind(&mut self, kind: WorkflowConfirmKind) {
        self.workflow_confirm_request = Some(WorkflowConfirmRequest {
            kind,
            title: t("workflows.delete").to_owned(),
            message: t("workflows.deleteConfirm").to_owned(),
        });
        self.workflow_confirm_epoch = self.workflow_confirm_epoch.wrapping_add(1);
    }

    /// React's `handleClearHistory` ask — the same gate, the history kind.
    pub fn ask_workflow_history_clear(&mut self) {
        self.ask_workflow_history_clear_from(HistorySurface::Standalone);
    }

    pub(crate) fn ask_workflow_history_clear_from(&mut self, surface: HistorySurface) {
        if !surface.is_current(self) || self.workflow_confirm_request.is_some() {
            return;
        }
        self.workflow_confirm_request = Some(WorkflowConfirmRequest {
            kind: WorkflowConfirmKind::ClearHistory(surface),
            title: t("workflows.history.clear").to_owned(),
            message: t("workflows.history.clearConfirm").to_owned(),
        });
        self.workflow_confirm_epoch = self.workflow_confirm_epoch.wrapping_add(1);
    }

    /// The confirm dialog's answer (React's `confirmWf(...)` promise
    /// resolving): cancel only clears the ask; confirm runs the ask's
    /// command through its own branch.
    pub fn answer_workflow_confirm(&mut self, ok: bool) {
        let Some(request) = self.workflow_confirm_request.take() else {
            return;
        };
        if !ok {
            // React: `if (!confirmed) return;`.
            return;
        }
        match request.kind {
            WorkflowConfirmKind::DeleteWorkflow(workflow_id) => {
                if let Err(error) = self.delete_workflow(&workflow_id) {
                    // React's catch: the operation error over the translated
                    // template.
                    self.workflow_operation_error =
                        Some(t("workflows.operationFailed").replace("{error}", &error));
                }
            }
            WorkflowConfirmKind::DeleteSavedWorkflow { row_key, saved_id } => {
                let valid = self
                    .saved_workflow_menu_target(&row_key)
                    .ok()
                    .flatten()
                    .as_deref()
                    == Some(saved_id.as_str());
                if !valid {
                    self.report_unavailable_workflow_for_delete();
                    return;
                }
                match self.desktop.delete_visible_workflow_by_id(&saved_id) {
                    Ok(()) => {
                        self.workflow_operation_error = None;
                        self.workflow_deleted(&row_key);
                    }
                    Err(error) => {
                        self.workflow_operation_error =
                            Some(t("workflows.operationFailed").replace("{error}", &error))
                    }
                }
            }
            WorkflowConfirmKind::DeleteCompactWorkflow {
                connection,
                saved_id,
                name,
            } => {
                self.delete_compact_workflow(&connection, &saved_id, &name);
            }
            WorkflowConfirmKind::ClearHistory(surface) => {
                if surface.is_current(self) {
                    let permission = match &surface {
                        HistorySurface::AiCompact { connection } => {
                            self.desktop.check_native_ai_workflow_history(connection)
                        }
                        HistorySurface::Standalone => Ok(()),
                    };
                    let result =
                        permission.and_then(|()| self.desktop.clear_native_workflow_history());
                    if result.is_ok() {
                        self.workflow_history_cleared();
                        self.ai_workflow_history.clear();
                    }
                    surface.set_error(self, result.err().map(|error| {
                        if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED {
                            "workflow history clear needs the live host; no history adapter was provided".to_owned()
                        } else {
                            error
                        }
                    }));
                }
            }
        }
    }

    /// Run removal only after the page's actual confirmation.
    pub fn delete_workflow(&mut self, workflow_id: &str) -> Result<(), String> {
        self.desktop.delete_visible_workflow(workflow_id)?;
        self.workflow_operation_error = None;
        self.workflow_deleted(workflow_id);
        Ok(())
    }

    /// The confirmed workflow's run panels close and the list reloads.
    pub fn workflow_deleted(&mut self, workflow_id: &str) {
        let active_id = self.workflow_active_panel.clone();
        let retired: Vec<_> = self
            .workflow_panels
            .iter()
            .filter_map(|panel| match panel {
                WorkflowPanel::Run(run) if run.workflow_id == workflow_id => Some(run.id.clone()),
                _ => None,
            })
            .collect();
        self.workflow_panels
            .retain(|panel| !retired.iter().any(|id| id == panel.id()));
        for id in retired {
            self.workflow_saved_panel_ids.remove(&id);
            self.workflow_add_dashboard.forget_panel(&id);
            if self
                .workflow_pending_native_run
                .as_ref()
                .is_some_and(|(pending, _)| pending == &id)
            {
                self.workflow_pending_native_run = None;
            }
        }
        if active_id
            .as_deref()
            .is_some_and(|id| self.workflow_panels.iter().all(|panel| panel.id() != id))
        {
            self.activate_workflow_panel(
                self.workflow_panels
                    .last()
                    .map(|panel| panel.id().to_owned()),
            );
        }
        self.fetch_workflow_list();
    }

    pub fn load_workflow_history(&mut self) {
        match self.desktop.list_native_workflow_history() {
            Ok(rows) => {
                self.workflow_operation_error = None;
                self.workflow_history_loaded(rows.into_iter().map(HistoryListItem::from).collect());
            }
            Err(error) if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED => {}
            Err(error) => self.workflow_operation_error = Some(error),
        }
    }

    pub fn workflow_history_loaded(&mut self, items: Vec<HistoryListItem>) {
        self.workflow_history_items = items;
    }

    pub fn workflow_history_cleared(&mut self) {
        self.workflow_history_items.clear();
    }

    // ── the side tab and the misc presses ─────────────────────────────────────

    /// React's side-tab click; entering the history tab runs the load
    /// (`useEffect`'s `sideTab === 'history'` arm — the seam's no-op).
    pub fn set_workflow_side_tab(&mut self, tab: WorkflowSideTab) {
        self.workflow_context_menu = None;
        self.workflow_side_tab = tab;
        if tab == WorkflowSideTab::History {
            self.load_workflow_history();
        }
    }

    /// The same report display order is read by Data Browsing, new run or
    /// history panels, and report rendering. It never orders execution.
    pub fn workflow_step_order(&self) -> WorkflowStepOrder {
        match self.desktop.read_workflow_step_result_order() {
            Ok(order) => order,
            Err(error) if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED => {
                self.workflow_session_step_order
            }
            Err(_) => WorkflowStepOrder::Desc,
        }
    }

    pub(crate) fn save_workflow_step_order(
        &mut self,
        order: WorkflowStepOrder,
    ) -> Result<(), String> {
        if self.workflow_step_order() == order {
            return Ok(());
        }
        match self.desktop.write_workflow_step_result_order(order) {
            Err(error) if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED => {
                // Only an actually unimplemented port is a session demo.
                // Never replace a claimed, but failing, persistence port
                // with an optimistic local write.
                match self.desktop.read_workflow_step_result_order() {
                    Err(error) if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED => {
                        self.workflow_session_step_order = order;
                        Ok(())
                    }
                    _ => Err(error),
                }
            }
            result => result,
        }
    }

    pub fn toggle_workflow_step_order(&mut self) {
        let order = match self.workflow_step_order() {
            WorkflowStepOrder::Desc => WorkflowStepOrder::Asc,
            WorkflowStepOrder::Asc => WorkflowStepOrder::Desc,
        };
        // The existing selection is the index in the immutable report, not
        // in the reordered display, so flipping never changes its identity.
        self.workflow_step_order_error = self.save_workflow_step_order(order).err();
    }

    /// React's step-tab click (`setActiveStepIndex(i)`).
    pub fn set_workflow_active_step(&mut self, index: usize) {
        self.retire_workflow_csv_picker();
        self.workflow_active_step = Some(index);
    }

    /// React's operation-error dismiss.
    pub fn dismiss_workflow_operation_error(&mut self) {
        self.workflow_operation_error = None;
    }

    /// React's `handleOpenDir` — `settingsCommands.openWorkflowsDir` (the
    /// browser-mode catch is silent; here the seam says itself). Unreachable
    /// while the dir seam keeps the button hidden — the wired press for the
    /// day the get-dir command lands.
    pub fn open_workflow_dir(&mut self) {
        self.workflow_feedback =
            "opening the workflows directory needs the desktop host; the open-dir use case is \
             not wired into this Rune build yet"
                .to_owned();
    }

    /// Open the localized official manual at the Workflow section, as Tauri does.
    pub fn open_workflow_docs(&mut self, tx: &mut rune::Tx) {
        let url = datazen_ui_api::build_docs_url(
            self.builtin_language().code(),
            Some(datazen_ui_api::DocsSectionId::Workflows.as_str()),
        );
        if let Err(error) = tx.open_url(&url) {
            self.workflow_feedback = format!("Error: {error}");
        }
    }

    /// Native rows use the persisted ID; legacy rows use the display name.
    /// Accept a menu only when this row maps to one current saved ID; names
    /// are never passed to the exact-delete port or used as a substitute.
    fn saved_workflow_menu_target(&self, row_key: &str) -> Result<Option<String>, ()> {
        let mut visible = self.workflow_list.iter().filter(|row| row.id == row_key);
        let row = visible.next().ok_or(())?;
        if visible.next().is_some() {
            return Err(());
        }
        match self.desktop.native_workflow_list() {
            Ok(records) => {
                let id = row
                    .saved_id
                    .as_ref()
                    .filter(|id| !id.is_empty())
                    .ok_or(())?;
                let mut exact = records.iter().filter(|record| &record.id == id);
                let target = exact.next().ok_or(())?;
                if id != row_key || target.name != row.name || exact.next().is_some() {
                    return Err(());
                }
                Ok(Some(id.clone()))
            }
            Err(error)
                if row.saved_id.is_none() && error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED =>
            {
                Ok(None)
            }
            Err(_) => Err(()),
        }
    }

    pub fn open_workflow_context_menu(&mut self, workflow_id: &str, point: PointerPress) {
        self.workflow_context_menu = None;
        if self.active != crate::types::Section::Workflows
            || self.workflow_side_tab != WorkflowSideTab::Workflows
        {
            return;
        }
        let Ok(saved_id) = self.saved_workflow_menu_target(workflow_id) else {
            return;
        };
        self.workflow_context_menu = Some(WorkflowContextMenuRequest {
            workflow_id: workflow_id.to_owned(),
            saved_id,
            point: (point.x, point.y),
            lease: std::rc::Rc::new(()),
        });
    }

    fn owns_workflow_context_menu(&self, lease: &std::rc::Rc<()>) -> bool {
        self.workflow_context_menu
            .as_ref()
            .is_some_and(|request| std::rc::Rc::ptr_eq(&request.lease, lease))
    }

    pub(crate) fn dismiss_workflow_context_menu(&mut self, lease: &std::rc::Rc<()>) {
        if self.owns_workflow_context_menu(lease) {
            self.workflow_context_menu = None;
        }
    }

    pub(crate) fn choose_workflow_context_action(
        &mut self,
        row_key: &str,
        lease: &std::rc::Rc<()>,
        action: WorkflowRowMenuAction,
        tx: &mut Tx,
    ) {
        if !self.owns_workflow_context_menu(lease) {
            return;
        }
        let Some(request) = self.workflow_context_menu.take() else {
            return;
        };
        if self.active != crate::types::Section::Workflows
            || self.workflow_side_tab != WorkflowSideTab::Workflows
            || request.workflow_id != row_key
            || self.saved_workflow_menu_target(row_key) != Ok(request.saved_id.clone())
        {
            return;
        }
        let Some(row) = self
            .workflow_list
            .iter()
            .find(|row| row.id == row_key)
            .cloned()
        else {
            return;
        };
        match action {
            WorkflowRowMenuAction::Open => self.select_workflow_list_item(&row),
            WorkflowRowMenuAction::CopyName => tx.copy(row.name),
            WorkflowRowMenuAction::Delete => {
                let Some(saved_id) = request.saved_id else {
                    return;
                };
                self.ask_workflow_delete_kind(WorkflowConfirmKind::DeleteSavedWorkflow {
                    row_key: row_key.to_owned(),
                    saved_id,
                });
            }
        }
    }
}

#[cfg(test)]
mod context_menu_tests {
    use super::*;

    #[test]
    fn native_create_keeps_ordered_variables_and_scope_and_never_retries_duplicate_through_legacy_save(
    ) {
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

            fn commit_cells(
                &mut self,
                _: &str,
                _: &[(u32, String, String)],
            ) -> Result<u32, String> {
                panic!("create cannot write a table")
            }
        }

        impl datazen_ui_api::ports::WorkflowPort for Adapter {
            fn native_workflow_list(
                &self,
            ) -> Result<Vec<datazen_ui_api::WorkflowListItem>, String> {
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

            fn preview_native_workflow_create(
                &self,
                input: CreateInput,
            ) -> Result<Document, Error> {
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
        let mut state = AppState::default();
        state.desktop = Box::new(Adapter::default());
        state.fetch_workflow_list();
        for id in ["peer-a", "peer-b"] {
            assert_eq!(state.saved_workflow_menu_target(id), Ok(Some(id.into())));
        }
        assert_eq!(state.saved_workflow_menu_target("same"), Err(()));
        state.open_workflow_edit_panel(None);
        state.workflow_draft.id = TextEdit::new("peer-a");
        state.workflow_draft.name = TextEdit::new("same");
        state.workflow_draft.connection = Some("default-profile".into());
        state.workflow_draft.steps[0].sql = TextEdit::new("SELECT 1");
        state.workflow_draft.steps[0].database = Some("archive".into());
        state.workflow_draft.variables = expected_variables()
            .into_iter()
            .map(|variable| WorkflowVariableDraft {
                name: TextEdit::new(variable.name),
                var_type: variable.kind,
                description: TextEdit::new(variable.description),
                required: variable.required,
            })
            .collect();

        state.set_workflow_editor_mode(WorkflowEditorMode::Yaml);
        assert_eq!(state.workflow_editor_mode, WorkflowEditorMode::Yaml);
        assert_eq!(state.workflow_yaml.doc(), YAML);
        state.workflow_yaml = SqlEditor::from_doc(BAD_YAML);
        state.set_workflow_editor_mode(WorkflowEditorMode::Visual);
        assert_eq!(state.workflow_editor_mode, WorkflowEditorMode::Yaml);
        assert_eq!(state.workflow_yaml.doc(), BAD_YAML);
        assert_eq!(state.saved_edit_feedback, Some(Err(Error::Invalid)));

        state.workflow_yaml = SqlEditor::from_doc(YAML);
        state.set_workflow_editor_mode(WorkflowEditorMode::Visual);
        assert_eq!(state.workflow_editor_mode, WorkflowEditorMode::Visual);
        assert_eq!(state.saved_edit_feedback, None);
        state.save_workflow_edit_panel();
        assert!(state.creating_native_workflow());
        assert_eq!(state.saved_edit_feedback, Some(Err(Error::DuplicateId)));
        assert_eq!(state.workflow_draft.id.text, "peer-a");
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
}

#[cfg(test)]
mod visual_mount_lifecycle_tests {
    use crate::state_def::AppState;
    use crate::types::Section;
    use crate::views::workflow_form::WorkflowQueryStepOwner;

    #[test]
    fn visual_step_ownership_is_not_restored_on_panel_or_rail_return() {
        let mut state = AppState::default();
        state.select(Section::Workflows);
        state.open_workflow_edit_panel(None);
        let original = state.workflow_active_panel.clone().unwrap();
        let first = WorkflowQueryStepOwner::capture(&state.workflow_draft, 0).unwrap();
        state.open_workflow_edit_panel(Some("other"));
        assert!(!first.owns(&state.workflow_draft));
        state.close_edit_panel();
        assert_eq!(
            state.workflow_active_panel.as_deref(),
            Some(original.as_str())
        );
        assert!(!first.owns(&state.workflow_draft));

        let rail = WorkflowQueryStepOwner::capture(&state.workflow_draft, 0).unwrap();
        state.select(Section::Connections);
        state.select(Section::Workflows);
        assert!(!rail.owns(&state.workflow_draft));

        let settings = WorkflowQueryStepOwner::capture(&state.workflow_draft, 0).unwrap();
        state.open_settings(None);
        state.leave_settings();
        assert_eq!(state.active, Section::Workflows);
        assert!(!settings.owns(&state.workflow_draft));

        let canceled = WorkflowQueryStepOwner::capture(&state.workflow_draft, 0).unwrap();
        state.close_edit_panel();
        state.open_workflow_edit_panel(None);
        assert!(!canceled.owns(&state.workflow_draft));
    }
}
