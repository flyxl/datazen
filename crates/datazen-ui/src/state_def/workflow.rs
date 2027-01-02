use super::results::{WorkflowChartExport, WorkflowStepChart};
use crate::components::chart::renderers::RendererCache;
use crate::views::workflow_page::{
    WorkflowConfirmRequest, WorkflowContextMenuRequest, WorkflowPanel, WorkflowSideTab,
    WorkflowListItem, WorkflowStepOrder,
};
use crate::views::{
    HistoryListItem, WorkflowCommandDefinition, WorkflowConnectionOption, WorkflowDraft,
    WorkflowFormSelect,
};
use rune::TextEdit;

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
        pub workflow_operation_error: Option<String>,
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
