use crate::views::{InstallWappStep, WappFilter, WappRemoveRequest};
use datazen_ui_api::types::wapp::WappSummary;
use rune::TextEdit;

crate::state_macros::state_with_defaults! {
    pub struct WappStore {
        pub install_wapp_open: bool,
        pub install_wapp_epoch: u64,
        pub install_wapp_step: InstallWappStep = InstallWappStep::Select,
        pub install_wapp_preview: Option<datazen_ui_api::ReviewedWapp>,
        pub install_wapp_inspecting: bool,
        pub install_wapp_installing: bool,
        pub install_wapp_error: Option<String>,
        pub wapps: Vec<WappSummary>,
        pub wapps_loaded: bool,
        pub(crate) wapps_snapshot_known: bool,
        pub(crate) wapps_pending: Option<u32>,
        pub(crate) wapps_generation: u32,
        pub(crate) wapps_list_problem: Option<datazen_ui_api::WappListError>,
        pub wapps_error: Option<String>,
        pub wapp_search: TextEdit = TextEdit::new(String::new()),
        pub wapp_filter: WappFilter = WappFilter::Workspace,
        pub wapp_action_error: Option<String>,
        pub(crate) wapp_action_generation: u64,
        pub(crate) wapp_action_pending: Option<u64>,
        pub wapp_remove_request: Option<WappRemoveRequest>,
        pub wapp_remove_epoch: u64,
        pub(crate) wapp_session_approval:
            Option<crate::views::workspace::wapp_page_host::WappSessionApprovalRequest>,
        pub(crate) wapp_session_approval_epoch: u64,
        pub(crate) workspace_tabs: crate::workspace_tabs_store::WorkspaceTabsStore,
        pub(crate) workspace_shell_states:
            std::collections::BTreeMap<String, crate::views::wapp_page_shell::WappPageShellState>,
        pub(crate) workspace_entry_cache: crate::views::wapp_page_shell::WappEntryCache,
        pub(crate) wapp_page_surface_host:
            Option<std::rc::Rc<dyn crate::views::wapp_page_host::WappPageSurfaceHost>>,
    }
}

impl WappStore {
    pub(crate) fn reset_install_wapp_flow(&mut self) {
        self.install_wapp_step = InstallWappStep::Select;
        self.install_wapp_preview = None;
        self.install_wapp_inspecting = false;
        self.install_wapp_installing = false;
        self.install_wapp_error = None;
    }

    pub fn wapps_loaded(&mut self, wapps: Vec<WappSummary>) {
        self.wapps = wapps;
        self.wapps_loaded = true;
        self.wapps_snapshot_known = true;
        self.wapps_error = None;
        self.wapps_list_problem = None;
    }
}
