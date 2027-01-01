//! AppState method implementations for the workflow page port (T145) —
//! `packages/frontend/src/windows/workflow/WorkflowPage.tsx`'s state halves:
//! the panels, the run flow, the edit flow (visual/yaml), the confirm asks and
//! the seams the module docs in `views/workflow/workflow_page.rs` name. The
//! lite inline editor's state half it replaces lived in
//! `schema_workflows_state.rs` (`workflow_editing` and its three methods).
//!
//! The view halves read these through `AppState` directly; the React → Rune
//! state mapping is the table in `workflow_page.rs`'s module docs.

use std::{rc::Rc, sync::Arc};

use crate::i18n::t;
use crate::state_def::AppState;
use crate::views::page_model::{
    first_shown_index, HistorySurface, WorkflowConfirmKind, WorkflowConfirmRequest,
    WorkflowContextMenuRequest, WorkflowHistoryPanel,
    WorkflowListItem, WorkflowPanel, WorkflowRowMenuAction, WorkflowRunPanel, WorkflowSideTab,
    WorkflowStepOrder,
};
use crate::views::HistoryListItem;
use crate::views::WorkflowConnectionOption;

use datazen_ui_api::WorkspaceApi;
use rune::el::PointerPress;
use rune::{TextEdit, Tx};

mod editor;
mod history_read;
pub(crate) use history_read::HistoryReadState;

fn workflow_connection_options(
    profiles: impl IntoIterator<Item = datazen_ui_api::ConnectionProfile>,
) -> Vec<WorkflowConnectionOption> {
    profiles
        .into_iter()
        .map(|profile| WorkflowConnectionOption {
            id: profile.id,
            name: profile.name,
            database_type: profile.engine,
            database: None,
        })
        .collect()
}

