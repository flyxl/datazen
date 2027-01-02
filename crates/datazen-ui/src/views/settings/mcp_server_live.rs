
use std::time::{SystemTime, UNIX_EPOCH};

use datazen_ui_api::{NativeMcpServerSettings, NativeMcpServerSnapshot};
use rune::{El, Tx};

use super::mcp_settings_section::McpSettingsSection;
use super::mcp_settings_section_state::{McpConnectionVm, McpSettingsSectionState};
#[cfg(test)]
use crate::types::Section;
use crate::AppState;

const QUERY_TOOL: &str = "query";

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_secs_f64())
}

fn active(state: &AppState) -> bool {
    state.in_settings_section("mcpServer") && state.desktop.supports_native_mcp_server_settings()
}

fn apply_snapshot(
    state: &mut AppState,
    NativeMcpServerSnapshot {
        settings,
        mut status,
    }: NativeMcpServerSnapshot,
) {
    let section = &mut state.settings.native_mcp_settings;
    section.settings = settings;
    section.resync_from_settings();
    section.all_tools = vec![QUERY_TOOL.to_owned()];
    section.connections = state
        .connection.desktop_connections
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|connection| McpConnectionVm {
            id: connection.id.clone(),
            name: connection.name.clone(),
        })
        .collect();
    let token = status.token.take();
    if !status.enabled {
        section.http_token = None;
    } else if let Some(token) = token {
        section.http_token = Some(token);
    }
    section.deliver_http_status(Some(status));
    section.http_error = None;
    section.http_toggling = false;
}

fn current_settings(section: &McpSettingsSectionState) -> NativeMcpServerSettings {
    NativeMcpServerSettings {
        http_enabled: section.settings.http_enabled,
        http_port: section.settings.http_port,
        permission_mode: section.settings.permission_mode,
        disabled_tools: section.disabled_tools.clone(),
        allowed_connection_ids: section.allowed_ids.clone(),
        allowed_databases: McpSettingsSectionState::parse_scope(&section.database_scope.text),
        allowed_namespaces: McpSettingsSectionState::parse_scope(&section.namespace_scope.text),
    }
}

fn save(state: &mut AppState, settings: NativeMcpServerSettings) -> bool {
    if !active(state) {
        return false;
    }
    match state.desktop.write_native_mcp_server_settings(settings) {
        Ok(snapshot) => {
            apply_snapshot(state, snapshot);
            true
        }
        Err(error) => {
            state.settings.native_mcp_settings.http_toggling = false;
            state.settings.native_mcp_settings.http_error = Some(error.clone());
            if let Ok(snapshot) = state.desktop.read_native_mcp_server_settings() {
                apply_snapshot(state, snapshot);
                state.settings.native_mcp_settings.http_error = Some(error);
            }
            false
        }
    }
}

pub(crate) fn enter(state: &mut AppState) {
    state.settings.native_mcp_settings = McpSettingsSectionState::default();
    if !state.desktop.supports_native_mcp_server_settings() {
        return;
    }
    match state.desktop.read_native_mcp_server_settings() {
        Ok(snapshot) => apply_snapshot(state, snapshot),
        Err(error) => state.settings.native_mcp_settings.http_error = Some(error),
    }
}

