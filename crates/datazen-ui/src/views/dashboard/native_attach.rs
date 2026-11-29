//! Live Workflow → Dashboard dialog/controller. Confirm binds identity, not
//! SQL or a draft. Bind the exact successful run already retained by the
//! Workflow history store; no reruns and no copied row payload.
use std::collections::BTreeMap;

use datazen_ui_api::{NativeWorkflowDashboardBindError, NativeWorkflowDashboardTarget};
use rune::El;

use crate::{state_def::AppState, types::Section};
use super::add_to_dashboard_dialog::{
    AddToDashboardDialog, AddToDashboardState, AddToDashboardTarget, DashboardOptionVm,
};

struct SuccessfulRun {
    panel_id: String,
    workflow_id: String,
    run_id: String,
}

#[derive(Default)]
pub(crate) struct AttachState {
    pub(crate) dialog: AddToDashboardState,
    run: Option<SuccessfulRun>,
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
        let Some(run) = self.active_workflow_run_panel().filter(|run| !run.is_executing) else {
            return;
        };
        if !run.result.as_ref().is_some_and(|report| report.success) {
            return;
        }
        let identity = self.workflow_saved_panel_ids.get(&run.id).cloned()
            .zip(self.workflow_add_dashboard.provenance.get(&run.id).cloned());
        let Some((workflow_id, run_id)) = identity else {
            self.workflow_add_dashboard.dialog.begin_open();
            self.fail_dashboard_attach("dashboard.nativeAttachNoCapture");
            return;
        };
        self.workflow_add_dashboard.run = Some(SuccessfulRun {
            panel_id: run.id.clone(),
            workflow_id,
            run_id,
        });
        self.workflow_add_dashboard.dialog.begin_open();
        match self.desktop.list_native_dashboard_boards() {
            Ok(boards) => {
                let dialog = &mut self.workflow_add_dashboard.dialog;
                dialog.deliver_list(
                    boards.into_iter().map(|board| DashboardOptionVm { id: board.id, name: board.name }).collect(),
                    dialog.request_epoch,
                );
            }
            Err(_) => self.fail_dashboard_attach("dashboard.nativeCatalogError"),
        }
    }

    pub fn close_add_to_dashboard(&mut self) {
        self.workflow_add_dashboard.dialog.close();
        self.workflow_add_dashboard.run = None;
    }

    fn fail_dashboard_attach(&mut self, error: &'static str) {
        self.workflow_add_dashboard.dialog.loading = false;
        self.workflow_add_dashboard.dialog.error = Some(error);
        self.workflow_add_dashboard.dialog.close_picker();
    }

    fn confirm_dashboard_attach(&mut self, choice: AddToDashboardTarget) {
        let dialog = &self.workflow_add_dashboard.dialog;
        if self.active != Section::Workflows || !dialog.open || !dialog.can_confirm()
            || choice != dialog.confirm() {
            return;
        }
        let target = match choice {
            AddToDashboardTarget::Existing { id } if dialog.dashboards.iter().any(|entry| entry.id == id) => {
                NativeWorkflowDashboardTarget::Existing { id }
            }
            AddToDashboardTarget::Existing { .. } => {
                self.fail_dashboard_attach("dashboard.nativeAttachBoardChanged");
                return;
            }
            AddToDashboardTarget::New { name } => NativeWorkflowDashboardTarget::New { name },
        };
        let captured = self.workflow_add_dashboard.run.take();
        let Some(captured) = captured.filter(|captured| {
            self.active_workflow_run_panel().is_some_and(|run| {
                run.id == captured.panel_id && !run.is_executing
                    && self.workflow_saved_panel_ids.get(&run.id) == Some(&captured.workflow_id)
                    && self.workflow_add_dashboard.provenance.get(&run.id) == Some(&captured.run_id)
                    && run.result.as_ref().is_some_and(|report| report.success)
            })
        }) else {
            self.fail_dashboard_attach("dashboard.nativeAttachStaleRun");
            return;
        };
        match self.desktop.bind_native_workflow_dashboard(target, &captured.workflow_id, &captured.run_id) {
            Ok(binding) => {
                self.close_add_to_dashboard();
                self.select_exact_dashboard(&binding.board.id);
            }
            Err(error) => {
                use NativeWorkflowDashboardBindError::*;
                self.fail_dashboard_attach(match error {
                    BoardNotFound | CatalogChanged => "dashboard.nativeAttachBoardChanged",
                    WorkflowNotFound | WorkflowNotVisible => "dashboard.nativeAttachWorkflowMissing",
                    CaptureUnavailable => "dashboard.nativeAttachNoCapture",
                    _ => "dashboard.nativeAttachSaveError",
                });
            }
        }
    }
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    AddToDashboardDialog::<AppState>::new("workflow-add-dashboard-dialog", &state.workflow_add_dashboard.dialog)
        .on_close(AppState::close_add_to_dashboard)
        .on_select(|state, id| state.workflow_add_dashboard.dialog.select(&id))
        .on_begin_new(|state, epoch| {
            state.active == Section::Workflows
                && state.workflow_add_dashboard.dialog.begin_create_new_at(epoch)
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
