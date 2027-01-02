
use datazen_ui::AppState;
use datazen_ui_api::ports::{
    ConnectionPort, DashboardPort, ExportPort, SqlWorkspacePort, TablePort, WorkflowPort,
};
use datazen_ui_api::{DesktopAdapter, UnimplementedAdapter, DESKTOP_NOT_IMPLEMENTED};
use rune::App;

#[test]
fn one_cross_platform_assembly_entry_with_native_adapter_injection() {
    let _run: fn() = datazen_ui::run;
    let _app_with_adapter: fn(Box<dyn DesktopAdapter>) -> App<AppState> =
        datazen_ui::app_with_adapter;
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _run_with_adapter: fn(Box<dyn DesktopAdapter>) = datazen_ui::run_with_adapter;
    }
}

#[test]
fn unwired_error_constant_has_the_exact_fail_closed_message() {
    assert_eq!(
        DESKTOP_NOT_IMPLEMENTED, "not implemented in the desktop adapter yet",
        "the fixed error is displayed verbatim; it must not become a silent empty answer"
    );
}

#[test]
fn unwired_adapter_errors_on_representative_required_ports() {
    let mut adapter = UnimplementedAdapter;

    assert_eq!(
        adapter.list_connections().err().as_deref(),
        Some(DESKTOP_NOT_IMPLEMENTED),
        "list_connections must fail closed, not answer Ok(vec![])"
    );
    assert_eq!(
        adapter
            .read_table_page("t", 1, 100, None, None)
            .err()
            .as_deref(),
        Some(DESKTOP_NOT_IMPLEMENTED),
        "read_table_page must fail closed, not answer an empty page"
    );
    assert_eq!(
        adapter.commit_cells("t", &[]).err().as_deref(),
        Some(DESKTOP_NOT_IMPLEMENTED),
        "commit_cells must fail closed, not answer Ok(0)"
    );
}

#[test]
fn default_ports_fail_closed_even_when_required_ports_answer_empty() {
    struct EmptyRequiredPortsAdapter;

    datazen_ui_api::default_desktop_ports!(EmptyRequiredPortsAdapter);

    impl datazen_ui_api::ports::ConnectionPort for EmptyRequiredPortsAdapter {
        fn list_connections(&mut self) -> Result<Vec<datazen_ui_api::ConnectionProfile>, String> {
            Ok(Vec::new())
        }
    }

    impl datazen_ui_api::ports::TablePort for EmptyRequiredPortsAdapter {
        fn read_table_page(
            &mut self,
            _table: &str,
            _page: u32,
            _page_size: u32,
            _sort: Option<&datazen_ui_api::ColumnSort>,
            _filter: Option<&datazen_ui_api::ColumnFilter>,
        ) -> Result<datazen_ui_api::TablePage, String> {
            Ok(datazen_ui_api::TablePage {
                table: _table.into(),
                columns: Vec::new(),
                rows: Vec::new(),
                page: _page,
                page_size: _page_size,
                total_rows: 0,
                sort: None,
                filter: None,
                primary_key: Vec::new(),
                read_only: None,
            })
        }

        fn commit_cells(
            &mut self,
            _table: &str,
            _edits: &[(u32, String, String)],
        ) -> Result<u32, String> {
            Ok(0)
        }
    }

    impl DesktopAdapter for EmptyRequiredPortsAdapter {}

    let mut adapter = EmptyRequiredPortsAdapter;
    assert_eq!(
        adapter.favorites().err().as_deref(),
        Some(DESKTOP_NOT_IMPLEMENTED),
        "favorites default port must fail closed even though list_connections answered Ok(empty)"
    );
    assert_eq!(
        adapter.snippets().err().as_deref(),
        Some(DESKTOP_NOT_IMPLEMENTED),
        "snippets default port must fail closed"
    );
    assert_eq!(
        adapter
            .start_export("t", "csv", "all", None)
            .err()
            .as_deref(),
        Some(DESKTOP_NOT_IMPLEMENTED),
        "start_export default port must fail closed"
    );
    assert_eq!(
        adapter.widget_bars(1).err().as_deref(),
        Some(DESKTOP_NOT_IMPLEMENTED),
        "widget_bars default port must fail closed"
    );
    assert_eq!(
        adapter.run_workflow("w").err().as_deref(),
        Some(DESKTOP_NOT_IMPLEMENTED),
        "run_workflow default port must fail closed"
    );
}

#[test]
fn browser_native_transports_live_in_the_web_shell() {
    const TRANSPORT: &str =
        include_str!("../../../packages/web/src/platform/web/backendTransport.ts");
    const SERVICES: &str =
        include_str!("../../../packages/web/src/platform/web/platformServices.ts");
    const ROUTER: &str = include_str!("../../../packages/web/src/platform/web/windowRouter.ts");
    const ASSEMBLY: &str = include_str!("../../../packages/web/src/platform/web/assembly.ts");

    assert!(
        TRANSPORT.contains("createWebBackendTransport"),
        "the web shell must own the real browser backend transport"
    );
    assert!(
        TRANSPORT.contains("CapabilityUnsupported"),
        "out-of-ledger web calls still fail closed in the real transport"
    );
    assert!(
        TRANSPORT.contains("/api/v1"),
        "the transport binds the HTTP surface, not a fake stub"
    );
    assert!(
        SERVICES.contains("navigator.clipboard"),
        "the browser clipboard half lives in the web shell"
    );
    assert!(
        SERVICES.contains("window.open") && SERVICES.contains("fullscreenElement"),
        "window.open / fullscreen are web-shell bindings, not Rune ports"
    );
    assert!(
        ROUTER.contains("fullscreenElement"),
        "the browser window router lives in the web shell"
    );
    assert!(
        ASSEMBLY.contains("configurePlatform") && ASSEMBLY.contains("WEB_CAPABILITIES"),
        "the web assembly binds ports and the capability table"
    );
}

#[test]
fn web_capability_table_is_fail_closed_and_has_no_rune_equivalent() {
    const CAPABILITIES: &str =
        include_str!("../../../packages/frontend/src/platform/capabilities.ts");
    const BINDINGS: &str =
        include_str!("../../../packages/web/src/platform/web/capabilityBindings.ts");

    assert!(
        CAPABILITIES.contains("updater: false"),
        "the web table must not silently grant the desktop-only updater"
    );
    assert!(
        CAPABILITIES.contains("versionSource: 'build-constant'"),
        "the web table's version source is the build constant, not a host probe"
    );
    assert!(
        BINDINGS.contains("CapabilityUnsupported"),
        "disabled capabilities must bind an all-throw port, never a permissive empty answer"
    );
    assert!(
        BINDINGS.contains("selectByCapability"),
        "table rows drive assembly-time downgrades, with no form-factor probe"
    );
}
