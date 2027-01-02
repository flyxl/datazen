use super::results::{WorkflowChartExport, WorkflowStepChart};
use crate::components::chart::renderers::RendererCache;
use crate::views::workflow_page::{
    WorkflowConfirmRequest, WorkflowContextMenuRequest, WorkflowListItem, WorkflowPanel,
    WorkflowRunPanel, WorkflowSideTab, WorkflowStepOrder,
};
use crate::views::{
    HistoryListItem, WorkflowCommandDefinition, WorkflowConnectionOption, WorkflowDraft,
    WorkflowFormSelect,
};
use rune::TextEdit;

pub(crate) enum WorkflowOperationNotice {
    Inventory,
    Operation(String),
}

crate::state_macros::state_with_defaults! {
    pub struct WorkflowStore {
        pub(crate) workflow_format: crate::views::query_format::WorkflowFormatState,
        pub(crate) workflow_runs: crate::schema_workflows_state::WorkflowRuns,
        pub(crate) compact_workflow_draft: WorkflowDraft = WorkflowDraft::empty(),
        pub workflow_form_open: Option<WorkflowFormSelect>,
        pub workflow_form_input_edits: std::collections::BTreeMap<String, TextEdit>,
        pub workflow_form_connections: Vec<WorkflowConnectionOption>,
        pub workflow_form_commands:
            std::collections::BTreeMap<String, std::rc::Rc<[WorkflowCommandDefinition]>>,
        pub workflow_form_databases: std::collections::BTreeMap<String, Vec<String>>,
        pub workflow_form_databases_loading: std::collections::BTreeSet<String>,
        pub workflow_list: std::rc::Rc<[WorkflowListItem]>,
        pub workflow_list_loading: bool,
        pub(crate) workflow_list_generation: u64,
        pub(crate) workflow_list_refresh_again: bool,
        pub workflow_store_error: Option<String>,
        pub workflow_panels: Vec<WorkflowPanel>,
        pub workflow_active_panel: Option<String>,
        pub(crate) workflow_csv: crate::views::workflow_page::result_csv::WorkflowCsvState,
        pub workflow_active_step: Option<usize>,
        pub(crate) workflow_operation_notice: Option<WorkflowOperationNotice>,
        pub workflow_feedback: String,
        pub(crate) saved_edit_feedback: Option<Result<(), datazen_ui_api::native_workflow_edit::Error>>,
        pub workflow_side_tab: WorkflowSideTab = WorkflowSideTab::Workflows,
        pub workflow_history_items: Vec<HistoryListItem>,
        pub(crate) workflow_history_read: crate::workflow_page_state::HistoryReadState,
        pub workflow_variable_select: Option<String>,
        pub workflow_dir: Option<String>,
        pub(crate) workflow_session_step_order: WorkflowStepOrder = WorkflowStepOrder::Desc,
        pub(crate) workflow_step_order_error: Option<String>,
        pub workflow_confirm_request: Option<WorkflowConfirmRequest>,
        pub workflow_confirm_epoch: u64,
        pub(crate) workflow_add_dashboard: crate::views::dashboard::native_attach::AttachState,
        pub workflow_context_menu: Option<WorkflowContextMenuRequest>,
        pub(crate) workflow_chart_steps:
            std::collections::BTreeMap<std::rc::Rc<str>, WorkflowStepChart>,
        pub(crate) workflow_chart_renderers: RendererCache<(Option<String>, String)>,
        pub(crate) workflow_chart_axis_open: std::collections::HashMap<String, bool>,
        pub(crate) workflow_chart_axes_collapsed: bool,
        pub(crate) workflow_chart_export_id: u64,
        pub(crate) workflow_chart_image_export: Option<WorkflowChartExport>,
        pub workflow_panel_counter: u32,
    }
}

impl WorkflowStore {
    pub fn workflow_operation_error(&self) -> Option<&str> {
        match self.workflow_operation_notice.as_ref()? {
            WorkflowOperationNotice::Inventory => self.workflow_store_error.as_deref(),
            WorkflowOperationNotice::Operation(error) => Some(error.as_str()),
        }
    }

    pub(crate) fn note_inventory_failure(&mut self, error: String) {
        self.workflow_store_error = Some(error);
        self.workflow_operation_notice = Some(WorkflowOperationNotice::Inventory);
    }

    pub(crate) fn clear_inventory_error_for_reload(&mut self) {
        if self.workflow_store_error.is_some()
            && self.workflow_store_error.as_deref() == self.workflow_operation_error()
        {
            self.workflow_operation_notice = None;
        }
        self.workflow_store_error = None;
    }

    pub(crate) fn inventory_generation_exhausted(&mut self) {
        if matches!(
            self.workflow_operation_notice.as_ref(),
            Some(WorkflowOperationNotice::Inventory)
        ) {
            self.workflow_operation_notice = self
                .workflow_store_error
                .take()
                .map(WorkflowOperationNotice::Operation);
        }
        self.workflow_store_error = Some("Workflow inventory generation exhausted.".into());
    }

    pub(crate) fn dismiss_workflow_operation_error(&mut self) {
        self.workflow_operation_notice = None;
    }

    pub(crate) fn next_workflow_panel_id(&mut self, prefix: &str) -> String {
        self.workflow_panel_counter += 1;
        format!("{prefix}-{}", self.workflow_panel_counter)
    }

    pub(crate) fn active_workflow_panel_slot(&self) -> Option<(usize, &WorkflowPanel)> {
        let id = self.workflow_active_panel.as_deref()?;
        self.workflow_panels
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
}

#[cfg(test)]
#[path = "workflow_error_tests.rs"]
mod workflow_error_tests;
