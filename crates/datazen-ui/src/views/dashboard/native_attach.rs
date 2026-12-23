//! Live Workflow → Dashboard dialog/controller. Confirm binds identity, not
//! SQL or a draft. Bind the exact successful run already retained by the
//! Workflow history store; no reruns and no copied row payload.
use std::collections::BTreeMap;

use datazen_ui_api::{
    ChartConfig, NativeQueryArtifact, NativeWorkflowDashboardBindError,
    NativeWorkflowDashboardTarget,
};
use rune::El;
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::{
    i18n::t,
    icons::ICON_GAUGE,
    types::ResultView,
    ui::{dialog::focused_enter, kit::kit},
};

use super::add_to_dashboard_dialog::{
    AddToDashboardDialog, AddToDashboardState, AddToDashboardTarget, DashboardOptionVm,
};
use crate::{state_def::AppState, types::Section};

struct SuccessfulRun {
    panel_id: String,
    workflow_id: String,
    run_id: String,
}

#[derive(Clone)]
struct QueryAttachment {
    pane_id: u32,
    result_id: u32,
    artifact: NativeQueryArtifact,
    title: String,
    config: ChartConfig,
}

impl QueryAttachment {
    fn is_current(&self, state: &AppState) -> bool {
        state.active == Section::Workspace
            && crate::views::query_selected(state)
            && state
                .tabs
                .selected()
                .is_some_and(|pane| pane.id == self.pane_id)
            && state.selected_query_result == Some(self.result_id)
            && state.effective_result_view() == ResultView::Chart
            && state.query_loading.is_none()
            && state.query_result_tabs.iter().any(|tab| {
                tab.id == self.result_id && tab.artifact.as_ref() == Some(&self.artifact)
            })
            && state
                .desktop
                .can_attach_native_query_dashboard(&self.artifact)
    }
}

#[derive(Default)]
pub(crate) struct AttachState {
    pub(crate) dialog: AddToDashboardState,
    run: Option<SuccessfulRun>,
    query: Option<QueryAttachment>,
    // From the actual generation-gated native job, never inferred from
    // the newest history record or from a possibly duplicate workflow name.
    provenance: BTreeMap<String, String>,
}

impl AttachState {
    pub(crate) fn set_run_provenance(&mut self, panel_id: String, run_id: Option<String>) {
        if let Some(run_id) = run_id {
            self.provenance.insert(panel_id, run_id);
        } else {
            self.provenance.remove(&panel_id);
        }
    }

    pub(crate) fn forget_panel(&mut self, panel_id: &str) {
        self.provenance.remove(panel_id);
    }
}

impl AppState {
    pub fn open_add_to_dashboard(&mut self) {
        if self.active != Section::Workflows || self.workflow_add_dashboard.dialog.open {
            return;
        }
        let Some(run) = self
            .active_workflow_run_panel()
            .filter(|run| !run.is_executing)
        else {
            return;
        };
        if !run.result.as_ref().is_some_and(|report| report.success) {
            return;
        }
        let identity = self
            .workflow_saved_panel_ids
            .get(&run.id)
            .cloned()
            .zip(self.workflow_add_dashboard.provenance.get(&run.id).cloned());
        let Some((workflow_id, run_id)) = identity else {
            self.begin_dashboard_attach();
            self.fail_dashboard_attach("dashboard.nativeAttachNoCapture");
            return;
        };
        self.workflow_add_dashboard.run = Some(SuccessfulRun {
            panel_id: run.id.clone(),
            workflow_id,
            run_id,
        });
        self.load_dashboard_attach_choices();
    }

    fn open_query_dashboard(&mut self, source: QueryAttachment) {
        if self.workflow_add_dashboard.dialog.open || !source.is_current(self) {
            return;
        }
        self.workflow_add_dashboard.query = Some(source);
        self.load_dashboard_attach_choices();
    }

    fn load_dashboard_attach_choices(&mut self) {
        self.begin_dashboard_attach();
        match self.desktop.list_native_dashboard_boards() {
            Ok(boards) => {
                let dialog = &mut self.workflow_add_dashboard.dialog;
                dialog.deliver_list(
                    boards
                        .into_iter()
                        .map(|board| DashboardOptionVm {
                            id: board.id,
                            name: board.name,
                        })
                        .collect(),
                    dialog.request_epoch,
                );
            }
            Err(_) => self.fail_dashboard_attach("dashboard.nativeCatalogError"),
        }
    }

    fn begin_dashboard_attach(&mut self) {
        crate::i18n::with_language(self.builtin_language(), || {
            self.workflow_add_dashboard.dialog.begin_open();
        });
    }

    pub fn close_add_to_dashboard(&mut self) {
        self.workflow_add_dashboard.dialog.close();
        self.workflow_add_dashboard.run = None;
        self.workflow_add_dashboard.query = None;
    }

    fn fail_dashboard_attach(&mut self, error: &'static str) {
        self.workflow_add_dashboard.dialog.loading = false;
        self.workflow_add_dashboard.dialog.error = Some(error);
        self.workflow_add_dashboard.dialog.close_picker();
    }

