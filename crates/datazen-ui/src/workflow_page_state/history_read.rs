//! One pending request owned by the mounted, read-only Workflow History page.
use super::*;
use crate::types::Section;
use datazen_ui_api::WorkflowExecutionResult;

enum Requested {
    List,
    Report(HistoryListItem),
}

#[derive(Default)]
pub(crate) struct HistoryReadState {
    generation: u64,
    pending: Option<Requested>,
    pub(crate) failed: bool,
}

impl AppState {
    pub(crate) fn workflow_history_loading(&self) -> bool {
        self.workflow_history_read.pending.is_some()
    }

    pub(crate) fn retire_workflow_history_read(&mut self) {
        self.workflow_history_read.pending = None;
    }

    pub(super) fn retire_workflow_report_read(&mut self) {
        if matches!(self.workflow_history_read.pending, Some(Requested::Report(_))) {
            self.retire_workflow_history_read();
        }
    }

    fn workflow_history_current(&self) -> bool {
        self.active == Section::Workflows && self.workflow_side_tab == WorkflowSideTab::History
    }

    fn begin_workflow_history_read(&mut self, requested: Requested) {
        if !self.workflow_history_current() || self.workflow_history_loading() {
            return;
        }
        let Some(generation) = self.workflow_history_read.generation.checked_add(1) else {
            self.workflow_history_failed("Workflow history generation exhausted.".into());
            return;
        };
        self.workflow_history_read.generation = generation;
        self.workflow_history_read.failed = false;
        self.workflow_operation_error = None;
        let accepted = match &requested {
            Requested::List => {
                self.workflow_history_items.clear();
                self.desktop.begin_workflow_history(generation)
            }
            Requested::Report(row) => self.desktop.begin_workflow_report(generation, &row.id, &row.workflow_id),
        };
        if accepted {
            self.workflow_history_read.pending = Some(requested);
        } else {
            self.workflow_history_failed(datazen_ui_api::DESKTOP_NOT_IMPLEMENTED.into());
        }
    }

    pub(super) fn request_workflow_history_list(&mut self) {
        self.begin_workflow_history_read(Requested::List);
    }

    pub(super) fn request_workflow_history_report(&mut self, id: &str, name: &str) {
        let Some(row) = self.workflow_history_items.iter().find(|row| row.id == id && row.workflow_name == name).cloned() else {
            return;
        };
        self.begin_workflow_history_read(Requested::Report(row));
    }

    fn take_workflow_history_read(&mut self, generation: u64) -> Option<Requested> {
        if !self.workflow_history_current() || self.workflow_history_read.generation != generation {
            return None;
        }
        self.workflow_history_read.pending.take()
    }

    pub(crate) fn finish_workflow_history(
        &mut self,
        generation: u64,
        result: Result<Vec<HistoryListItem>, String>,
    ) {
        if !matches!(self.workflow_history_read.pending, Some(Requested::List))
            || !matches!(self.take_workflow_history_read(generation), Some(Requested::List))
        {
            return;
        }
        match result {
            Ok(rows) => self.workflow_history_loaded(rows),
            Err(error) => self.workflow_history_failed(error),
        }
    }

    pub(crate) fn finish_workflow_report(
        &mut self,
        generation: u64,
        result: Result<Arc<WorkflowExecutionResult>, String>,
    ) {
        if !matches!(self.workflow_history_read.pending, Some(Requested::Report(_))) {
            return;
        }
        let Some(Requested::Report(row)) = self.take_workflow_history_read(generation) else {
            return;
        };
        // The history row is immutable and the server queried exactly both
        // IDs. Never install a response for a replaced/dismissed row or a
        // different summary (including another run with the same title).
        if !self.workflow_history_items.contains(&row) {
            return;
        }
        match result {
            Ok(report) if report.success == row.success && report.total_time_ms == row.total_time_ms => {
                self.install_workflow_history_panel(&row.id, &row.workflow_name, row.created_at, report);
            }
            Ok(_) => self.workflow_history_failed("The recorded workflow report no longer matches its history row.".into()),
            Err(error) => self.workflow_history_failed(error),
        }
    }

    fn workflow_history_failed(&mut self, error: String) {
        self.workflow_history_read.failed = true;
        self.retire_workflow_history_read();
        self.workflow_history_items.clear();
        // A login-bound read may have lost authorization. Its old inventory
        // and report panels cannot masquerade as the new user's data.
        self.workflow_list = Rc::default();
        self.workflow_list_loading = false;
        self.workflow_list_refresh_again = false;
        self.workflow_context_menu = None;
        self.workflow_variable_select = None;
        self.workflow_panels.clear();
        self.activate_workflow_panel(None);
        self.workflow_active_step = None;
        self.workflow_operation_error = Some(error);
    }
}
