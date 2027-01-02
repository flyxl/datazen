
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
    fn activate_workflow_panel(&mut self, next: Option<String>) {
        if self.workflow.workflow_active_panel == next {
            return;
        }
        self.retire_workflow_report_read();
        self.retire_workflow_csv_picker();
        self.retire_workflow_editor_mount();
        self.workflow.workflow_chart_axis_open.clear();
        let had_detail = self
            .active_workflow_panel()
            .and_then(WorkflowPanel::execution_result)
            .zip(self.workflow.workflow_active_step)
            .is_some_and(|(result, index)| result.steps.get(index).is_some());
        let next_can_show_detail = next
            .as_deref()
            .and_then(|id| self.workflow.workflow_panels.iter().find(|panel| panel.id() == id))
            .and_then(WorkflowPanel::execution_result)
            .is_some_and(|result| !result.steps.is_empty());
        if had_detail && !next_can_show_detail {
            self.workflow.workflow_chart_steps.clear();
            self.workflow.workflow_chart_axes_collapsed = false;
            *self.workflow.workflow_chart_renderers.get_mut() = None;
        }
        self.workflow.workflow_active_panel = next;
        self.retire_workflow_editor_mount();
        self.reset_workflow_form_caches();
    }


    pub fn fetch_workflow_list(&mut self) {
        if self.workflow.workflow_list_loading {
            return;
        }
        let Some(generation) = self.workflow.workflow_list_generation.checked_add(1) else {
            self.workflow.workflow_store_error = Some("Workflow inventory generation exhausted.".into());
            return;
        };
        self.workflow.workflow_context_menu = None;
        self.workflow.workflow_list_generation = generation;
        self.workflow.workflow_list_loading = true;
        if self.workflow.workflow_store_error.is_some() && self.workflow.workflow_store_error == self.workflow.workflow_operation_error {
            self.workflow.workflow_operation_error = None;
        }
        self.workflow.workflow_store_error = None;
        if self.desktop.begin_workflow_inventory(generation) {
            return;
        }
        if self.desktop.workflow_read_only() {
            self.finish_workflow_inventory(generation, Err(datazen_ui_api::DESKTOP_NOT_IMPLEMENTED.into()));
            return;
        }
        let list = match self.desktop.native_workflow_list() {
            Ok(flows) => Ok(flows.into_iter().map(WorkflowListItem::from_native).collect()),
            Err(error) if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED => self
                .host_workflows()
                .map(|flows| flows.iter().map(WorkflowListItem::from_workflow).collect()),
            Err(error) => Err(error),
        };
        self.finish_workflow_inventory_rows(generation, list, std::convert::identity);
    }

    pub(crate) fn finish_workflow_inventory(
        &mut self, generation: u64, result: Result<Vec<datazen_ui_api::WorkflowListItem>, String>,
    ) {
        self.finish_workflow_inventory_rows(generation, result, |flows| {
            flows.into_iter().map(WorkflowListItem::from_native).collect()
        });
    }

    fn finish_workflow_inventory_rows<Rows>(
        &mut self,
        generation: u64,
        result: Result<Rows, String>,
        project: impl FnOnce(Rows) -> Rc<[WorkflowListItem]>,
    ) {
        if !self.workflow.workflow_list_loading || self.workflow.workflow_list_generation != generation {
            return;
        }
        self.workflow.workflow_list_loading = false;
        let rerun = std::mem::take(&mut self.workflow.workflow_list_refresh_again);
        if rerun && result.is_ok() {
            self.fetch_workflow_list();
            return;
        }
        match result {
            Ok(rows) => self.workflow.workflow_list = project(rows),
            Err(error) => {
                self.workflow.workflow_list = Rc::default();
                if self.desktop.workflow_read_only() {
                    self.retire_workflow_history_read();
                    self.workflow.workflow_history_read.failed = true;
                    self.workflow.workflow_history_items.clear();
                    self.workflow.workflow_panels.clear();
                    self.activate_workflow_panel(None);
                    self.workflow.workflow_active_step = None;
                    self.workflow.workflow_variable_select = None;
                }
                self.workflow.workflow_store_error = Some(error.clone());
                self.workflow.workflow_operation_error = Some(error);
            }
        }
        if rerun {
            self.fetch_workflow_list();
        }
    }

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
            Err(_) => return,
        };
        self.replace_workflow_connection_options(options);
    }

    pub(crate) fn update_workflow_connections_from_inventory(&mut self, refresh_commands: bool) {
        if let Some(profiles) = self.desktop_connections.as_deref() {
            let options = workflow_connection_options(profiles.iter().cloned());
            if refresh_commands || options != self.workflow.workflow_form_connections {
                self.replace_workflow_connection_options(options);
            }
        }
    }

    fn replace_workflow_connection_options(&mut self, options: Vec<WorkflowConnectionOption>) {
        let mut by_driver = std::collections::BTreeMap::new();
        self.workflow.workflow_form_commands = options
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
        self.workflow.workflow_form_connections = options;
    }

    pub(crate) fn workflow_command_definitions(
        &self,
        connection_id: &str,
    ) -> &[datazen_ui_api::DriverCommandDefinition] {
        self.workflow.workflow_form_commands
            .get(connection_id)
            .map_or(&[], |catalog| catalog.as_ref())
    }

    pub fn reload_workflows(&mut self) {
        if self.workflow.workflow_list_loading {
            self.workflow.workflow_list_refresh_again = true;
        } else {
            self.fetch_workflow_list();
        }
    }


    fn next_workflow_panel_id(&mut self, prefix: &str) -> String {
        self.workflow.workflow_panel_counter += 1;
        format!("{prefix}-{}", self.workflow.workflow_panel_counter)
    }

    fn active_workflow_panel_slot(&self) -> Option<(usize, &WorkflowPanel)> {
        let id = self.workflow.workflow_active_panel.as_deref()?;
        self.workflow.workflow_panels
            .iter()
            .enumerate()
            .find(|(_, panel)| panel.id() == id)
    }

    pub fn active_workflow_panel(&self) -> Option<&WorkflowPanel> {
        self.active_workflow_panel_slot().map(|(_, panel)| panel)
    }

    pub fn active_workflow_run_panel(&self) -> Option<&WorkflowRunPanel> {
        match self.active_workflow_panel() {
            Some(WorkflowPanel::Run(run)) => Some(run),
            _ => None,
        }
    }

    fn open_workflow_run_panel(&mut self, workflow: &WorkflowListItem) {
        if let Some(existing) = self.workflow.workflow_panels.iter().find(|panel| {
            matches!(panel, WorkflowPanel::Run(run) if run.workflow_id == workflow.id
                && run.saved_id == workflow.saved_id)
        }) {
            self.activate_workflow_panel(Some(existing.id().to_owned()));
            return;
        }
        let id = self.next_workflow_panel_id("wf");
        if workflow.saved_id.as_ref().is_some_and(String::is_empty) {
            self.workflow.workflow_operation_error = Some("The selected workflow has no saved ID.".into());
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
        self.workflow.workflow_panels.push(WorkflowPanel::Run(run));
        let active = self
            .workflow.workflow_panels
            .last()
            .map(|panel| panel.id().to_owned());
        self.activate_workflow_panel(active);
        self.workflow.workflow_active_step = None;
        self.workflow.workflow_runs.clear_latest();
    }

    pub(crate) fn select_rendered_workflow_row(
        &mut self,
        mounted: &std::rc::Weak<[WorkflowListItem]>,
        ordinal: usize,
    ) {
        let Some(rows) = mounted.upgrade().filter(|rows| {
            self.active == crate::types::Section::Workflows
                && self.workflow.workflow_side_tab == WorkflowSideTab::Workflows
                && Rc::ptr_eq(rows, &self.workflow.workflow_list)
        }) else {
            return;
        };
        if let Some(row) = rows.get(ordinal) {
            self.select_workflow_list_item(row);
        }
    }

    pub fn select_workflow_list_item(&mut self, workflow: &WorkflowListItem) {
        if self.desktop.workflow_read_only()
            && (self.workflow.workflow_list_loading || !self.workflow.workflow_list.iter().any(|row| std::ptr::eq(row, workflow)))
        {
            return;
        }
        self.workflow.workflow_variable_select = None;
        self.open_workflow_run_panel(workflow);
    }

    pub fn open_workflow_ai_create_panel(&mut self) {
        if self.desktop.workflow_read_only() {
            return;
        }
        if let Some(existing) = self
            .workflow.workflow_panels
            .iter()
            .find(|panel| matches!(panel, WorkflowPanel::AiCreate { .. }))
        {
            self.activate_workflow_panel(Some(existing.id().to_owned()));
            return;
        }
        let id = self.next_workflow_panel_id("ai");
        self.workflow.workflow_panels
            .push(WorkflowPanel::AiCreate { id: id.clone() });
        self.activate_workflow_panel(Some(id));
    }

    pub fn open_workflow_history_detail(&mut self, history_id: &str, name: &str) {
        if self.desktop.workflow_read_only() {
            if self.desktop.supports_workflow_history_read() {
                self.request_workflow_history_report(history_id, name);
            }
            return;
        }
        self.retire_workflow_csv_picker();
        if let Some(existing) = self
            .workflow.workflow_panels
            .iter()
            .find(|panel| matches!(panel, WorkflowPanel::History(history) if history.history_id == history_id))
        {
            let reseed = existing
                .execution_result()
                .and_then(|result| first_shown_index(result.steps.len(), self.workflow_step_order()));
            self.activate_workflow_panel(Some(existing.id().to_owned()));
            self.workflow.workflow_active_step = reseed;
            return;
        }
        let (created_at, result) = match self.desktop.get_native_workflow_history(history_id) {
            Ok(Some(run)) => (run.created_at, run.result),
            Ok(None) => {
                self.workflow.workflow_feedback = format!("history entry not found: {history_id}");
                return;
            }
            Err(error) if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED => {
                let Some(item) = self
                    .workflow.workflow_history_items
                    .iter()
                    .find(|item| item.id == history_id)
                else {
                    self.workflow.workflow_feedback = format!("history entry not found: {history_id}");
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
                self.workflow.workflow_operation_error = Some(error);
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
        if let Some(WorkflowPanel::History(panel)) = self.workflow.workflow_panels.iter_mut().find(|panel|
            matches!(panel, WorkflowPanel::History(history) if history.history_id == history_id))
        {
            panel.created_at = created_at;
            panel.workflow_name = name.to_owned();
            panel.result = result;
            let id = panel.id.clone();
            self.activate_workflow_panel(Some(id));
            self.workflow.workflow_active_step = first;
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
        self.workflow.workflow_panels.push(WorkflowPanel::History(panel));
        self.activate_workflow_panel(Some(active));
        self.workflow.workflow_active_step = first;
    }

    pub fn close_workflow_panel(&mut self, panel_id: &str) {
        let Some(index) = self
            .workflow.workflow_panels
            .iter()
            .position(|panel| panel.id() == panel_id)
        else {
            return;
        };
        let was_active = self.workflow.workflow_active_panel.as_deref() == Some(panel_id);
        self.workflow.workflow_panels.remove(index);
        self.workflow.workflow_runs.retire_panel(panel_id);
        if was_active {
            let neighbour = self
                .workflow.workflow_panels
                .get(index.min(self.workflow.workflow_panels.len().saturating_sub(1)))
                .map(|panel| panel.id().to_owned())
                .or_else(|| {
                    self.workflow.workflow_panels
                        .last()
                        .map(|panel| panel.id().to_owned())
                });
            self.activate_workflow_panel(neighbour);
            self.workflow.workflow_variable_select = None;
            self.workflow.workflow_chart_steps.retain(|_, view| view.reset_presentation());
        }
    }

    pub fn select_workflow_panel(&mut self, panel_id: &str) {
        self.retire_workflow_csv_picker();
        self.activate_workflow_panel(Some(panel_id.to_owned()));
        self.workflow.workflow_variable_select = None;
        self.workflow.workflow_active_step = self
            .workflow.workflow_panels
            .iter()
            .find(|panel| panel.id() == panel_id)
            .and_then(|panel| panel.execution_result())
            .and_then(|result| first_shown_index(result.steps.len(), self.workflow_step_order()));
    }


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
            self.workflow.workflow_operation_error =
                Some("The selected workflow has no verified saved ID.".into());
            return;
        }
        match crate::schema_workflows_state::workflow_run_variables(&run.variables) {
            Ok(variables) => self.start_workflow_run(slot, variables),
            Err(error) => self.workflow.workflow_operation_error = Some(error),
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
        if let Some(panel_id) = self.workflow.workflow_active_panel.clone() {
            *self.edit_workflow_variable(&panel_id, name) = TextEdit::new(value);
        }
    }

    pub(crate) fn edit_workflow_variable(&mut self, panel_id: &str, name: &str) -> &mut TextEdit {
        self.workflow.workflow_panels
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


    pub fn ask_workflow_delete(&mut self, workflow_id: &str) {
        self.ask_workflow_delete_kind(WorkflowConfirmKind::DeleteWorkflow(workflow_id.to_owned()));
    }

    pub(crate) fn ask_workflow_row_delete(&mut self, row_key: &str, expected_id: Option<&str>) {
        if self.active != crate::types::Section::Workflows
            || self.workflow.workflow_side_tab != WorkflowSideTab::Workflows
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
            Ok(None) if expected_id.is_none() => self.ask_workflow_delete(row_key),
            _ => self.report_unavailable_workflow_for_delete(),
        }
    }

    fn report_unavailable_workflow_for_delete(&mut self) {
        self.workflow.workflow_operation_error =
            Some(crate::i18n::with_language(self.builtin_language(), || {
                t("workflows.operationFailed")
                    .replace("{error}", t("workflow.deleteTargetUnavailable"))
            }));
    }

    pub(crate) fn ask_workflow_delete_kind(&mut self, kind: WorkflowConfirmKind) {
        if self.desktop.workflow_read_only() {
            return;
        }
        self.workflow.workflow_confirm_request = Some(WorkflowConfirmRequest {
            kind,
            title: t("workflows.delete").to_owned(),
            message: t("workflows.deleteConfirm").to_owned(),
        });
        self.workflow.workflow_confirm_epoch = self.workflow.workflow_confirm_epoch.wrapping_add(1);
    }

    pub fn ask_workflow_history_clear(&mut self) {
        self.ask_workflow_history_clear_from(HistorySurface::Standalone);
    }

    pub(crate) fn ask_workflow_history_clear_from(&mut self, surface: HistorySurface) {
        if self.desktop.workflow_read_only() || !surface.is_current(self) || self.workflow.workflow_confirm_request.is_some() {
            return;
        }
        self.workflow.workflow_confirm_request = Some(WorkflowConfirmRequest {
            kind: WorkflowConfirmKind::ClearHistory(surface),
            title: t("workflows.history.clear").to_owned(),
            message: t("workflows.history.clearConfirm").to_owned(),
        });
        self.workflow.workflow_confirm_epoch = self.workflow.workflow_confirm_epoch.wrapping_add(1);
    }

    pub fn answer_workflow_confirm(&mut self, ok: bool) {
        let Some(request) = self.workflow.workflow_confirm_request.take() else {
            return;
        };
        if !ok || self.desktop.workflow_read_only() {
            return;
        }
        match request.kind {
            WorkflowConfirmKind::DeleteWorkflow(workflow_id) => {
                if let Err(error) = self.delete_workflow(&workflow_id) {
                    self.workflow.workflow_operation_error =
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
                        self.workflow.workflow_operation_error = None;
                        self.workflow_deleted(&row_key);
                    }
                    Err(error) => {
                        self.workflow.workflow_operation_error =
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

    pub fn delete_workflow(&mut self, workflow_id: &str) -> Result<(), String> {
        self.desktop.delete_visible_workflow(workflow_id)?;
        self.workflow.workflow_operation_error = None;
        self.workflow_deleted(workflow_id);
        Ok(())
    }

    pub fn workflow_deleted(&mut self, workflow_id: &str) {
        let runs = &mut self.workflow.workflow_runs;
        self.workflow.workflow_panels.retain(|panel| {
            let keep = !matches!(panel, WorkflowPanel::Run(run) if run.workflow_id == workflow_id);
            if !keep {
                runs.retire_panel(panel.id());
            }
            keep
        });
        if self.workflow.workflow_active_panel
            .as_deref()
            .is_some_and(|id| self.workflow.workflow_panels.iter().all(|panel| panel.id() != id))
        {
            self.activate_workflow_panel(
                self.workflow.workflow_panels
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
                self.workflow.workflow_operation_error = None;
                self.workflow_history_loaded(rows.into_iter().map(HistoryListItem::from).collect());
            }
            Err(error) if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED => {}
            Err(error) => self.workflow.workflow_operation_error = Some(error),
        }
    }

    pub fn workflow_history_loaded(&mut self, items: Vec<HistoryListItem>) {
        self.workflow.workflow_history_items = items;
    }

    pub fn workflow_history_cleared(&mut self) {
        self.workflow.workflow_history_items.clear();
    }


    pub fn set_workflow_side_tab(&mut self, tab: WorkflowSideTab) {
        if !self.desktop.supports_workflow_history_read() && tab == WorkflowSideTab::History {
            return;
        }
        if self.workflow.workflow_side_tab != tab {
            self.retire_workflow_history_read();
        }
        self.workflow.workflow_context_menu = None;
        self.workflow.workflow_side_tab = tab;
        if tab == WorkflowSideTab::History {
            self.load_workflow_history();
        } else if self.desktop.workflow_read_only() && self.workflow.workflow_history_read.failed {
            self.fetch_workflow_list();
        }
    }

    pub fn workflow_step_order(&self) -> WorkflowStepOrder {
        match self.desktop.read_workflow_step_result_order() {
            Ok(order) => order,
            Err(error) if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED => {
                self.workflow.workflow_session_step_order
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
                match self.desktop.read_workflow_step_result_order() {
                    Err(error) if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED => {
                        self.workflow.workflow_session_step_order = order;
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
        self.workflow.workflow_step_order_error = self.save_workflow_step_order(order).err();
    }

    pub fn set_workflow_active_step(&mut self, index: usize) {
        self.retire_workflow_csv_picker();
        self.workflow.workflow_active_step = Some(index);
    }

    pub fn dismiss_workflow_operation_error(&mut self) {
        self.workflow.workflow_operation_error = None;
    }

    pub fn open_workflow_dir(&mut self) {
        self.workflow.workflow_feedback =
            "opening the workflows directory needs the desktop host; the open-dir use case is \
             not wired into this Rune build yet"
                .to_owned();
    }

    pub fn open_workflow_docs(&mut self, tx: &mut rune::Tx) {
        let url = datazen_ui_api::build_docs_url(
            self.builtin_language().code(),
            Some(datazen_ui_api::DocsSectionId::Workflows.as_str()),
        );
        if let Err(error) = tx.open_url(&url) {
            self.workflow.workflow_feedback = format!("Error: {error}");
        }
    }

    fn saved_workflow_menu_target(&self, row_key: &str) -> Result<Option<String>, ()> {
        let mut visible = self.workflow.workflow_list.iter().filter(|row| row.id == row_key);
        let row = visible.next().ok_or(())?;
        if visible.next().is_some() {
            return Err(());
        }
        if self.desktop.workflow_read_only() {
            if self.workflow.workflow_list_loading { return Err(()); }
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
        self.workflow.workflow_context_menu = None;
        if self.active != crate::types::Section::Workflows
            || self.workflow.workflow_side_tab != WorkflowSideTab::Workflows
        {
            return;
        }
        let Ok(saved_id) = self.saved_workflow_menu_target(workflow_id) else {
            return;
        };
        self.workflow.workflow_context_menu = Some(WorkflowContextMenuRequest {
            workflow_id: workflow_id.to_owned(),
            saved_id,
            point: (point.x, point.y),
            lease: std::rc::Rc::new(()),
        });
    }

    fn owns_workflow_context_menu(&self, lease: &std::rc::Rc<()>) -> bool {
        self.workflow.workflow_context_menu
            .as_ref()
            .is_some_and(|request| std::rc::Rc::ptr_eq(&request.lease, lease))
    }

    pub(crate) fn dismiss_workflow_context_menu(&mut self, lease: &std::rc::Rc<()>) {
        if self.owns_workflow_context_menu(lease) {
            self.workflow.workflow_context_menu = None;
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
        let Some(request) = self.workflow.workflow_context_menu.take() else {
            return;
        };
        if self.active != crate::types::Section::Workflows
            || self.workflow.workflow_side_tab != WorkflowSideTab::Workflows
            || request.workflow_id != row_key
            || self.saved_workflow_menu_target(row_key) != Ok(request.saved_id.clone())
        {
            return;
        }
        let rows = Rc::clone(&self.workflow.workflow_list);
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