impl AppState {
    /// Retire transient mount leases; editor documents stay with their tabs.
    fn activate_workflow_panel(&mut self, next: Option<String>) {
        if self.workflow_active_panel == next {
            return;
        }
        self.retire_workflow_report_read();
        self.retire_workflow_csv_picker();
        self.retire_workflow_editor_mount();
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
            self.workflow_chart_steps.clear();
            self.workflow_chart_axes_collapsed = false;
            *self.workflow_chart_renderers.get_mut() = None;
        }
        self.workflow_active_panel = next;
        self.retire_workflow_editor_mount();
        self.reset_workflow_form_caches();
    }

    // ── the mount-time halves (React's page `useEffect`) ─────────────────────

    /// React's `loadWorkflows` (the store's fetch): the host registry's lite
    /// projection becomes the page's list. The adapter answers in memory, so
    /// the loading flag's window is this call (React's `await` has no async
    /// boundary to cross here) — the store's error slot clears with the
    /// answer, the wapps fetch's shape.
    pub fn fetch_workflow_list(&mut self) {
        // Ordinary mounts coalesce; an explicit Reload reserves at most one
        // fresh request, never an unbounded queue of stale inventories.
        if self.workflow_list_loading {
            return;
        }
        let Some(generation) = self.workflow_list_generation.checked_add(1) else {
            self.workflow_store_error = Some("Workflow inventory generation exhausted.".into());
            return;
        };
        self.workflow_context_menu = None;
        self.workflow_list_generation = generation;
        self.workflow_list_loading = true;
        if self.workflow_store_error.is_some() && self.workflow_store_error == self.workflow_operation_error {
            self.workflow_operation_error = None;
        }
        self.workflow_store_error = None;
        if self.desktop.begin_workflow_inventory(generation) {
            return;
        }
        if self.desktop.workflow_read_only() {
            self.finish_workflow_inventory(generation, Err(datazen_ui_api::DESKTOP_NOT_IMPLEMENTED.into()));
            return;
        }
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
                self.workflow_list = Rc::default();
                self.workflow_store_error = Some(error.clone());
                self.workflow_operation_error = Some(error);
            }
        }
        self.workflow_list_loading = false;
    }

    pub(crate) fn finish_workflow_inventory(
        &mut self, generation: u64, result: Result<Vec<datazen_ui_api::WorkflowListItem>, String>,
    ) {
        if !self.workflow_list_loading || self.workflow_list_generation != generation {
            return;
        }
        self.workflow_list_loading = false;
        let rerun = std::mem::take(&mut self.workflow_list_refresh_again);
        if rerun && result.is_ok() {
            self.fetch_workflow_list();
            return;
        }
        match result {
            Ok(flows) => {
                self.workflow_list = flows.into_iter().map(WorkflowListItem::from_native).collect();
            }
            Err(error) => {
                // A rejected/rotated login may no longer own the last list
                // or its read-only panels. Never show them as current data.
                self.workflow_list = Rc::default();
                if self.desktop.workflow_read_only() {
                    self.retire_workflow_history_read();
                    self.workflow_history_read.failed = true;
                    self.workflow_history_items.clear();
                    self.workflow_panels.clear();
                    self.activate_workflow_panel(None);
                    self.workflow_active_step = None;
                    self.workflow_variable_select = None;
                }
                self.workflow_store_error = Some(error.clone());
                self.workflow_operation_error = Some(error);
            }
        }
        if rerun {
            self.fetch_workflow_list();
        }
    }

    /// Reload from the real connection port. Asynchronous hosts share the
    /// last successful inventory already owned by AppState; the workflow
    /// keeps only its derived form options, never a separate profile cache.
    pub fn reload_workflow_connections(&mut self) {
        if self.desktop.begin_connection_list() {
            self.update_workflow_connections_from_inventory(true);
            return;
        }
        let options = match self.desktop.list_connections() {
            Ok(profiles) => workflow_connection_options(profiles),
            Err(error)
                if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED
                    && self.demo_fallback_allowed() =>
            {
                workflow_connection_options(self.workspace.connections().iter().cloned())
            }
            Err(_) => return, // preserve the last successful form options
        };
        self.replace_workflow_connection_options(options);
    }

    pub(crate) fn update_workflow_connections_from_inventory(&mut self, refresh_commands: bool) {
        if let Some(profiles) = self.desktop_connections.as_deref() {
            let options = workflow_connection_options(profiles.iter().cloned());
            if refresh_commands || options != self.workflow_form_connections {
                self.replace_workflow_connection_options(options);
            }
        }
    }

    fn replace_workflow_connection_options(&mut self, options: Vec<WorkflowConnectionOption>) {
        let mut by_driver = std::collections::BTreeMap::new();
        self.workflow_form_commands = options
            .iter()
            .map(|connection| {
                let driver = connection.database_type.as_str();
                let catalog = by_driver.entry(driver).or_insert_with(|| {
                    self.desktop
                        .workflow_driver_command_definitions(driver)
                        .unwrap_or_default()
                        .into()
                });
                (connection.id.clone(), Rc::clone(catalog))
            })
            .collect();
        self.workflow_form_connections = options;
    }

    pub(crate) fn workflow_command_definitions(
        &self,
        connection_id: &str,
    ) -> &[datazen_ui_api::DriverCommandDefinition] {
        self.workflow_form_commands
            .get(connection_id)
            .map_or(&[], |catalog| catalog.as_ref())
    }

    /// React's `handleReload` press: `workflowReload()` (the host's dir
    /// rescan command — no adapter method, the seam) then `loadWorkflows()`.
    /// This port runs the refetch half it owns; the rescan command lands with
    /// the workflow host wiring.
    pub fn reload_workflows(&mut self) {
        if self.workflow_list_loading {
            self.workflow_list_refresh_again = true;
        } else {
            self.fetch_workflow_list();
        }
    }

    // ── the panel lifecycle ──────────────────────────────────────────────────

    /// React's `nextPanelId(prefix)` — the module-scope counter's next id.
    fn next_workflow_panel_id(&mut self, prefix: &str) -> String {
        self.workflow_panel_counter += 1;
        format!("{prefix}-{}", self.workflow_panel_counter)
    }

    fn active_workflow_panel_slot(&self) -> Option<(usize, &WorkflowPanel)> {
        let id = self.workflow_active_panel.as_deref()?;
        self.workflow_panels
            .iter()
            .enumerate()
            .find(|(_, panel)| panel.id() == id)
    }

    /// The active panel when its ID still names a live slot.
    pub fn active_workflow_panel(&self) -> Option<&WorkflowPanel> {
        self.active_workflow_panel_slot().map(|(_, panel)| panel)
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
                && run.saved_id == workflow.saved_id)
        }) {
            self.activate_workflow_panel(Some(existing.id().to_owned()));
            return;
        }
        let id = self.next_workflow_panel_id("wf");
        if workflow.saved_id.as_ref().is_some_and(String::is_empty) {
            // An invalid native identity is never converted to a demo/name job.
            self.workflow_operation_error = Some("The selected workflow has no saved ID.".into());
            return;
        }
        let mut run = WorkflowRunPanel::new(
            id,
            workflow.id.clone(),
            workflow.name.clone(),
            chrono::Local::now().to_rfc3339(),
            None,
            crate::schema_workflows_state::workflow_run_fields(&workflow.variables),
        );
        run.saved_id = workflow.saved_id.clone();
        self.workflow_panels.push(WorkflowPanel::Run(run));
        let active = self
            .workflow_panels
            .last()
            .map(|panel| panel.id().to_owned());
        self.activate_workflow_panel(active);
        self.workflow_active_step = None;
        // React's `clearWorkflowResult()` — the store's slot (the page's other
        // panels keep their own results).
        self.workflow_runs.clear_latest();
    }

    /// The current snapshot owns the mounted row ordinal, not its name.
    pub(crate) fn select_rendered_workflow_row(
        &mut self,
        mounted: &std::rc::Weak<[WorkflowListItem]>,
        ordinal: usize,
    ) {
        let Some(rows) = mounted.upgrade().filter(|rows| {
            self.active == crate::types::Section::Workflows
                && self.workflow_side_tab == WorkflowSideTab::Workflows
                && Rc::ptr_eq(rows, &self.workflow_list)
        }) else {
            return;
        };
        if let Some(row) = rows.get(ordinal) {
            self.select_workflow_list_item(row);
        }
    }

    /// Each run tab keeps its own input state when another tab is selected.
    pub fn select_workflow_list_item(&mut self, workflow: &WorkflowListItem) {
        if self.desktop.workflow_read_only()
            && (self.workflow_list_loading || !self.workflow_list.iter().any(|row| std::ptr::eq(row, workflow)))
        {
            return;
        }
        self.workflow_variable_select = None;
        self.open_workflow_run_panel(workflow);
    }

    /// React's `handleAiCreate` — the ai-create panel opens once; a second
    /// press reactivates the open one.
    pub fn open_workflow_ai_create_panel(&mut self) {
        if self.desktop.workflow_read_only() {
            return;
        }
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

    /// React's `openHistoryPanel` — a history panel for the id is reactivated
    /// (and re-seeded at the order's first step); a new one opens from the
    /// entry `workflowHistoryGet` would answer. The lean list item is the
    /// entry this build holds (the success flag and the total time — no step
    /// detail; the full entry is the history use case's seam).
    pub fn open_workflow_history_detail(&mut self, history_id: &str, name: &str) {
        if self.desktop.workflow_read_only() {
            if self.desktop.supports_workflow_history_read() {
                self.request_workflow_history_report(history_id, name);
            }
            return;
        }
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
            Ok(Some(run)) => (run.created_at, run.result),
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
                    Arc::new(crate::views::WorkflowExecutionResult {
                        success: item.success,
                        total_time_ms: item.total_time_ms,
                        steps: Vec::new(),
                        final_output: String::new(),
                        error: None,
                    }),
                )
            }
            Err(error) => {
                self.workflow_operation_error = Some(error);
                return;
            }
        };
        self.install_workflow_history_panel(history_id, name, created_at, result);
    }

    fn install_workflow_history_panel(
        &mut self, history_id: &str, name: &str, created_at: String,
        result: Arc<datazen_ui_api::WorkflowExecutionResult>,
    ) {
        let first = first_shown_index(result.steps.len(), self.workflow_step_order());
        if let Some(WorkflowPanel::History(panel)) = self.workflow_panels.iter_mut().find(|panel|
            matches!(panel, WorkflowPanel::History(history) if history.history_id == history_id))
        {
            panel.created_at = created_at;
            panel.workflow_name = name.to_owned();
            panel.result = result;
            let id = panel.id.clone();
            self.activate_workflow_panel(Some(id));
            self.workflow_active_step = first;
            return;
        }
        let id = self.next_workflow_panel_id("hist");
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
        self.workflow_panels.remove(index);
        self.workflow_runs.retire_panel(panel_id);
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
            self.workflow_chart_steps.retain(|_, view| view.reset_presentation());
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
        if self.desktop.workflow_read_only() {
            return;
        }
        self.retire_workflow_csv_picker();
        if self.workflow_run_is_pending() {
            return;
        }
        let Some((slot, WorkflowPanel::Run(run))) = self.active_workflow_panel_slot() else {
            return;
        };
        if run.saved_id.is_none()
            && !matches!(self.desktop.native_workflow_list(),
            Err(error) if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED)
        {
            self.workflow_operation_error =
                Some("The selected workflow has no verified saved ID.".into());
            return;
        }
        match crate::schema_workflows_state::workflow_run_variables(&run.variables) {
            Ok(variables) => self.start_workflow_run(slot, variables),
            Err(error) => self.workflow_operation_error = Some(error),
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
        if self.desktop.workflow_read_only() {
            return;
        }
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
        if self.desktop.workflow_read_only() || !surface.is_current(self) || self.workflow_confirm_request.is_some() {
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
        if !ok || self.desktop.workflow_read_only() {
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
        let runs = &mut self.workflow_runs;
        self.workflow_panels.retain(|panel| {
            let keep = !matches!(panel, WorkflowPanel::Run(run) if run.workflow_id == workflow_id);
            if !keep {
                runs.retire_panel(panel.id());
            }
            keep
        });
        if self.workflow_active_panel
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
        if self.desktop.workflow_read_only() {
            if self.desktop.supports_workflow_history_read() {
                self.request_workflow_history_list();
            }
            return;
        }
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
        if !self.desktop.supports_workflow_history_read() && tab == WorkflowSideTab::History {
            return;
        }
        if self.workflow_side_tab != tab {
            self.retire_workflow_history_read();
        }
        self.workflow_context_menu = None;
        self.workflow_side_tab = tab;
        if tab == WorkflowSideTab::History {
            self.load_workflow_history();
        } else if self.desktop.workflow_read_only() && self.workflow_history_read.failed {
            self.fetch_workflow_list();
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
        if self.desktop.workflow_read_only() {
            if self.workflow_list_loading { return Err(()); }
            return row.saved_id.as_ref().filter(|id| id.as_str() == row_key)
                .cloned().map(Some).ok_or(());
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
        let rows = Rc::clone(&self.workflow_list);
        let Some(row) = rows.iter().find(|row| row.id == row_key) else {
            return;
        };
        match action {
            WorkflowRowMenuAction::Open => self.select_workflow_list_item(row),
            WorkflowRowMenuAction::CopyName => tx.copy(row.name.clone()),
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
mod context_menu_tests;

#[cfg(test)]
mod visual_mount_lifecycle_tests;

#[cfg(test)]
mod row_owner_tests;

#[cfg(test)]
mod inventory_tests;
