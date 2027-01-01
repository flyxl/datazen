//! Independent audit for T046 (the shared bootstrap chain).
//!
//! startSharedApp.tsx has no React test of its own (it is host glue; its
//! pieces are tested where they live — the pack-ep table, the lib
//! helpers, the stores). The Rust audit pins the shared chain's
//! observable contract instead: the produced AppState carries the host's
//! adapter, the bundled value-presentation contribution is registered
//! exactly once (capability activation), the connection sync consulted
//! the adapter before the first frame, and the three app entries
//! (run / run_with_adapter / app_with_adapter) all construct through the
//! same chain.
//!
//! The web-host machinery elisions (module table, E2E bridges, splash,
//! marks, locale sync, preload race) are documented in the module header
//! — they have no Rust counterpart to pin.

use datazen_ui::bootstrap::start_shared_app_state;
use datazen_ui::state_def::AppState;
use datazen_ui::test_support::{Env, Runtime, view};
use datazen_ui_api::{
    AdapterDelivery, ColumnFilter, ColumnSort, ConnectionProfile, DESKTOP_NOT_IMPLEMENTED,
    DesktopAdapter, Setting, TablePage, UnimplementedAdapter, WorkspaceApi,
};

use datazen_ui::support::value_presentation::timestamp_contribution::TIMESTAMP_CONTRIBUTION_ID;

/// The demo adapter the unwired entry uses (not available on wasm).
#[cfg(not(target_arch = "wasm32"))]
fn demo_adapter() -> Box<dyn datazen_ui_api::DesktopAdapter> {
    use datazen_ui_api::DemoAdapter;
    Box::new(DemoAdapter::default())
}