pub(crate) fn view(state: &AppState, dark: bool, layer: &mut Vec<El>) -> El {
    let ui = &state.settings.native_mcp_settings;
    McpSettingsSection::new(
        ui,
        dark,
        now(),
        "datazen",
        |state: &mut AppState| &mut state.settings.native_mcp_settings.database_scope,
        |state: &mut AppState| &mut state.settings.native_mcp_settings.namespace_scope,
        |state: &mut AppState| &mut state.settings.native_mcp_settings.http_port,
    )
    .native_http_only()
    .on_toggle_http(|state, enabled| {
        if !active(state) {
            return;
        }
        let plan = state.settings.native_mcp_settings.begin_toggle_http(enabled);
        let port = match plan {
            super::mcp_settings_section_state::HttpTogglePlan::Enable { port } => port,
            super::mcp_settings_section_state::HttpTogglePlan::Disable => {
                state.settings.native_mcp_settings.settings.http_port
            }
            super::mcp_settings_section_state::HttpTogglePlan::InvalidPort
            | super::mcp_settings_section_state::HttpTogglePlan::Refused => return,
        };

        match state
            .desktop
            .set_native_mcp_server_http_enabled(enabled, port)
        {
            Ok(snapshot) => {
                apply_snapshot(state, snapshot);
                if !enabled {
                    state.settings.native_mcp_settings.http_token = None;
                }
            }
            Err(error) => state.settings.native_mcp_settings.note_http_error(error),
        }
    })
    .on_apply_port(|state| {
        if !active(state) {
            return;
        }
        let plan = state.settings.native_mcp_settings.begin_apply_http_port();
        let super::mcp_settings_section_state::ApplyPortPlan::Apply { port } = plan else {
            return;
        };
        let mut settings = current_settings(&state.settings.native_mcp_settings);
        settings.http_port = port;
        save(state, settings);
    })
    .on_regenerate_token(|state| {
        if !active(state) {
            return;
        }
        state.settings.native_mcp_settings.begin_regenerate_token();
        match state.desktop.regenerate_native_mcp_server_token() {
            Ok(snapshot) => apply_snapshot(state, snapshot),
            Err(error) => state.settings.native_mcp_settings.note_http_error(error),
        }
    })
    .on_permission_change(|state, mode| {
        if !active(state) {
            return;
        }
        let mut settings = current_settings(&state.settings.native_mcp_settings);
        settings.permission_mode = mode;
        save(state, settings);
    })
    .on_toggle_tool(|state, tool| {
        if !active(state) || tool != QUERY_TOOL {
            return;
        }
        state.settings.native_mcp_settings.toggle_tool(&tool);
    })
    .on_toggle_allowed(|state, id| {
        if active(state) {
            state.settings.native_mcp_settings.toggle_allowed(&id);
        }
    })
    .on_enable_all(|state| {
        if active(state) {
            state.settings.native_mcp_settings.set_all_tools_enabled(true);
        }
    })
    .on_disable_all(|state| {
        if active(state) {
            state.settings.native_mcp_settings.set_all_tools_enabled(false);
        }
    })
    .on_save_tools(|state| {
        if !active(state) {
            return;
        }
        state.settings.native_mcp_settings.begin_save_tools(now());
        let settings = current_settings(&state.settings.native_mcp_settings);
        if !save(state, settings) {
            state.settings.native_mcp_settings.saved_until = None;
        }
    })
    .on_save_scope(|state| {
        if !active(state) {
            return;
        }
        state.settings.native_mcp_settings.begin_save_scope(now());
        let settings = current_settings(&state.settings.native_mcp_settings);
        if !save(state, settings) {
            state.settings.native_mcp_settings.scope_saved_until = None;
        }
    })
    .on_copy_token(|state, tx: &mut Tx| {
        if !active(state) {
            return;
        }
        if let Some(token) = state.settings.native_mcp_settings.http_token.clone() {
            tx.copy(token);
            state.settings.native_mcp_settings.note_copied(now());
        }
    })
    .build(layer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{
        AdapterJob, BuiltinLanguage, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter,
        McpHttpStatus, McpHttpTransport, Setting, TablePage,
    };
    use rune::{Env, Runtime, TextEdit};
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    struct Fixture(
        Rc<RefCell<NativeMcpServerSnapshot>>,
        bool,
        Option<Rc<Cell<bool>>>,
    );

    impl Fixture {
        fn refusing(&self) -> bool {
            self.2.as_ref().is_some_and(|flag| flag.get())
        }
    }

    datazen_ui_api::default_desktop_ports!(Fixture, except McpPort, PreferencesPort);

    impl datazen_ui_api::ports::ConnectionPort for Fixture {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![ConnectionProfile {
                id: "conn-a".to_owned(),
                name: "Isolated fixture".to_owned(),
                engine: "sqlite".to_owned(),
                host: None,
            }])
        }
    }

    impl datazen_ui_api::ports::McpPort for Fixture {
        fn supports_native_mcp_server_settings(&self) -> bool {
            true
        }

        fn read_native_mcp_server_settings(&self) -> Result<NativeMcpServerSnapshot, String> {
            if self.refusing() {
                return Err("isolated read refused".into());
            }
            Ok(self.0.borrow().clone())
        }

        fn write_native_mcp_server_settings(
            &mut self,
            settings: NativeMcpServerSettings,
        ) -> Result<NativeMcpServerSnapshot, String> {
            if self.refusing() {
                return Err("isolated write refused".into());
            }
            let mut snapshot = self.0.borrow_mut();
            snapshot.settings = settings;
            snapshot.status.enabled = snapshot.settings.http_enabled;
            snapshot.status.configured_port = snapshot.settings.http_port;
            if !snapshot.settings.http_enabled {
                snapshot.status.running = false;
                snapshot.status.port = None;
                snapshot.status.url = None;
                snapshot.status.transport = McpHttpTransport::None;
            }
            Ok(snapshot.clone())
        }

        fn set_native_mcp_server_http_enabled(
            &mut self,
            enabled: bool,
            port: u16,
        ) -> Result<NativeMcpServerSnapshot, String> {
            let mut snapshot = self.0.borrow_mut();
            snapshot.settings.http_enabled = enabled;
            snapshot.settings.http_port = port;
            snapshot.status.enabled = enabled;
            snapshot.status.running = enabled;
            snapshot.status.configured_port = port;
            snapshot.status.port = enabled.then_some(if port == 0 { 43127 } else { port });
            snapshot.status.transport = if enabled {
                McpHttpTransport::Http
            } else {
                McpHttpTransport::None
            };
            snapshot.status.url = snapshot
                .status
                .port
                .map(|port| format!("http://127.0.0.1:{port}/mcp"));
            let token = if enabled && !snapshot.status.token_configured {
                snapshot.status.token_configured = true;
                snapshot.status.token_last4 = Some("e123".to_owned());
                Some("isolated-test-token-e123".to_owned())
            } else {
                None
            };
            snapshot.status.token = token;
            Ok(snapshot.clone())
        }

        fn regenerate_native_mcp_server_token(
            &mut self,
        ) -> Result<NativeMcpServerSnapshot, String> {
            let mut snapshot = self.0.borrow_mut();
            snapshot.status.token_configured = true;
            snapshot.status.token_last4 = Some("e456".to_owned());
            snapshot.status.token = Some("isolated-test-token-e456".to_owned());
            Ok(snapshot.clone())
        }
    }

    impl datazen_ui_api::ports::PreferencesPort for Fixture {
        fn read_ui_settings(&self) -> Result<Vec<Setting>, String> {
            Ok(vec![
                Setting::ThemeMode {
                    mode: if self.1 { "dark" } else { "light" }.to_owned(),
                },
                Setting::BuiltinLanguage {
                    locale: BuiltinLanguage::English,
                },
            ])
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
            Err("not used".to_owned())
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            Err("not used".to_owned())
        }
    }

    impl DesktopAdapter for Fixture {
        fn begin_job(&mut self, _: AdapterJob) -> bool {
            false
        }
    }

    fn snapshot() -> NativeMcpServerSnapshot {
        NativeMcpServerSnapshot {
            settings: NativeMcpServerSettings {
                http_enabled: false,
                http_port: 0,
                permission_mode: datazen_ui_api::McpPermissionMode::SafeWrite,
                disabled_tools: Vec::new(),
                allowed_connection_ids: Vec::new(),
                allowed_databases: Vec::new(),
                allowed_namespaces: Vec::new(),
            },
            status: McpHttpStatus {
                running: false,
                enabled: false,
                transport: McpHttpTransport::None,
                url: None,
                port: None,
                configured_port: 0,
                token_last4: None,
                token_configured: false,
                token: None,
            },
        }
    }

    fn press(rt: &mut Runtime<AppState>, key: &str) {
        rt.settle_all();
        rt.frame(0.0);
        let (x, y) = rt
            .find(key)
            .unwrap_or_else(|| panic!("missing pressable {key}"));
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..24 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn runtime(
        shared: Rc<RefCell<NativeMcpServerSnapshot>>,
        system_dark: bool,
        size: (f32, f32),
        with_connection: bool,
    ) -> Runtime<AppState> {
        let mut state = AppState::default();
        state.desktop = Box::new(Fixture(shared, system_dark, None));
        state.connection.desktop_connections = Some(if with_connection {
            vec![ConnectionProfile {
                id: "conn-a".to_owned(),
                name: "Isolated fixture".to_owned(),
                engine: "sqlite".to_owned(),
                host: None,
            }]
        } else {
            Vec::new()
        });
        state.active = Section::Settings;
        state.set_settings_section("mcpServer");
        Runtime::new(
            state,
            crate::app::view,
            size,
            Env {
                system_dark,
                scale: 1.0,
            },
        )
    }

    #[test]
    fn canonical_receipt_moves_baseline_status_and_one_time_token() {
        let mut state = AppState::default();
        let mut delivered = snapshot();
        delivered.settings.http_enabled = true;
        delivered.settings.http_port = 8423;
        delivered.settings.disabled_tools = vec!["query".to_owned()];
        delivered.settings.allowed_connection_ids = vec!["c1".to_owned()];
        delivered.settings.allowed_databases = vec!["db".to_owned()];
        delivered.settings.allowed_namespaces = vec!["public".to_owned()];
        delivered.status.enabled = true;
        delivered.status.running = true;
        delivered.status.port = Some(8423);
        delivered.status.configured_port = 8423;
        delivered.status.transport = McpHttpTransport::Http;
        delivered.status.url = Some("http://127.0.0.1:8423/mcp".to_owned());
        delivered.status.token_configured = true;
        delivered.status.token_last4 = Some("e123".to_owned());
        delivered.status.token = Some("synthetic-once-token-e123".to_owned());
        let tools = delivered.settings.disabled_tools.as_ptr();
        let ids = delivered.settings.allowed_connection_ids.as_ptr();
        let dbs = delivered.settings.allowed_databases.as_ptr();
        let namespaces = delivered.settings.allowed_namespaces.as_ptr();
        let url = delivered.status.url.as_ref().unwrap().as_ptr();
        let last4 = delivered.status.token_last4.as_ref().unwrap().as_ptr();
        let token = delivered.status.token.as_ref().unwrap().as_ptr();
        apply_snapshot(&mut state, delivered);
        let section = &mut state.settings.native_mcp_settings;
        assert_eq!(section.settings.disabled_tools.as_ptr(), tools);
        assert_eq!(section.settings.allowed_connection_ids.as_ptr(), ids);
        assert_eq!(section.settings.allowed_databases.as_ptr(), dbs);
        assert_eq!(section.settings.allowed_namespaces.as_ptr(), namespaces);
        let status = section.http_status.as_ref().unwrap();
        assert_eq!(status.url.as_ref().unwrap().as_ptr(), url);
        assert_eq!(status.token_last4.as_ref().unwrap().as_ptr(), last4);
        assert!(status.token.is_none());
        assert_eq!(section.http_token.as_ref().unwrap().as_ptr(), token);
        assert!(!section.tools_dirty());
        assert!(!section.scope_dirty());
        section.disabled_tools.clear();
        assert!(section.tools_dirty());
        assert_eq!(
            section.settings.disabled_tools,
            ["query"],
            "draft is separate from receipt"
        );

        let mut poll = section.http_status.clone().unwrap();
        poll.token = Some("unexpected-poll-token".to_owned());
        section.deliver_http_status(Some(poll));
        assert!(section.http_status.as_ref().unwrap().token.is_none());
        assert_eq!(section.http_token.as_ref().unwrap().as_ptr(), token);
        let readback = NativeMcpServerSnapshot {
            settings: section.settings.clone(),
            status: section.http_status.clone().unwrap(),
        };
        apply_snapshot(&mut state, readback);
        assert_eq!(
            state
                .settings.native_mcp_settings
                .http_token
                .as_ref()
                .unwrap()
                .as_ptr(),
            token
        );
        assert!(!state.settings.native_mcp_settings.tools_dirty());
        let mut disabled = snapshot();
        disabled.status.token = Some("unexpected-disabled-token".to_owned());
        apply_snapshot(&mut state, disabled);
        assert!(state.settings.native_mcp_settings.http_token.is_none());
        assert!(state
            .settings.native_mcp_settings
            .http_status
            .as_ref()
            .unwrap()
            .token
            .is_none());
    }

    #[test]
    fn refused_permission_write_and_readback_never_replace_confirmed_policy() {
        let shared = Rc::new(RefCell::new(snapshot()));
        let refuse = Rc::new(Cell::new(false));
        let mut state = AppState::default();
        state.desktop = Box::new(Fixture(shared.clone(), false, Some(refuse.clone())));
        state.active = Section::Settings;
        state.set_settings_section("mcpServer");
        let mut rt = Runtime::new(
            state,
            crate::app::view,
            (960.0, 900.0),
            Env::new(false, 1.0),
        );
        rt.frame(0.0);
        refuse.set(true);
        press(&mut rt, "mcp-permission-radio-read_only");
        assert_eq!(
            shared.borrow().settings.permission_mode,
            datazen_ui_api::McpPermissionMode::SafeWrite
        );
        assert_eq!(
            rt.state.settings.native_mcp_settings.settings.permission_mode,
            datazen_ui_api::McpPermissionMode::SafeWrite
        );
        assert_eq!(
            rt.state.settings.native_mcp_settings.http_error.as_deref(),
            Some("isolated write refused")
        );
    }

    #[test]
    fn native_route_renders_http_policy_tools_and_scope_then_persists() {
        let shared = Rc::new(RefCell::new(snapshot()));
        let mut rt = runtime(shared.clone(), false, (960.0, 900.0), true);
        rt.frame(0.0);

        for key in [
            "settings-page",
            "settings-nav-mcpServer",
            "settings-content",
            "mcp-settings-section",
            "mcp-http-block",
            "mcp-permission-list",
            "mcp-allowlist-conn-a",
            "mcp-scope-row",
            "mcp-tools-list",
            "mcp-http-toggle",
        ] {
            assert!(rt.find(key).is_some(), "missing Native MCP control {key}");
        }
        for key in ["mcp-stdio-toggle", "mcp-agent-snippet", "mcp-audit"] {
            assert!(
                rt.find(key).is_none(),
                "unexpected unsupported control {key}"
            );
        }

        press(&mut rt, "mcp-http-toggle");
        assert!(shared.borrow().status.running);
        assert!(shared.borrow().status.token_configured);
        assert_eq!(
            rt.state.settings.native_mcp_settings.http_token.as_deref(),
            Some("isolated-test-token-e123")
        );

        press(&mut rt, "mcp-allowlist-conn-a");
        rt.update(|state, _| {
            state.settings.native_mcp_settings.database_scope = TextEdit::new("app, archive, app");
            state.settings.native_mcp_settings.namespace_scope = TextEdit::new("public");
        });
        rt.frame(1.0 / 60.0);
        press(&mut rt, "mcp-scope-save");
        assert_eq!(
            shared.borrow().settings.allowed_databases,
            vec!["app", "archive"]
        );
        assert_eq!(shared.borrow().settings.allowed_namespaces, vec!["public"]);
        assert!(rt.state.settings.native_mcp_settings.scope_saved_until.is_some());

        press(&mut rt, "mcp-tools-disable-all");
        press(&mut rt, "mcp-tools-save");
        assert_eq!(shared.borrow().settings.disabled_tools, vec!["query"]);
        assert!(rt.state.settings.native_mcp_settings.saved_until.is_some());
        assert_eq!(
            shared.borrow().settings.allowed_connection_ids,
            vec!["conn-a"]
        );
    }

    #[test]
    fn http_controls_use_only_host_receipts_for_port_token_and_policy() {
        let shared = Rc::new(RefCell::new(snapshot()));
        let mut rt = runtime(shared.clone(), false, (1440.0, 1200.0), true);
        rt.frame(0.0);
        assert!(!shared.borrow().settings.http_enabled);
        assert!(rt.find("mcp-http-token").is_none());
        assert!(rt.find("mcp-stdio-toggle").is_none());
        assert!(rt.find("mcp-stdio-status").is_none());
        assert!(rt.find("mcp-agent-snippet").is_none());
        assert!(rt.find("mcp-audit").is_none());

        press(&mut rt, "mcp-permission-radio-read_only");
        assert_eq!(
            shared.borrow().settings.permission_mode,
            datazen_ui_api::McpPermissionMode::ReadOnly
        );
        press(&mut rt, "mcp-http-toggle");
        assert_eq!(shared.borrow().settings.http_port, 0);
        assert_eq!(shared.borrow().status.port, Some(43127));
        assert!(rt.find("mcp-http-actual-port").is_some());
        assert!(rt.find("mcp-http-token-once").is_some());
        assert!(rt.find("mcp-http-copy").is_some());

        rt.update(|state, _| {
            state.settings.native_mcp_settings.http_port = TextEdit::new("8423");
        });
        rt.frame(0.0);
        assert_eq!(shared.borrow().settings.http_port, 0);
        press(&mut rt, "mcp-http-apply-port");
        assert_eq!(shared.borrow().settings.http_port, 8423);
        assert_eq!(rt.state.settings.native_mcp_settings.settings.http_port, 8423);
        press(&mut rt, "mcp-http-regenerate");
        assert_eq!(
            rt.state.settings.native_mcp_settings.http_token.as_deref(),
            Some("isolated-test-token-e456")
        );
        assert!(rt
            .state
            .settings.native_mcp_settings
            .http_status
            .as_ref()
            .unwrap()
            .token
            .is_none());
        press(&mut rt, "mcp-http-toggle");
        assert!(!shared.borrow().status.running);
        assert!(!shared.borrow().settings.http_enabled);
        assert!(rt.state.settings.native_mcp_settings.http_token.is_none());
        assert!(rt.find("mcp-http-token").is_none());
        assert!(rt.find("mcp-http-copy").is_none());
    }

    #[test]
    fn invalid_port_keeps_server_disabled_and_shows_the_error() {
        for system_dark in [false, true] {
            let shared = Rc::new(RefCell::new(snapshot()));
            let mut rt = runtime(shared.clone(), system_dark, (960.0, 900.0), true);
            rt.update(|state, _| {
                state.settings.native_mcp_settings.http_port = TextEdit::new("65536");
            });
            rt.frame(0.0);
            press(&mut rt, "mcp-http-toggle");

            assert!(!shared.borrow().settings.http_enabled);
            assert_eq!(
                rt.state.settings.native_mcp_settings.http_error.as_deref(),
                Some("mcp.http.portInvalid")
            );
            assert!(rt.find("mcp-http-error").is_some());
        }
    }

    #[test]
    fn dark_native_route_renders_distinct_theme_and_live_controls() {
        fn rendered_window(system_dark: bool, width: f32, height: f32) -> Vec<u8> {
            let shared = Rc::new(RefCell::new(snapshot()));
            let mut rt = runtime(shared, system_dark, (width, height), false);
            rt.frame(0.0);
            assert_eq!(rt.state.shell.system_dark.get(), system_dark);
            assert!(rt.find("datazen-root").is_some());
            let pixels = rt
                .capture_subtree_pixels("datazen-root")
                .expect("Native MCP Settings window must render in the CPU Runtime");
            let size = pixels.size();
            let rgba = pixels.rgba();
            if let Some(directory) = std::env::var_os("DATAZEN_NATIVE_MCP_PIXEL_DIR") {
                let directory = std::path::PathBuf::from(directory);
                std::fs::create_dir_all(&directory)
                    .expect("Native MCP window capture directory must be writable");
                let theme = if system_dark { "dark" } else { "light" };
                std::fs::write(
                    directory.join(format!("native-mcp-server-{theme}-{width}x{height}.rgba")),
                    &rgba,
                )
                .expect("Native MCP window capture must be writable");
                std::fs::write(
                    directory.join(format!("native-mcp-server-{theme}-{width}x{height}.size")),
                    format!("{} {}\n", size.0, size.1),
                )
                .expect("Native MCP window dimensions must be writable");
            }
            rgba
        }

        let light = rendered_window(false, 960.0, 640.0);
        let dark = rendered_window(true, 960.0, 640.0);
        assert!(!light.is_empty(), "Light Native window has no pixels");
        assert!(!dark.is_empty(), "Dark Native window has no pixels");
        assert_ne!(
            dark, light,
            "Dark Native MCP window must use dark theme colors"
        );

        let shared = Rc::new(RefCell::new(snapshot()));
        let mut rt = runtime(shared.clone(), true, (960.0, 900.0), true);
        rt.frame(0.0);
        for key in [
            "mcp-http-block",
            "mcp-permission-list",
            "mcp-allowlist-conn-a",
            "mcp-scope-row",
            "mcp-tools-list",
            "mcp-http-toggle",
        ] {
            assert!(
                rt.find(key).is_some(),
                "missing Dark Native MCP control {key}"
            );
        }
        let apply_port_y = rt
            .find("mcp-http-apply-port")
            .expect("Dark Native Apply port control must be mounted")
            .1;
        let port_hint_y = rt
            .find("mcp-http-port-hint")
            .expect("Dark Native port hint must be mounted")
            .1;
        assert!(
            port_hint_y > apply_port_y,
            "port hint must wrap below the controls at the 960 px reference width"
        );

        press(&mut rt, "mcp-http-toggle");
        assert!(shared.borrow().status.running);
        assert!(shared.borrow().status.token_configured);
        assert_eq!(
            rt.state.settings.native_mcp_settings.http_token.as_deref(),
            Some("isolated-test-token-e123")
        );
        press(&mut rt, "mcp-http-toggle");
        assert!(!shared.borrow().status.running);
        assert!(!shared.borrow().settings.http_enabled);

        press(&mut rt, "mcp-allowlist-conn-a");
        rt.update(|state, _| {
            state.settings.native_mcp_settings.database_scope =
                TextEdit::new("e2e_db_alpha, e2e_db_beta, e2e_db_alpha");
            state.settings.native_mcp_settings.namespace_scope =
                TextEdit::new("public, e2e_namespace, public");
        });
        rt.frame(1.0 / 60.0);
        press(&mut rt, "mcp-scope-save");
        assert_eq!(
            shared.borrow().settings.allowed_databases,
            ["e2e_db_alpha", "e2e_db_beta"]
        );
        assert_eq!(
            shared.borrow().settings.allowed_namespaces,
            ["public", "e2e_namespace"]
        );
        assert_eq!(shared.borrow().settings.allowed_connection_ids, ["conn-a"]);

        press(&mut rt, "mcp-permission-radio-read_only");
        assert_eq!(
            shared.borrow().settings.permission_mode,
            datazen_ui_api::McpPermissionMode::ReadOnly
        );
        press(&mut rt, "mcp-tools-disable-all");
        press(&mut rt, "mcp-tools-save");
        assert_eq!(shared.borrow().settings.disabled_tools, ["query"]);

        super::enter(&mut rt.state);
        assert_eq!(
            rt.state.settings.native_mcp_settings.settings.allowed_databases,
            vec!["e2e_db_alpha".to_owned(), "e2e_db_beta".to_owned()]
        );
        assert_eq!(
            rt.state.settings.native_mcp_settings.settings.permission_mode,
            datazen_ui_api::McpPermissionMode::ReadOnly
        );
        assert_eq!(rt.state.settings.native_mcp_settings.disabled_tools, ["query"]);
    }
}
