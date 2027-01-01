//! T072: the `WappManagementPage` port — the wapps area's management page
//! observed through the real `datazen_ui::view` (the workspace's `Section::Wapps`
//! slot mounts it): the header with the installed count, the search/filter
//! chips and the derivations behind them, the grouped "all" view, the cards
//! (permission badges, theme hints, the API-mismatch gate), the toggle/
//! uninstall/open actions and their honest host seams, the install press
//! handing T022's dialog, and the geometry at both window sizes and both
//! themes. React's own suite (`WappManagementPage.test.tsx`) is the contract;
//! the observation channel here is the a11y tree (keys, rects, roles,
//! labels, text, fill, opacity, focusability) of the real view — nothing is
//! asked of the modules under test directly.

use datazen_ui::i18n::t;
use datazen_ui::test_support::*;
use datazen_ui::views::wapp_page_host::{WappPageSurfaceEvent, WappPageSurfaceHost};
use datazen_ui::views::{WappPageSummaryVm, WappThemeSummaryVm, WAPP_API_VERSION};
use datazen_ui_api::types::wapp::{WappPermission, WappSummary};
use datazen_ui_api::{ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage};
use rune::{Key, KeyEvent, Mods};
use std::rc::Rc;

/// The page tests model a host that advertises lifecycle ports but whose
/// action worker is unavailable. LiveAdapter's real success path is exercised
/// by `datazen-rune-host/tests/wapp_listing.rs`.
struct WappCapabilityAdapter {
    supports_list: bool,
}

datazen_ui_api::default_desktop_ports!(WappCapabilityAdapter, except ExtensionPort);

impl datazen_ui_api::ports::ConnectionPort for WappCapabilityAdapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::ExtensionPort for WappCapabilityAdapter {
    fn supports_wapp_management(&self) -> bool {
        true
    }

    fn supports_wapp_list(&self) -> bool {
        self.supports_list
    }

    fn supports_wapp_pages(&self) -> bool {
        true
    }
}

