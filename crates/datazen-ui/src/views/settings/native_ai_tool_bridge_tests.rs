use super::*;
use datazen_ui_api::{
    types::wapp::{WappAiToolSummary, WappSummary},
    ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage, WorkflowListItem,
    DESKTOP_NOT_IMPLEMENTED,
};
use std::cell::RefCell;

struct Fixture(RefCell<Option<NativeAiToolBridgeSettings>>);
datazen_ui_api::default_desktop_ports!(Fixture, except AiPort, WorkflowPort);

impl datazen_ui_api::ports::ConnectionPort for Fixture {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::AiPort for Fixture {
    fn supports_native_ai_tool_bridge(&self) -> bool {
        true
    }

    fn read_native_ai_tool_bridge_settings(&self) -> Result<NativeAiToolBridgeSettings, String> {
        self.0
            .borrow_mut()
            .take()
            .ok_or_else(|| "fixture already read".into())
    }
}

impl datazen_ui_api::ports::WorkflowPort for Fixture {
    fn native_workflow_list(&self) -> Result<Vec<WorkflowListItem>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::TablePort for Fixture {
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

impl DesktopAdapter for Fixture {}

#[test]
fn actual_bridge_refresh_keeps_the_owned_host_summary_and_allowlist_allocations() {
    let snapshot = NativeAiToolBridgeSettings {
        plugin_ids: vec!["fixture.wapp".into()],
        workflow_ids: vec!["fixture-workflow".into()],
        plugins: vec![WappSummary {
            id: "fixture.wapp".into(),
            name: "Fixture".into(),
            version: "1.0.0".into(),
            api_version: 2,
            author: None,
            description: None,
            icon: None,
            enabled: true,
            permissions: Vec::new(),
            pages: Vec::new(),
            themes: Vec::new(),
            ai_tools: Some(vec![WappAiToolSummary {
                name: "read_marker".into(),
                description: Some("isolated tool summary".into()),
                read_only: true,
            }]),
        }],
    };
    let plugins = snapshot.plugins.as_ptr();
    let tool_name = snapshot.plugins[0].ai_tools.as_ref().unwrap()[0]
        .name
        .as_ptr();
    let plugin_ids = snapshot.plugin_ids.as_ptr();
    let workflow_ids = snapshot.workflow_ids.as_ptr();
    let mut state = AppState::default();
    state.desktop = Box::new(Fixture(RefCell::new(Some(snapshot))));
    assert!(refresh(&mut state));
    let retained = &state.ai.native_ai_profiles.tool_bridge.settings;
    assert_eq!(retained.plugins.as_ptr(), plugins);
    assert_eq!(
        retained.plugins[0].ai_tools.as_ref().unwrap()[0]
            .name
            .as_ptr(),
        tool_name
    );
    assert_eq!(retained.plugin_ids.as_ptr(), plugin_ids);
    assert_eq!(retained.workflow_ids.as_ptr(), workflow_ids);
}
