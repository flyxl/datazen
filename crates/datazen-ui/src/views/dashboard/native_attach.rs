use crate::ui::prelude::*;

use datazen_ui_api::{
    ChartConfig, NativeQueryArtifact, NativeWorkflowDashboardBindError,
    NativeWorkflowDashboardTarget,
};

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
            && state.query.active_editor.results.selected == Some(self.result_id)
            && state.effective_result_view() == ResultView::Chart
            && state.query.query_loading.is_none()
            && state.query.active_editor.results.tabs.iter().any(|tab| {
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
}

impl AppState {
    pub fn open_add_to_dashboard(&mut self) {
        if self.active != Section::Workflows || self.workflow.workflow_add_dashboard.dialog.open {
            return;
        }
        let Some(run) = self
            .workflow.active_workflow_run_panel()
            .filter(|run| !self.workflow_panel_is_running(&run.id))
        else {
            return;
        };
        if !run.result.as_ref().is_some_and(|report| report.success) {
            return;
        }
        let Some((workflow_id, run_id)) = run.saved_id.as_ref().zip(run.history_run_id.as_ref()) else {
            self.begin_dashboard_attach();
            self.fail_dashboard_attach("dashboard.nativeAttachNoCapture");
            return;
        };
        self.workflow.workflow_add_dashboard.run = Some(SuccessfulRun {
            panel_id: run.id.clone(),
            workflow_id: workflow_id.clone(),
            run_id: run_id.clone(),
        });
        self.load_dashboard_attach_choices();
    }

    fn open_query_dashboard(&mut self, source: QueryAttachment) {
        if self.workflow.workflow_add_dashboard.dialog.open || !source.is_current(self) {
            return;
        }
        self.workflow.workflow_add_dashboard.query = Some(source);
        self.load_dashboard_attach_choices();
    }

    fn load_dashboard_attach_choices(&mut self) {
        self.begin_dashboard_attach();
        match self.desktop.list_native_dashboard_boards() {
            Ok(boards) => {
                let dialog = &mut self.workflow.workflow_add_dashboard.dialog;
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
            self.workflow.workflow_add_dashboard.dialog.begin_open();
        });
    }

    pub fn close_add_to_dashboard(&mut self) {
        self.workflow.workflow_add_dashboard.dialog.close();
        self.workflow.workflow_add_dashboard.run = None;
        self.workflow.workflow_add_dashboard.query = None;
    }

    fn fail_dashboard_attach(&mut self, error: &'static str) {
        self.workflow.workflow_add_dashboard.dialog.loading = false;
        self.workflow.workflow_add_dashboard.dialog.error = Some(error);
        self.workflow.workflow_add_dashboard.dialog.close_picker();
    }

    fn confirm_dashboard_attach(&mut self, choice: AddToDashboardTarget) {
        let dialog = &self.workflow.workflow_add_dashboard.dialog;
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
        if let Some(query) = self.workflow.workflow_add_dashboard.query.take() {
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
        let captured = self.workflow.workflow_add_dashboard.run.take();
        let Some(captured) = captured.filter(|captured| {
            self.workflow.active_workflow_run_panel().is_some_and(|run| {
                run.id == captured.panel_id
                    && !self.workflow_panel_is_running(&run.id)
                    && run.saved_id.as_ref() == Some(&captured.workflow_id)
                    && run.history_run_id.as_ref() == Some(&captured.run_id)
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
    state.workflow.workflow_add_dashboard.dialog.open
        && matches!(state.active, Section::Workflows | Section::Workspace)
}

pub(crate) fn query_trigger(
    state: &AppState,
    config: &crate::components::chart::chart_canvas::ChartConfig,
    dark: bool,
) -> Option<El> {
    let pane = state.tabs.selected()?;
    let result_id = state.query.active_editor.results.selected?;
    let result = state.query.active_editor.results.tabs.iter().find(|tab| tab.id == result_id)?;
    let source = QueryAttachment {
        pane_id: pane.id,
        result_id,
        artifact: result.artifact.clone()?,
        title: pane.title.clone(),
        config: super::query_result_chart::new_chart_config(config.clone()),
    };
    if !source.is_current(state) || config.y_axes.is_empty() {
        return None;
    }
    const KEY: &str = "query-add-to-dashboard";
    let on_press = source.clone();
    Some(focused_enter(
        button::small(t("query.addToDashboard"), ButtonVariant::Ghost)
            .icon(&ICON_GAUGE)
            .on_press(move |state: &mut AppState| state.open_query_dashboard(on_press.clone()))
            .build_keyed(kit(dark), KEY),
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
    AddToDashboardDialog::<AppState>::new(key, &state.workflow.workflow_add_dashboard.dialog)
        .on_close(AppState::close_add_to_dashboard)
        .on_select(|state, id| state.workflow.workflow_add_dashboard.dialog.select(&id))
        .on_begin_new(|state, epoch| {
            active(state)
                && state
                    .workflow.workflow_add_dashboard
                    .dialog
                    .begin_create_new_at(epoch)
        })
        .on_back_existing(|state| state.workflow.workflow_add_dashboard.dialog.back_to_existing())
        .on_toggle_picker(|state| state.workflow.workflow_add_dashboard.dialog.toggle_picker())
        .on_close_picker(|state| state.workflow.workflow_add_dashboard.dialog.close_picker())
        .on_edit_name(|state| &mut state.workflow.workflow_add_dashboard.dialog.new_name)
        .on_confirm(AppState::confirm_dashboard_attach)
        .build(dark, layer);
}

#[cfg(test)]
#[path = "native_attach_focus_tests.rs"]
mod focus_tests;

#[cfg(test)]
#[path = "native_attach_owner_tests.rs"]
mod owner_tests;
