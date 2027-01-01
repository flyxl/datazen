//! Live host wiring for the React-port MCP Client settings section.

use std::rc::Rc;

use datazen_ui_api::{
    AdapterDelivery, AdapterJob, McpServerConfig, McpServerTransport, NativeMcpClientAction,
    NativeMcpClientInventoryError, NativeMcpClientSnapshot,
};
use rune::{tok, El, TextEdit};

use super::mcp_client_section::McpClientSection;
use super::mcp_client_section_state::{
    McpClientSectionState, McpClientStatus as VisibleMcpClientStatus, McpServerConfigVm,
    McpTransport, SavePlan,
};
use crate::{types::Section, AppState};

fn from_config(config: McpServerConfig) -> McpServerConfigVm {
    McpServerConfigVm {
        id: config.id,
        name: config.name,
        transport: McpTransport::Stdio,
        command: config.command.unwrap_or_default(),
        args: config.args.unwrap_or_default(),
        env: config.env.unwrap_or_default(),
        enabled: config.enabled,
        enabled_for_ai: config.enabled_for_ai.unwrap_or(true),
    }
}

fn to_config(config: &McpServerConfigVm) -> McpServerConfig {
    McpServerConfig {
        id: config.id.clone(),
        name: config.name.clone(),
        transport: McpServerTransport::Stdio,
        command: Some(config.command.clone()),
        args: Some(config.args.clone()),
        env: Some(config.env.clone()),
        enabled: config.enabled,
        enabled_for_ai: Some(config.enabled_for_ai),
    }
}

pub(crate) fn enter(state: &mut AppState) {
    state.native_mcp_client = McpClientSectionState::default();
    state.native_mcp_inventory = None;
    match state.desktop.read_native_mcp_client_configs() {
        Ok(configs) => {
            state.native_mcp_client.available = true;
            state.native_mcp_client.saved_configs = configs.into_iter().map(from_config).collect();
            queue_action(state, NativeMcpClientAction::Refresh);
        }
        Err(error) => {
            // A mixed inventory can have valid names even when the full editor
            // cannot round-trip every transport. Never save a partial list.
            state.native_mcp_client.available =
                !matches!(error, NativeMcpClientInventoryError::UnsupportedHost);
            state.native_mcp_inventory = Some(state.desktop.read_native_mcp_client_inventory());
        }
    }
}

pub(crate) fn view(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    if state.native_mcp_inventory.is_some() || !state.native_mcp_client.available {
        return super::mcp_client_inventory_live::view(state, theme, dark);
    }

    let env_key: Rc<dyn for<'x> Fn(&'x mut AppState, usize) -> &'x mut TextEdit> =
        Rc::new(|state: &mut AppState, index: usize| {
            &mut state.native_mcp_client.env_rows[index].key
        });
    let env_value: Rc<dyn for<'x> Fn(&'x mut AppState, usize) -> &'x mut TextEdit> =
        Rc::new(|state: &mut AppState, index: usize| {
            &mut state.native_mcp_client.env_rows[index].value
        });
    let mut layer = Vec::new();
    McpClientSection::new(
        &state.native_mcp_client,
        dark,
        |state: &mut AppState| &mut state.native_mcp_client.draft.id,
        |state: &mut AppState| &mut state.native_mcp_client.draft.name,
        |state: &mut AppState| &mut state.native_mcp_client.draft.command,
        |state: &mut AppState| &mut state.native_mcp_client.draft.args,
        env_key,
        env_value,
    )
    .on_connect(|state, id| queue_action(state, NativeMcpClientAction::Connect(id)))
    .on_disconnect(|state, id| queue_action(state, NativeMcpClientAction::Disconnect(id)))
    .on_toggle_enabled(toggle_enabled)
    .on_draft_enabled(|state, enabled| state.native_mcp_client.set_draft_enabled(enabled))
    .on_draft_enabled_for_ai(|state, enabled| {
        state.native_mcp_client.set_draft_enabled_for_ai(enabled)
    })
    .on_edit(|state, id| state.native_mcp_client.start_edit(&id))
    .on_delete(delete_config)
    .on_add_server(|state| state.native_mcp_client.start_add())
    .on_save(save_draft)
    .on_cancel(|state| state.native_mcp_client.close_form())
    .on_add_env(|state| state.native_mcp_client.add_env_row())
    .on_remove_env(|state, index| state.native_mcp_client.remove_env_row(index))
    .on_clear_mcp_error(|state| state.native_mcp_client.mcp_error = None)
    .on_clear_server_error(|state, id| {
        state.native_mcp_client.mcp_server_errors.remove(&id);
    })
    .on_toggle_tools(|state, id| state.native_mcp_client.toggle_server_tools(&id))
    .build(&mut layer)
}