    fn confirm_dashboard_attach(&mut self, choice: AddToDashboardTarget) {
        let dialog = &self.workflow_add_dashboard.dialog;
        if !active(self) || !dialog.can_confirm() || choice != dialog.confirm() {
            return;
        }
        let target = match choice {
            AddToDashboardTarget::Existing { id }
                if dialog.dashboards.iter().any(|entry| entry.id == id) =>
            {
                NativeWorkflowDashboardTarget::Existing { id }
            }
            AddToDashboardTarget::Existing { .. } => {
                self.fail_dashboard_attach("dashboard.nativeAttachBoardChanged");
                return;
            }
            AddToDashboardTarget::New { name } => NativeWorkflowDashboardTarget::New { name },
        };
        if let Some(query) = self.workflow_add_dashboard.query.take() {
            if !query.is_current(self) {
                self.fail_dashboard_attach("dashboard.nativeAttachStaleQuery");
                return;
            }
            match self.desktop.bind_native_query_dashboard(
                target,
                &query.artifact,
                &query.title,
                query.config,
            ) {
                Ok(binding) => {
                    self.close_add_to_dashboard();
                    self.select_exact_dashboard(&binding.board.id);
                }
                Err(error) => {
                    use NativeWorkflowDashboardBindError::*;
                    self.fail_dashboard_attach(match error {
                        BoardNotFound | CatalogChanged => "dashboard.nativeAttachBoardChanged",
                        CaptureUnavailable => "dashboard.nativeAttachStaleQuery",
                        _ => "dashboard.nativeAttachQuerySaveError",
                    });
                }
            }
            return;
        }
        let captured = self.workflow_add_dashboard.run.take();
        let Some(captured) = captured.filter(|captured| {
            self.active_workflow_run_panel().is_some_and(|run| {
                run.id == captured.panel_id
                    && !run.is_executing
                    && self.workflow_saved_panel_ids.get(&run.id) == Some(&captured.workflow_id)
                    && self.workflow_add_dashboard.provenance.get(&run.id) == Some(&captured.run_id)
                    && run.result.as_ref().is_some_and(|report| report.success)
            })
        }) else {
            self.fail_dashboard_attach("dashboard.nativeAttachStaleRun");
            return;
        };
        match self.desktop.bind_native_workflow_dashboard(
            target,
            &captured.workflow_id,
            &captured.run_id,
        ) {
            Ok(binding) => {
                self.close_add_to_dashboard();
                self.select_exact_dashboard(&binding.board.id);
            }
            Err(error) => {
                use NativeWorkflowDashboardBindError::*;
                self.fail_dashboard_attach(match error {
                    BoardNotFound | CatalogChanged => "dashboard.nativeAttachBoardChanged",
                    WorkflowNotFound | WorkflowNotVisible => {
                        "dashboard.nativeAttachWorkflowMissing"
                    }
                    CaptureUnavailable => "dashboard.nativeAttachNoCapture",
                    _ => "dashboard.nativeAttachSaveError",
                });
            }
        }
    }
}

pub(crate) fn active(state: &AppState) -> bool {
    state.workflow_add_dashboard.dialog.open
        && matches!(state.active, Section::Workflows | Section::Workspace)
}

pub(crate) fn query_trigger(
    state: &AppState,
    config: &crate::components::chart::chart_canvas::ChartConfig,
    dark: bool,
) -> Option<El> {
    let pane = state.tabs.selected()?;
    let result_id = state.selected_query_result?;
    let result = state
        .query_result_tabs
        .iter()
        .find(|tab| tab.id == result_id)?;
    let source = QueryAttachment {
        pane_id: pane.id,
        result_id,
        artifact: result.artifact.clone()?,
        title: pane.title.clone(),
        config: super::query_result_chart::to_api_config(config),
    };
    if !source.is_current(state) || config.y_axes.is_empty() {
        return None;
    }
    const KEY: &str = "query-add-to-dashboard";
    let on_press = source.clone();
    Some(focused_enter(
        Button::new(t("query.addToDashboard"))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .icon(&ICON_GAUGE)
            .on_press(move |state: &mut AppState| state.open_query_dashboard(on_press.clone()))
            .build(kit(dark))
            .key(KEY),
        KEY.to_owned(),
        move |state: &mut AppState, _| state.open_query_dashboard(source.clone()),
    ))
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let key = if state.active == Section::Workspace {
        "query-add-dashboard-dialog"
    } else {
        "workflow-add-dashboard-dialog"
    };
    AddToDashboardDialog::<AppState>::new(key, &state.workflow_add_dashboard.dialog)
        .on_close(AppState::close_add_to_dashboard)
        .on_select(|state, id| state.workflow_add_dashboard.dialog.select(&id))
        .on_begin_new(|state, epoch| {
            active(state)
                && state
                    .workflow_add_dashboard
                    .dialog
                    .begin_create_new_at(epoch)
        })
        .on_back_existing(|state| state.workflow_add_dashboard.dialog.back_to_existing())
        .on_toggle_picker(|state| state.workflow_add_dashboard.dialog.toggle_picker())
        .on_close_picker(|state| state.workflow_add_dashboard.dialog.close_picker())
        .on_edit_name(|state| &mut state.workflow_add_dashboard.dialog.new_name)
        .on_confirm(AppState::confirm_dashboard_attach)
        .build(dark, layer);
}

#[cfg(test)]
#[path = "native_attach_focus_tests.rs"]
mod focus_tests;