impl datazen_ui_api::ports::TablePort for WappCapabilityAdapter {
    fn read_table_page(
        &mut self,
        _table: &str,
        _page: u32,
        _page_size: u32,
        _sort: Option<&ColumnSort>,
        _filter: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err(datazen_ui_api::DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn commit_cells(
        &mut self,
        _table: &str,
        _edits: &[(u32, String, String)],
    ) -> Result<u32, String> {
        Err(datazen_ui_api::DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl DesktopAdapter for WappCapabilityAdapter {}

struct WappPageSurfaceFixture;

impl WappPageSurfaceHost for WappPageSurfaceFixture {
    fn resolve_entry(&self, _wapp_id: &str) -> Option<(String, String)> {
        Some(("1.0.0".into(), "index.html".into()))
    }

    fn reconcile(
        &self,
        _tabs: &[datazen_ui::views::wapp_page_shell::WorkspaceTabVm],
        _active_key: Option<&str>,
    ) {
    }

    fn surface(
        &self,
        tab: &datazen_ui::views::wapp_page_shell::WorkspaceTabVm,
        _src: &str,
        _active: bool,
        _reload_nonce: u32,
    ) -> Option<rune::El> {
        Some(rune::el().key(format!("test-surface-{}", tab.key)))
    }

    fn post_message(&self, _tab_key: &str, _reload_nonce: u32, _message: &serde_json::Value) {}

    fn update_bridge_context(
        &self,
        _active_connection_id: Option<String>,
        _locale: String,
        _dark: bool,
    ) {
    }

    fn take_events(&self) -> Vec<WappPageSurfaceEvent> {
        Vec::new()
    }

    fn respond_session_approval(
        &self,
        _request_id: &str,
        _tab_key: &str,
        _wapp_id: &str,
        _reload_nonce: u32,
        _approved: bool,
    ) -> bool {
        false
    }
}

/// React's fixture (`WappManagementPage.test.tsx:82-96`): the workspace wapp
/// with one page and one permission.
fn wapp() -> WappSummary {
    WappSummary {
        id: "acme.bill-audit".into(),
        name: "Bill Audit".into(),
        version: "1.0.0".into(),
        api_version: WAPP_API_VERSION,
        author: Some("Acme".into()),
        description: Some("Compare bills against quotas".into()),
        icon: None,
        enabled: true,
        permissions: vec![WappPermission::ContextConnections],
        pages: vec![WappPageSummaryVm {
            id: "quota-check".into(),
            title: "Quota Check".into(),
            icon: None,
        }],
        themes: Vec::new(),
        ai_tools: None,
    }
}

/// The same installed package used by `e2e/fixtures/sample-wapp`.
fn sample_wapp() -> WappSummary {
    WappSummary {
        id: "datazen.sample".into(),
        name: "Sample Hello".into(),
        version: "1.0.0".into(),
        api_version: WAPP_API_VERSION,
        author: Some("DataZen E2E".into()),
        description: Some(
            "Static fixture wapp for Host E2E (F9): bridge round-trip demo page plus one theme contribution."
                .into(),
        ),
        icon: None,
        enabled: true,
        permissions: vec![
            WappPermission::ContextConnections,
            WappPermission::CommandInvoke,
            WappPermission::StorageLocal,
        ],
        pages: vec![WappPageSummaryVm {
            id: "hello".into(),
            title: "Sample Hello".into(),
            icon: Some("assets/icon.svg".into()),
        }],
        themes: vec![WappThemeSummaryVm {
            id: "sample-light".into(),
            name: "Sample Light".into(),
            modes: vec!["light".into()],
        }],
        ai_tools: None,
    }
}

/// React's theme-only twin (`pages: []`, one theme contribution, no
/// permissions).
fn theme_wapp() -> WappSummary {
    WappSummary {
        id: "acme.midnight".into(),
        name: "Midnight".into(),
        pages: Vec::new(),
        themes: vec![WappThemeSummaryVm {
            id: "midnight-blue".into(),
            name: "Midnight Blue".into(),
            modes: vec!["dark".into()],
        }],
        permissions: Vec::new(),
        ..wapp()
    }
}

fn page_runtime(wapps: Vec<WappSummary>, size: (f32, f32), dark: bool) -> Runtime<AppState> {
    page_runtime_with_list(wapps, size, dark, true)
}

fn page_runtime_with_list(
    wapps: Vec<WappSummary>,
    size: (f32, f32),
    dark: bool,
    supports_list: bool,
) -> Runtime<AppState> {
    let mut state = AppState::default();
    state.desktop = Box::new(WappCapabilityAdapter { supports_list });
    // The fetch success transition (the wiring's call once the adapter
    // answers the installed list).
    state.wapps_loaded(wapps);
    install_wapp_page_surface_host(&mut state, Rc::new(WappPageSurfaceFixture));
    state.select(Section::Wapps);
    let mut rt = Runtime::new(
        state,
        view,
        size,
        Env {
            system_dark: dark,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt.frame(0.0);
    rt
}

fn element(rt: &Runtime<AppState>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("{key} is laid out"))
}

fn has_key(rt: &Runtime<AppState>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.frame(0.0);
}

fn escape(rt: &mut Runtime<AppState>) {
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    rt.frame(0.0);
    // The dismissed layer rides an exit transition; real time completes it
    // (a zero-delta frame holds the fade at its start).
    rt.frame(0.5);
}

fn focused_key(rt: &Runtime<AppState>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused)
        .and_then(|element| element.key)
}

fn key(rt: &mut Runtime<AppState>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    rt.frame(0.0);
}

fn tab_to(rt: &mut Runtime<AppState>, wanted: &str) {
    for _ in 0..64 {
        key(rt, Key::Tab);
        if focused_key(rt).as_deref() == Some(wanted) {
            return;
        }
    }
    panic!("{wanted} is reachable by Tab");
}

fn activate_focused(rt: &mut Runtime<AppState>) {
    key(rt, Key::Text(" ".into()));
}

/// Search text lands in the page's box the way React's `fireEvent.change`
/// does — through the state the field binds, observed through the cards the
/// next frame renders (the field-kit precedent for driving a bound field:
/// the write itself, then `invalidate`, so the next frame re-runs the view
/// and the cards answer the needle it reads).
fn search(rt: &mut Runtime<AppState>, needle: &str) {
    rt.state.wapp_search = rune::TextEdit::new(needle.to_owned());
    rt.invalidate();
    rt.frame(0.0);
    rt.frame(0.0);
}

/// The laid-out cards' keys — each card's own element. A card's sub-parts
/// carry compound keys off the card key, one dash-part deeper, and wapp ids
/// carry dashes of their own (`acme.bill-audit`), so a dash-part count
/// cannot tell a sub-part from a container: the containers are the
/// `extension-card-*` keys that no other laid-out key extends across a dash.
fn cards(rt: &Runtime<AppState>) -> Vec<String> {
    let keys: Vec<String> = rt
        .elements()
        .iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key.clone())
        .filter(|k| k.starts_with("extension-card-"))
        .collect();
    keys.iter()
        .filter(|k| {
            !keys.iter().any(|parent| {
                parent.len() < k.len()
                    && k.starts_with(parent.as_str())
                    && k.as_bytes().get(parent.len()) == Some(&b'-')
            })
        })
        .cloned()
        .collect()
}

#[path = "wapp_management_page/card_actions.rs"]
mod card_actions;
#[path = "wapp_management_page/content.rs"]
mod content;
#[path = "wapp_management_page/dialog_lifecycle.rs"]
mod dialog_lifecycle;
#[path = "wapp_management_page/layout.rs"]
mod layout;