/// Retain only the IDs/actions required after a successful persistence
/// receipt, in the same connected-server order. Do not clone configurations
/// (which can contain private environment values) to derive this plan.
fn reconnect_actions(
    previous: &[McpServerConfigVm],
    next: &[McpServerConfigVm],
    connected: &[VisibleMcpClientStatus],
) -> Vec<NativeMcpClientAction> {
    let mut actions = Vec::new();
    for server in connected {
        let old = previous.iter().find(|config| config.id == server.server_id);
        let current = next.iter().find(|config| config.id == server.server_id);
        if old != current || current.is_none_or(|config| !config.enabled) {
            actions.push(NativeMcpClientAction::Disconnect(server.server_id.clone()));
            if old != current && current.is_some_and(|config| config.enabled) {
                actions.push(NativeMcpClientAction::Connect(server.server_id.clone()));
            }
        }
    }
    actions
}

fn save_configs(state: &mut AppState, next: Vec<McpServerConfigVm>) -> bool {
    match state
        .desktop
        .save_native_mcp_client_configs(next.iter().map(to_config).collect())
    {
        Ok(()) => {
            let section = &mut state.native_mcp_client;
            let actions = reconnect_actions(&section.saved_configs, &next, &section.mcp_servers);
            section.saved_configs = next;
            section.mcp_error = None;
            for action in actions {
                queue_action(state, action);
            }
            true
        }
        Err(error) => {
            state.native_mcp_client.mcp_error = Some(match error {
                NativeMcpClientInventoryError::UnreadableSettings => {
                    "Could not save MCP client settings.".to_owned()
                }
                NativeMcpClientInventoryError::InvalidInventory => {
                    "The MCP client settings are invalid.".to_owned()
                }
                NativeMcpClientInventoryError::UnsupportedHost => {
                    "MCP client settings are unavailable in this host.".to_owned()
                }
            });
            false
        }
    }
}

fn save_draft(state: &mut AppState) {
    if let SavePlan::Save { next } = state.native_mcp_client.begin_save() {
        if save_configs(state, next) {
            state.native_mcp_client.note_save_ok();
        } else {
            state.native_mcp_client.note_save_failed();
        }
    }
}

fn delete_config(state: &mut AppState, id: String) {
    let plan = state.native_mcp_client.delete_plan(&id);
    if save_configs(state, plan.next) {
        state
            .native_mcp_client
            .mcp_server_errors
            .remove(&plan.clear_server_error_id);
    }
}

fn toggle_enabled(state: &mut AppState, id: String, enabled: bool) {
    let next = state.native_mcp_client.toggle_enabled_plan(&id, enabled);
    save_configs(state, next);
}

fn queue_action(state: &mut AppState, action: NativeMcpClientAction) {
    let section = &mut state.native_mcp_client;
    if section.pending_epoch.is_some() {
        section.queued_actions.push(action);
        return;
    }
    submit_action(state, action);
}

fn submit_action(state: &mut AppState, action: NativeMcpClientAction) {
    let section = &mut state.native_mcp_client;
    section.next_epoch = section.next_epoch.wrapping_add(1).max(1);
    let epoch = section.next_epoch;
    section.pending_epoch = Some(epoch);
    if let NativeMcpClientAction::Connect(id) = &action {
        section.mcp_connecting = true;
        section.mcp_connecting_server_id = Some(id.clone());
        section.mcp_server_errors.remove(id);
        section.mcp_error = None;
    }
    let accepted = state
        .desktop
        .begin_job(AdapterJob::NativeMcpClient { epoch, action });
    if !accepted {
        section.pending_epoch = None;
        section.mcp_connecting = false;
        section.mcp_connecting_server_id = None;
        section.mcp_error = Some("The MCP client worker is unavailable.".to_owned());
    }
}

