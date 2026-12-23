//! Native host contract for sandboxed Workspace App page surfaces.
//!
//! The Rune workspace owns tab and shell state. A platform host supplies the
//! embedded page surface and reports its load result back through this small
//! event contract; page content never receives the host's window handle.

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

/// One explicit request to open a retained database session for a Wapp page.
/// The UI carries the page generation so a stale dialog cannot authorize a
/// replacement document.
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

/// Host-side sandbox surface owned by the native app composition root.
/// Implementations must isolate each page document and expose only the
/// permission-gated Wapp bridge to its sandbox parent.
pub trait WappPageSurfaceHost {
    /// Bind the host's native child surface to the live main window. Hosts
    /// that render in the parent Rune view do not need a native handle.
    fn attach_window(&self, _window: rune::WindowHandle) {}

    /// Release native child surfaces before the main window handle is
    /// destroyed or recreated.
    fn release_window(&self) {}

    /// Resolve a validated package's page entry and manifest version. The
    /// host owns the WappManager snapshot; no page or package path comes from
    /// UI input.
    fn resolve_entry(&self, wapp_id: &str) -> Option<(String, String)>;

    /// Reconcile retained page documents against the current workspace tabs.
    fn reconcile(&self, tabs: &[WorkspaceTabVm], active_key: Option<&str>);

    /// Build the transparent Rune layout slot that tracks the native surface.
    fn surface(
        &self,
        tab: &WorkspaceTabVm,
        src: &str,
        active: bool,
        reload_nonce: u32,
    ) -> Option<El>;

    /// Move native keyboard focus from an embedded page to its parent when
    /// the host mounts a Rune modal above that page.
    fn focus_modal_parent(&self, _tab_key: &str, _reload_nonce: u32) {}

    /// Post one host bridge envelope into the matching retained page document.
    /// Implementations must reject stale reload generations and unknown tabs.
    fn post_message(&self, tab_key: &str, reload_nonce: u32, message: &Value);

    /// Synchronize the public bridge context from current Native UI state.
    fn update_bridge_context(
        &self,
        active_connection_id: Option<String>,
        locale: String,
        dark: bool,
    );

    /// Drain lifecycle, navigation, and bridge events produced by the embedded browser.
    fn take_events(&self) -> Vec<WappPageSurfaceEvent>;

    /// Finish a one-shot focus return after a modal has closed. Native
    /// surfaces may defer this until the Rune modal has released focus and
    /// return `true` while another poll is needed to finish the return.
    fn restore_pending_page_focus(&self) -> bool {
        false
    }

    /// Resolve an approval for the same retained page generation that asked.
    /// Returns false if the request was cancelled, replaced, or already timed out.
    fn respond_session_approval(
        &self,
        request_id: &str,
        tab_key: &str,
        wapp_id: &str,
        reload_nonce: u32,
        approved: bool,
    ) -> bool;
}