#[test]
fn bootstrap_registers_the_bundled_contribution() {
    let state = start_shared_app_state(None);
    assert!(
        state
            .value_presentation_registry
            .get(TIMESTAMP_CONTRIBUTION_ID)
            .is_some(),
        "the timestamp contribution must be active after the shared chain"
    );
    assert_eq!(state.value_presentation_registry.list().len(), 1);
    assert!(state.value_presentation_registry.revision() >= 1);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn bootstrap_installs_the_host_adapter_and_syncs_connections() {
    let state = start_shared_app_state(Some(Box::new(Inventory(Some(Ok(vec![profile()]))))));
    assert_eq!(state.visible_connections(), vec![profile()]);
    assert!(state.workspace.connections().is_empty());
    assert!(state.host_workflows().is_err());
    assert!(state.workspace.workflows().is_empty());
    assert!(state.host_widgets().is_empty());
    // The first-paint guarantee: the adapter was consulted before the
    // first frame (the sync ran during construction, not after).
    assert!(
        state.desktop_connections.is_some(),
        "the host's connection list must be on the state already"
    );
    assert!(state.desktop_error.is_none());
}

#[test]
fn bootstrap_without_adapter_keeps_the_unwired_fallback() {
    let state = start_shared_app_state(None);
    // The chain still consulted the adapter before the first frame (the
    // first-paint guarantee): the unwired adapter answered its fixed
    // error, which is on the state — not deferred to after the frame.
    assert!(
        state.desktop_connections.is_none(),
        "no connections without a host"
    );
    assert!(
        state.desktop_error.is_some(),
        "the unimplemented adapter's fixed error must be recorded by the sync"
    );
    assert_eq!(state.visible_connections().len(), 2);
    assert_eq!(state.host_workflows().unwrap().len(), 3);
}

#[test]
fn default_state_registry_starts_empty() {
    // Only the shared chain fills the registry — the Default state must
    // not pre-register anything (activation is the bootstrap's job).
    let state = AppState::default();
    assert!(state.value_presentation_registry.list().is_empty());
    assert_eq!(state.value_presentation_registry.revision(), 0);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn demo_entry_state_matches_the_shared_chain() {
    // init_state (the demo/unwired entry's state fn) constructs through
    // the same chain: same registry state, same connection answer.
    let chain = start_shared_app_state(Some(demo_adapter()));
    let entry = datazen_ui::app::init_state();
    assert_eq!(
        chain.value_presentation_registry.list().len(),
        entry.value_presentation_registry.list().len()
    );
    assert_eq!(chain.visible_connections(), entry.visible_connections());
    assert!(chain.host_workflows().is_err());
    assert!(chain.workspace.workflows().is_empty());
    assert_eq!(
        entry.host_workflows().unwrap().len(),
        3,
        "only the explicit demo seeds workflows"
    );
}

// The actual shared bootstrap receives either an immediate host answer
// (Native) or an async delivery (the browser). This port covers both paths
// without real accounts; the Native cold-launch journey is separate.
struct Inventory(Option<Result<Vec<ConnectionProfile>, String>>);

datazen_ui_api::default_desktop_ports!(Inventory);

impl datazen_ui_api::ports::ConnectionPort for Inventory {
    fn begin_connection_list(&mut self) -> bool {
        self.0.is_none()
    }

    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        self.0
            .take()
            .expect("async host may not read synchronously")
    }
}

impl datazen_ui_api::ports::TablePort for Inventory {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl DesktopAdapter for Inventory {}

fn profile() -> ConnectionProfile {
    ConnectionProfile {
        id: "isolated-db".into(),
        name: "Configured SQLite".into(),
        engine: "sqlite".into(),
        host: None,
    }
}

#[test]
fn a_host_without_an_inventory_gets_defaults_but_no_demo_business_data() {
    let mut state = start_shared_app_state(Some(Box::new(UnimplementedAdapter)));
    assert_eq!(
        state.desktop_error.as_deref(),
        Some(DESKTOP_NOT_IMPLEMENTED)
    );
    assert!(state.visible_connections().is_empty());
    assert!(state.catalog().databases.is_empty());
    assert!(state.host_workflows().is_err());
    assert!(state.workspace.workflows().is_empty());
    assert!(state.host_widgets().is_empty());
    assert!(state.workspace.connect("local").is_err());
    assert_eq!(
        state.ui_settings(),
        vec![
            Setting::Theme { dark: true },
            Setting::TablePageSize { rows: 25 },
            Setting::QueryMaxRows { rows: 100 },
        ],
    );
}

#[test]
fn hosted_pending_denial_and_recovery_never_render_demo_profiles() {
    let state = start_shared_app_state(Some(Box::new(Inventory(None))));
    let mut rt = Runtime::new(
        state,
        view,
        (960.0, 640.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    assert!(rt.find("connections-empty").is_some());
    assert!(rt.state.visible_connections().is_empty());
    assert!(rt.state.host_workflows().is_err());
    assert!(rt.state.workspace.workflows().is_empty());

    let denied = "Not permitted to list connections";
    rt.update(|state, _| {
        state.deliver_host_job(AdapterDelivery::ConnectionsListed(Err(denied.into())))
    });
    rt.frame(0.1);
    assert!(rt.find("main-load-retry").is_some());
    assert_eq!(rt.state.connections_load_error.as_deref(), Some(denied));
    assert!(rt.state.visible_connections().is_empty());

    rt.update(|state, _| {
        state.deliver_host_job(AdapterDelivery::ConnectionsListed(Ok(vec![profile()])))
    });
    rt.frame(0.2);
    assert!(rt.state.connections_load_error.is_none());
    assert_eq!(rt.state.visible_connections(), vec![profile()]);
    assert!(rt.state.workspace.connections().is_empty());

    rt.update(|state, _| {
        state.deliver_host_job(AdapterDelivery::ConnectionsListed(Err(denied.into())))
    });
    rt.frame(0.3);
    assert_eq!(
        rt.state.visible_connections(),
        vec![profile()],
        "a failed refresh preserves the last real inventory"
    );
    assert!(rt.state.host_workflows().is_err());
    assert!(rt.state.workspace.workflows().is_empty());
}

#[test]
fn mounted_save_cannot_write_a_demo_profile_for_a_real_host() {
    let attempt = |adapter: Option<Box<dyn DesktopAdapter>>, engine: &str| {
        let mut state = start_shared_app_state(adapter);
        state.open_connection_dialog();
        state.connection_name = rune::TextEdit::new("fixture-profile");
        state.connection_engine = rune::TextEdit::new(engine);
        state.connection_address = rune::TextEdit::new("127.0.0.1:6543");
        let mut rt = Runtime::new(
            state,
            view,
            (1440.0, 900.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        rt.frame(1.0);
        let (x, y) = rt.find("connection-save").expect("mounted save button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(2.0);
        rt
    };

    let hosted = attempt(Some(Box::new(UnimplementedAdapter)), "postgres");
    assert!(hosted.state.connection_dialog_open);
    assert!(hosted.find("connection-form-error").is_some());
    assert_eq!(
        hosted.state.connection_error.as_deref(),
        Some(DESKTOP_NOT_IMPLEMENTED),
    );
    assert_eq!(hosted.state.connection_name.text, "fixture-profile");
    assert!(hosted.state.workspace.connections().is_empty());
    assert!(hosted.state.visible_connections().is_empty());

    let undiscovered = attempt(Some(Box::new(UnimplementedAdapter)), "");
    assert!(undiscovered.state.connection_dialog_open);
    assert_eq!(
        undiscovered.state.connection_error.as_deref(),
        Some("an engine is required")
    );
    assert!(undiscovered.state.workspace.connections().is_empty());

    let demo = attempt(None, "");
    assert!(!demo.state.connection_dialog_open);
    assert_eq!(demo.state.visible_connections().len(), 3);
    assert!(
        demo.state
            .visible_connections()
            .iter()
            .any(|profile| profile.name == "fixture-profile")
    );
}