pub(crate) fn deliver(
    state: &mut AppState,
    epoch: u64,
    action: NativeMcpClientAction,
    result: Result<NativeMcpClientSnapshot, String>,
) {
    let section = &mut state.native_mcp_client;
    if section.pending_epoch != Some(epoch) {
        return;
    }
    section.pending_epoch = None;
    section.mcp_connecting = false;
    section.mcp_connecting_server_id = None;
    match result {
        Ok(snapshot) => {
            section.deliver_servers(
                snapshot
                    .servers
                    .into_iter()
                    .map(|server| datazen_ui_api::WebMcpConnectedServer {
                        server_id: server.server_id,
                        server_name: server.server_name,
                        tool_count: server.tools_count,
                    })
                    .collect(),
            );
            section.deliver_tools(
                snapshot
                    .tools
                    .into_iter()
                    .map(|tool| datazen_ui_api::WebMcpToolInfo {
                        server_id: tool.server_id,
                        server_name: tool.server_name,
                        tool_name: tool.tool_name,
                        qualified_name: tool.qualified_name,
                        description: tool.description,
                        input_schema: tool.input_schema,
                    })
                    .collect(),
            );
            if let NativeMcpClientAction::Connect(id) = &action {
                section.mcp_server_errors.remove(id);
            }
            section.mcp_error = None;
        }
        Err(error) => match action {
            NativeMcpClientAction::Connect(id) => {
                section.mcp_server_errors.insert(id, error);
            }
            NativeMcpClientAction::Refresh | NativeMcpClientAction::Disconnect(_) => {
                section.mcp_error = Some(error);
            }
        },
    }
    if let Some(next) =
        (!section.queued_actions.is_empty()).then(|| section.queued_actions.remove(0))
    {
        submit_action(state, next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{
        AdapterDelivery, AdapterJob, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter,
        McpClientStatus, NativeMcpClientInventoryError, NativeMcpClientSnapshot, TablePage,
    };
    use rune::{Env, Runtime};
    use std::{cell::RefCell, rc::Rc};

    struct Fixture {
        configs: Rc<RefCell<Vec<McpServerConfig>>>,
        jobs: Rc<RefCell<Vec<AdapterJob>>>,
        refuse_save: bool,
    }

    datazen_ui_api::default_desktop_ports!(Fixture, except McpPort);

    impl datazen_ui_api::ports::ConnectionPort for Fixture {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(Vec::new())
        }
    }

    impl datazen_ui_api::ports::McpPort for Fixture {
        fn read_native_mcp_client_configs(
            &self,
        ) -> Result<Vec<McpServerConfig>, NativeMcpClientInventoryError> {
            Ok(self.configs.borrow().clone())
        }

        fn save_native_mcp_client_configs(
            &mut self,
            configs: Vec<McpServerConfig>,
        ) -> Result<(), NativeMcpClientInventoryError> {
            if self.refuse_save {
                return Err(NativeMcpClientInventoryError::UnreadableSettings);
            }
            *self.configs.borrow_mut() = configs;
            Ok(())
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
            Err("not used".into())
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            Err("not used".into())
        }
    }

    impl DesktopAdapter for Fixture {
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            self.jobs.borrow_mut().push(job);
            true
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

    fn capture_window(rt: &mut Runtime<AppState>, system_dark: bool, state_name: &str) {
        let Some(directory) = std::env::var_os("DATAZEN_NATIVE_MCP_CLIENT_PIXEL_DIR") else {
            return;
        };
        let pixels = rt
            .capture_subtree_pixels("datazen-root")
            .expect("Native MCP Client window must render in the CPU Runtime");
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory)
            .expect("Native MCP Client capture directory must be writable");
        let theme = if system_dark { "dark" } else { "light" };
        std::fs::write(
            directory.join(format!(
                "native-mcp-client-{theme}-{state_name}-960x900.rgba"
            )),
            pixels.rgba(),
        )
        .expect("Native MCP Client window capture must be writable");
        let size = pixels.size();
        std::fs::write(
            directory.join(format!(
                "native-mcp-client-{theme}-{state_name}-960x900.size"
            )),
            format!("{} {}\n", size.0, size.1),
        )
        .expect("Native MCP Client window dimensions must be writable");
    }

    fn exercise_actual_settings_route(system_dark: bool) {
        let configs = Rc::new(RefCell::new(Vec::new()));
        let jobs = Rc::new(RefCell::new(Vec::new()));
        let mut state = AppState::default();
        state.desktop = Box::new(Fixture {
            configs: configs.clone(),
            jobs: jobs.clone(),
            refuse_save: false,
        });
        state.active = Section::Settings;
        state.set_settings_section("mcpClient");
        let mut rt = Runtime::new(
            state,
            crate::app::view,
            (960.0, 900.0),
            Env {
                system_dark,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        assert!(rt.find("mcp-client-section").is_some());
        let (epoch, action) = match jobs.borrow_mut().remove(0) {
            AdapterJob::NativeMcpClient { epoch, action } => (epoch, action),
            _ => panic!("unexpected MCP client initialization job"),
        };
        assert_eq!(action, NativeMcpClientAction::Refresh);
        rt.update(|state, _| {
            state.deliver_host_job(AdapterDelivery::NativeMcpClient {
                epoch,
                action,
                result: Ok(NativeMcpClientSnapshot::default()),
            })
        });
        rt.frame(1.0 / 60.0);

        press(&mut rt, "mcp-add-server");
        assert!(
            rt.state.native_mcp_client.show_form,
            "add action opens the form"
        );
        capture_window(&mut rt, system_dark, "form");
        rt.state.native_mcp_client.draft.id = rune::TextEdit::new("e2e-mcp-test");
        rt.state.native_mcp_client.draft.name = rune::TextEdit::new("E2E MCP");
        rt.state.native_mcp_client.draft.command = rune::TextEdit::new("/usr/bin/python3");
        rt.state.native_mcp_client.draft.args = rune::TextEdit::new("-u\n-c\nfixture");
        rt.frame(1.0 / 60.0);
        assert!(
            !rt.state.native_mcp_client.save_disabled(),
            "valid fixture can be saved"
        );
        press(&mut rt, "mcp-save");
        assert_eq!(configs.borrow().len(), 1);
        assert_eq!(configs.borrow()[0].id, "e2e-mcp-test");
        assert_eq!(
            configs.borrow()[0].command.as_deref(),
            Some("/usr/bin/python3")
        );
        assert_eq!(
            configs.borrow()[0].args.clone().unwrap_or_default(),
            vec!["-u".to_owned(), "-c".to_owned(), "fixture".to_owned()]
        );
        assert!(!rt.state.native_mcp_client.show_form);
        assert!(rt.find("mcp-config-connect-e2e-mcp-test").is_some());

        press(&mut rt, "mcp-config-connect-e2e-mcp-test");
        let (epoch, action) = match jobs.borrow_mut().remove(0) {
            AdapterJob::NativeMcpClient { epoch, action } => (epoch, action),
            _ => panic!("unexpected MCP client connect job"),
        };
        assert_eq!(
            action,
            NativeMcpClientAction::Connect("e2e-mcp-test".into())
        );
        rt.update(|state, _| {
            state.deliver_host_job(AdapterDelivery::NativeMcpClient {
                epoch,
                action,
                result: Ok(NativeMcpClientSnapshot {
                    servers: vec![McpClientStatus {
                        server_id: "e2e-mcp-test".into(),
                        server_name: "E2E MCP".into(),
                        tools_count: 1,
                    }],
                    tools: vec![datazen_ui_api::McpToolInfo {
                        server_id: "e2e-mcp-test".into(),
                        server_name: "E2E MCP".into(),
                        tool_name: "fixture_echo".into(),
                        qualified_name: "mcp/e2e-mcp-test/fixture_echo".into(),
                        description: Some("isolated test tool".into()),
                        input_schema: serde_json::json!({"type":"object"}),
                    }],
                }),
            })
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.native_mcp_client.mcp_servers.len(), 1);
        assert!(
            rt.find("mcp-runtime-server-e2e-mcp-test").is_some(),
            "runtime keys: {:?}",
            rt.elements()
                .iter()
                .filter_map(|element| element.key.as_deref())
                .filter(|key| key.contains("runtime") || key.contains("fixture"))
                .collect::<Vec<_>>()
        );
        press(&mut rt, "mcp-server-tools-toggle-e2e-mcp-test");
        assert!(rt
            .find("mcp-server-tool-mcp/e2e-mcp-test/fixture_echo")
            .is_some());

        capture_window(&mut rt, system_dark, "connected");

        press(&mut rt, "mcp-server-disconnect-e2e-mcp-test");
        let (epoch, action) = match jobs.borrow_mut().remove(0) {
            AdapterJob::NativeMcpClient { epoch, action } => (epoch, action),
            _ => panic!("unexpected MCP client disconnect job"),
        };
        assert_eq!(
            action,
            NativeMcpClientAction::Disconnect("e2e-mcp-test".into())
        );
        rt.update(|state, _| {
            state.deliver_host_job(AdapterDelivery::NativeMcpClient {
                epoch,
                action,
                result: Ok(NativeMcpClientSnapshot::default()),
            })
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.native_mcp_client.mcp_servers.is_empty());
        assert!(rt.find("mcp-config-connect-e2e-mcp-test").is_some());

        press(&mut rt, "mcp-config-connect-e2e-mcp-test");
        let (epoch, action) = match jobs.borrow_mut().remove(0) {
            AdapterJob::NativeMcpClient { epoch, action } => (epoch, action),
            _ => panic!("unexpected MCP client failed-connect job"),
        };
        rt.update(|state, _| {
            state.deliver_host_job(AdapterDelivery::NativeMcpClient {
                epoch,
                action,
                result: Err("synthetic isolated failure".into()),
            })
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.find("mcp-config-error-e2e-mcp-test").is_some());
        assert!(rt.find("mcp-config-reconnect-e2e-mcp-test").is_some());
        press(&mut rt, "mcp-config-switch-e2e-mcp-test");
        assert!(!configs.borrow()[0].enabled);
        assert!(rt.find("mcp-config-reconnect-e2e-mcp-test").is_none());
    }

    #[test]
    fn reconnect_plan_preserves_live_order_and_uses_only_changed_or_disabled_ids() {
        let config = |id: &str, enabled: bool| McpServerConfigVm {
            id: id.into(),
            enabled,
            ..Default::default()
        };
        let previous = vec![
            config("same", true),
            config("changed", true),
            config("disabled", true),
            config("removed", true),
            config("already-disabled", false),
        ];
        let mut next = vec![
            config("same", true),
            config("changed", true),
            config("disabled", false),
            config("already-disabled", false),
            config("new", true),
        ];
        next[1].command = "synthetic-updated-command".into();
        let connected = [
            "removed",
            "same",
            "changed",
            "disabled",
            "unknown",
            "already-disabled",
        ]
        .into_iter()
        .map(|id| VisibleMcpClientStatus {
            server_id: id.into(),
            server_name: id.into(),
            tool_count: 1,
        })
        .collect::<Vec<_>>();
        use NativeMcpClientAction::{Connect, Disconnect};
        assert_eq!(
            reconnect_actions(&previous, &next, &connected),
            [
                Disconnect("removed".into()),
                Disconnect("changed".into()),
                Connect("changed".into()),
                Disconnect("disabled".into()),
                Disconnect("unknown".into()),
                Disconnect("already-disabled".into()),
            ]
        );
        // An offline newly configured server is not implicitly connected.
        assert!(reconnect_actions(&previous, &next, &[]).is_empty());
    }

    #[test]
    fn refused_config_save_retains_draft_inventory_and_schedules_no_actions() {
        let original = McpServerConfigVm {
            id: "fixture".into(),
            name: "Fixture".into(),
            command: "synthetic-unused-command".into(),
            ..Default::default()
        };
        let configs = Rc::new(RefCell::new(vec![to_config(&original)]));
        let jobs = Rc::new(RefCell::new(Vec::new()));
        let mut state = AppState::default();
        state.desktop = Box::new(Fixture {
            configs: configs.clone(),
            jobs: jobs.clone(),
            refuse_save: true,
        });
        let section = &mut state.native_mcp_client;
        section.saved_configs = vec![original.clone()];
        section.mcp_servers = vec![VisibleMcpClientStatus {
            server_id: original.id.clone(),
            server_name: original.name.clone(),
            tool_count: 1,
        }];
        section.start_edit("fixture");
        section.draft.command = TextEdit::new("synthetic-updated-unused-command");
        save_draft(&mut state);
        let section = &state.native_mcp_client;
        assert_eq!(section.saved_configs, [original]);
        assert_eq!(
            configs.borrow()[0].command.as_deref(),
            Some("synthetic-unused-command")
        );
        assert!(section.show_form && !section.saving);
        assert_eq!(
            section.draft.command.text,
            "synthetic-updated-unused-command"
        );
        assert!(section.mcp_error.is_some());
        assert!(section.pending_epoch.is_none() && section.queued_actions.is_empty());
        assert!(jobs.borrow().is_empty());
    }

    #[test]
    fn actual_settings_route_saves_config_and_delivers_live_tools() {
        exercise_actual_settings_route(false);
    }

    #[test]
    fn dark_settings_route_saves_config_and_delivers_live_tools() {
        exercise_actual_settings_route(true);
    }
}
