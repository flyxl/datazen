
use crate::views::wapp_page_shell::WorkspaceTabVm;
use rune::El;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WappPageSurfaceEvent {
    Loaded {
        tab_key: String,
        wapp_id: String,
        reload_nonce: u32,
    },
    Failed {
        tab_key: String,
        reload_nonce: u32,
    },
    OpenPage {
        wapp_id: String,
        page_id: String,
    },
    BridgeMessage {
        tab_key: String,
        wapp_id: String,
        reload_nonce: u32,
        message: Value,
    },
    BridgeResponse {
        tab_key: String,
        reload_nonce: u32,
        message: Value,
    },
    BridgeNotification {
        title: String,
        body: Option<String>,
    },
    SessionApprovalRequired {
        request_id: String,
        tab_key: String,
        wapp_id: String,
        reload_nonce: u32,
        connection_id: String,
        database: String,
        schema: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WappSessionApprovalRequest {
    pub request_id: String,
    pub tab_key: String,
    pub wapp_id: String,
    pub reload_nonce: u32,
    pub connection_id: String,
    pub database: String,
    pub schema: Option<String>,
}

pub trait WappPageSurfaceHost {
    fn attach_window(&self, _window: rune::WindowHandle) {}

    fn release_window(&self) {}

    fn resolve_entry(&self, wapp_id: &str) -> Option<(String, String)>;

    fn reconcile(&self, tabs: &[WorkspaceTabVm], active_key: Option<&str>);

    fn surface(
        &self,
        tab: &WorkspaceTabVm,
        src: &str,
        active: bool,
        reload_nonce: u32,
    ) -> Option<El>;

    fn focus_modal_parent(&self, _tab_key: &str, _reload_nonce: u32) {}

    fn post_message(&self, tab_key: &str, reload_nonce: u32, message: &Value);

    fn update_bridge_context(
        &self,
        active_connection_id: Option<String>,
        locale: String,
        dark: bool,
    );

    fn take_events(&self) -> Vec<WappPageSurfaceEvent>;

    fn restore_pending_page_focus(&self) -> bool {
        false
    }

    fn respond_session_approval(
        &self,
        request_id: &str,
        tab_key: &str,
        wapp_id: &str,
        reload_nonce: u32,
        approved: bool,
    ) -> bool;
}
