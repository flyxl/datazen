
use std::rc::Rc;

use rune::{col, El, Env, Runtime, TextEdit};

use datazen_ui::views::mcp_settings_section::McpSettingsSection;
use datazen_ui::views::mcp_settings_section_state::{
    build_mcp_agent_snippet, format_mcp_cli_command, ApplyPortPlan, HttpTogglePlan, McpAgentTarget,
    McpAuditDecision, McpAuditRecordVm, McpConnectionVm, McpPermissionMode,
    McpSettingsSectionState, MCP_COPIED_WINDOW, MCP_SAVED_WINDOW,
};
use datazen_ui_api::{McpHttpStatus, McpHttpTransport, NativeMcpServerSettings};

fn status(running: bool, enabled: bool, port: u16) -> McpHttpStatus {
    McpHttpStatus {
        running,
        enabled,
        transport: if running {
            McpHttpTransport::Http
        } else {
            McpHttpTransport::None
        },
        token: None,
        port: Some(port),
        configured_port: port,
        token_last4: Some("ab12".to_owned()),
        token_configured: true,
        url: Some(format!("http://127.0.0.1:{port}")),
    }
}

fn audit_row(id: &str, decision: McpAuditDecision) -> McpAuditRecordVm {
    McpAuditRecordVm {
        id: id.to_owned(),
        principal_id: "agent".to_owned(),
        connection_id: Some("conn-1".to_owned()),
        database_name: Some("app".to_owned()),
        namespace: None,
        tool: "query".to_owned(),
        decision,
        row_count: Some(3),
        request_id: Some("req-9".to_owned()),
        created_at: "2026-11-21T00:00:00Z".to_owned(),
    }
}

#[derive(Clone)]
struct AuditState {
    section: McpSettingsSectionState,
    dark: bool,
    now: f64,
    http_toggles: Vec<bool>,
    ports_applied: usize,
    regenerated: usize,
    permissions: Vec<McpPermissionMode>,
    tools_toggled: Vec<String>,
    allowed_toggled: Vec<String>,
    enable_alls: usize,
    disable_alls: usize,
    tools_saved: usize,
    pending_disabled_tools: Vec<String>,
    scope_saved: usize,
    snippet_copies: usize,
    token_copies: usize,
    targets: Vec<McpAgentTarget>,
    audit_refreshes: usize,
}

impl AuditState {
    fn empty() -> Self {
        Self {
            section: McpSettingsSectionState::new(),
            dark: true,
            now: 100.0,
            http_toggles: Vec::new(),
            ports_applied: 0,
            regenerated: 0,
            permissions: Vec::new(),
            tools_toggled: Vec::new(),
            allowed_toggled: Vec::new(),
            enable_alls: 0,
            disable_alls: 0,
            tools_saved: 0,
            pending_disabled_tools: Vec::new(),
            scope_saved: 0,
            snippet_copies: 0,
            token_copies: 0,
            targets: Vec::new(),
            audit_refreshes: 0,
        }
    }
}

fn view(s: &AuditState, _cx: &mut rune::Cx<AuditState>) -> El {
    let mut layer = Vec::new();
    let section = McpSettingsSection::<AuditState>::new(
        &s.section,
        s.dark,
        s.now,
        "/usr/local/bin/datazen",
        |s: &mut AuditState| &mut s.section.database_scope,
        |s: &mut AuditState| &mut s.section.namespace_scope,
        |s: &mut AuditState| &mut s.section.http_port,
    )
    .on_toggle_http(|s, next| s.http_toggles.push(next))
    .on_apply_port(|s| s.ports_applied += 1)
    .on_regenerate_token(|s| s.regenerated += 1)
    .on_permission_change(|s, mode| s.permissions.push(mode))
    .on_toggle_tool(|s, tool| {
        s.tools_toggled.push(tool.clone());
        let next = s.section.toggle_tool(&tool).to_vec();
        s.pending_disabled_tools = next;
    })
    .on_toggle_allowed(|s, id| {
        s.allowed_toggled.push(id.clone());
        s.section.toggle_allowed(&id);
    })
    .on_enable_all(|s| {
        s.enable_alls += 1;
        s.section.set_all_tools_enabled(true);
    })
    .on_disable_all(|s| {
        s.disable_alls += 1;
        s.section.set_all_tools_enabled(false);
    })
    .on_save_tools(|s| {
        s.tools_saved += 1;
    })
    .on_save_scope(|s| {
        s.scope_saved += 1;
    })
    .on_copy_snippet(|s| {
        s.snippet_copies += 1;
        s.section.note_copied(s.now);
    })
    .on_copy_token(|s, _tx| {
        s.token_copies += 1;
        s.section.note_copied(s.now);
    })
    .on_set_agent_target(|s, target| {
        s.targets.push(target);
        s.section.agent_target = target;
    })
    .on_refresh_audit(|s| {
        s.audit_refreshes += 1;
    })
    .build(&mut layer);
    col().max_w(720.0).h_full().child(section).children(layer)
}

fn rt(scene: AuditState) -> Runtime<AuditState> {
    let mut rt = Runtime::new(
        scene,
        view,
        (960.0, 3200.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt
}

fn has(rt: &Runtime<AuditState>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn text_of(rt: &Runtime<AuditState>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
        .unwrap_or_default()
}

fn settle(rt: &mut Runtime<AuditState>) {
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
}

fn press(rt: &mut Runtime<AuditState>, key: &str) {
    let point = rt
        .find(key)
        .unwrap_or_else(|| panic!("{key} is laid out and pressable"));
    rt.pointer_move(point.0, point.1);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(point.0, point.1);
    rt.pointer_up(point.0, point.1);
    settle(rt);
}


#[test]
fn parse_scope_splits_trims_and_dedups() {
    let state = McpSettingsSectionState::new();
    assert_eq!(
        McpSettingsSectionState::parse_scope("app,  ops\n\napp , analytics\n"),
        ["app", "ops", "analytics"],
        "first-seen order, the duplicate app once"
    );
    assert_eq!(
        McpSettingsSectionState::parse_scope("  \n , "),
        Vec::<String>::new()
    );
    assert_eq!(McpSettingsSectionState::parse_scope("single"), ["single"]);
}

#[test]
fn parse_http_port_follows_the_number_rule() {
    let mut state = McpSettingsSectionState::new();
    state.http_port = TextEdit::new(String::new());
    assert_eq!(
        state.parse_http_port(),
        0,
        "empty is the random-port sentinel"
    );
    state.http_port = TextEdit::new("  8423 ".to_owned());
    assert_eq!(state.parse_http_port(), 8423, "whitespace trims");
    state.http_port = TextEdit::new("65536".to_owned());
    assert_eq!(state.parse_http_port(), -1, "above the range");
    state.http_port = TextEdit::new("-1".to_owned());
    assert_eq!(state.parse_http_port(), -1, "below the range");
    state.http_port = TextEdit::new("12.5".to_owned());
    assert_eq!(state.parse_http_port(), -1, "a float is not an integer");
    state.http_port = TextEdit::new("abc".to_owned());
    assert_eq!(state.parse_http_port(), -1);
    state.http_port = TextEdit::new("65535".to_owned());
    assert_eq!(state.parse_http_port(), 65535, "the top of the range");
}

#[test]
fn http_intent_validation_never_claims_a_successful_host_write() {
    let mut state = McpSettingsSectionState::new();
    state.http_port = TextEdit::new("99999".to_owned());
    assert!(matches!(
        state.begin_toggle_http(true),
        HttpTogglePlan::InvalidPort
    ));
    assert_eq!(state.http_error.as_deref(), Some("mcp.http.portInvalid"));
    assert!(!state.http_toggling);

    state.http_port = TextEdit::new("8423".to_owned());
    assert_eq!(
        state.begin_toggle_http(true),
        HttpTogglePlan::Enable { port: 8423 }
    );
    assert!(state.http_toggling);
    assert_eq!(state.begin_toggle_http(true), HttpTogglePlan::Refused);
    assert!(!state.settings.http_enabled);
    assert!(state.http_status.is_none());
    assert!(state.http_token.is_none());

    state.note_http_error("host refused".to_owned());
    assert!(!state.http_toggling);
    assert_eq!(state.http_error.as_deref(), Some("host refused"));
    assert!(!state.settings.http_enabled);

    state.http_port = TextEdit::new("nope".to_owned());
    assert_eq!(state.begin_apply_http_port(), ApplyPortPlan::InvalidPort);
    state.http_port = TextEdit::new("9000".to_owned());
    assert_eq!(
        state.begin_apply_http_port(),
        ApplyPortPlan::Apply { port: 9000 }
    );
    assert_ne!(state.settings.http_port, 9000);
    assert!(state.http_toggling);
}

#[test]
fn the_dirty_rules() {
    let mut state = McpSettingsSectionState::new();

    state.settings.allowed_databases = vec!["app".to_owned(), "ops".to_owned()];
    state.database_scope = TextEdit::new("ops, app".to_owned());
    assert!(
        !state.scope_dirty(),
        "the same set in another order is clean"
    );
    state.database_scope = TextEdit::new("ops, app, extra".to_owned());
    assert!(state.scope_dirty());
    state.database_scope = TextEdit::new("ops, app".to_owned());
    state.namespace_scope = TextEdit::new("public".to_owned());
    assert!(state.scope_dirty(), "the namespace side counts too");

    let mut state = McpSettingsSectionState::new();
    assert!(!state.tools_dirty());
    state.disabled_tools = vec!["t1".to_owned()];
    assert!(state.tools_dirty());
    state.settings.disabled_tools = vec!["t1".to_owned()];
    assert!(!state.tools_dirty());
    state.allowed_ids = vec!["c1".to_owned()];
    assert!(state.tools_dirty(), "the allowed side counts too");
}

#[test]
fn the_carried_agent_config_rules() {
    let cursor = build_mcp_agent_snippet(McpAgentTarget::Cursor, "/opt/datazen app");
    assert_eq!(cursor.target, McpAgentTarget::Cursor);
    assert_eq!(
        cursor.config_path_hint,
        ".cursor/mcp.json (project) or Cursor Settings → MCP"
    );
    assert!(cursor.json.contains("\"mcpServers\""));
    assert!(cursor.json.contains("\"datazen\""));
    assert!(cursor.json.contains("\"--mcp\""));
    assert!(cursor.json.contains("\"/opt/datazen app\""));
    assert!(
        cursor.json.contains("\n  \"mcpServers\""),
        "JSON.stringify(…, null, 2)"
    );
    let claude = build_mcp_agent_snippet(McpAgentTarget::Claude, "datazen");
    assert_eq!(
        claude.config_path_hint,
        "claude_desktop_config.json (Claude Desktop app support directory)"
    );

    assert_eq!(format_mcp_cli_command("datazen"), "datazen --mcp");
    assert_eq!(
        format_mcp_cli_command(""),
        "datazen --mcp",
        "the empty fallback"
    );
    assert_eq!(format_mcp_cli_command("  "), "datazen --mcp");
    assert_eq!(
        format_mcp_cli_command("/opt/my app"),
        "\"/opt/my app\" --mcp",
        "spaces quote"
    );
    assert_eq!(
        format_mcp_cli_command("\"/opt/my app\""),
        "\"/opt/my app\" --mcp",
        "already quoted stays"
    );
    assert_eq!(format_mcp_cli_command("'/x/y'"), "'/x/y' --mcp");
}

#[test]
fn the_windows_and_constants() {
    assert_eq!(MCP_COPIED_WINDOW, 2.0);
    assert_eq!(MCP_SAVED_WINDOW, 2.0);
    let mut state = McpSettingsSectionState::new();
    assert!(!state.copied(100.0));
    state.note_copied(100.0);
    assert!(state.copied(101.9));
    assert!(!state.copied(102.0), "the copy window closes at +2s");
    state.begin_save_tools(100.0);
    assert!(state.tools_saved(101.9));
    assert!(!state.tools_saved(102.0));
    state.begin_save_scope(100.0);
    assert!(state.scope_saved(101.9));
    assert!(!state.scope_saved(102.0));
}

#[test]
fn resync_seeds_the_drafts() {
    let mut state = McpSettingsSectionState::new();
    state.settings = NativeMcpServerSettings {
        disabled_tools: vec!["t1".to_owned()],
        allowed_connection_ids: vec!["c1".to_owned()],
        allowed_databases: vec!["app".to_owned(), "ops".to_owned()],
        allowed_namespaces: vec!["public".to_owned()],
        permission_mode: McpPermissionMode::ReadOnly,
        http_enabled: true,
        http_port: 8423,
    };
    state.resync_from_settings();
    assert_eq!(state.disabled_tools, ["t1"]);
    assert_eq!(state.allowed_ids, ["c1"]);
    assert_eq!(state.database_scope.text, "app, ops");
    assert_eq!(state.namespace_scope.text, "public");
    assert_eq!(state.http_port.text, "8423");
}

#[test]
fn the_membership_flips() {
    let mut state = McpSettingsSectionState::new();
    state.all_tools = vec!["t1".to_owned(), "t2".to_owned()];
    let tools = state.toggle_tool("t1");
    assert_eq!(tools, ["t1".to_owned()].as_slice());
    let returned = (tools.as_ptr(), tools[0].as_ptr());
    assert_eq!(
        returned,
        (state.disabled_tools.as_ptr(), state.disabled_tools[0].as_ptr())
    );
    assert!(state.toggle_tool("t1").is_empty(), "the second press removes");
    assert_eq!(state.toggle_tool("t2"), ["t2".to_owned()].as_slice());
    assert_eq!(
        state.set_all_tools_enabled(false),
        ["t1".to_owned(), "t2".to_owned()].as_slice()
    );
    assert!(state.set_all_tools_enabled(true).is_empty());
    let allowed = state.toggle_allowed("c1");
    assert_eq!(allowed, ["c1".to_owned()].as_slice());
    let returned = (allowed.as_ptr(), allowed[0].as_ptr());
    assert_eq!(
        returned,
        (state.allowed_ids.as_ptr(), state.allowed_ids[0].as_ptr())
    );
    assert!(state.toggle_allowed("c1").is_empty());
}

#[test]
fn borrowed_dirty_comparison_matches_original_sorted_multiset_and_scope_order() {
    let words = ["query", "Ω", "Query"];
    let mut lists = vec![Vec::<String>::new()];
    for length in 1..=3u32 {
        for number in 0..3usize.pow(length) {
            let mut remaining = number;
            let mut list = Vec::new();
            for _ in 0..length {
                list.push(words[remaining % words.len()].to_owned());
                remaining /= words.len();
            }
            lists.push(list);
        }
    }
    let mut state = McpSettingsSectionState::new();
    for left in &lists {
        for right in &lists {
            state.disabled_tools.clone_from(left);
            state.settings.disabled_tools.clone_from(right);
            let (mut a, mut b) = (left.to_vec(), right.to_vec());
            a.sort();
            b.sort();
            assert_eq!(state.tools_dirty(), a != b, "{left:?} vs {right:?}");
        }
    }
    state.settings.disabled_tools.clear();
    state.disabled_tools.clear();
    state.database_scope = TextEdit::new("\tΩ, app\n Ω, APP".to_owned());
    assert_eq!(
        McpSettingsSectionState::parse_scope(&state.database_scope.text),
        ["Ω", "app", "APP"]
    );
    state.settings.allowed_databases = vec!["app".to_owned(), "APP".to_owned(), "Ω".to_owned()];
    assert!(!state.scope_dirty());
    state.settings.allowed_databases.push("Ω".to_owned());
    assert!(
        state.scope_dirty(),
        "duplicates in the baseline remain a meaningful mismatch"
    );
}


#[test]
fn mount_renders_the_rows_and_headings() {
    let rt = rt(AuditState::empty());
    assert!(has(&rt, "mcp-settings-title"));
    assert!(!has(&rt, "mcp-stdio-toggle"));
    assert!(!has(&rt, "mcp-stdio-status"));
    assert!(has(&rt, "mcp-http-toggle"));
    assert!(has(&rt, "mcp-http-port"));
    assert!(has(&rt, "mcp-http-apply-port"));
    assert!(has(&rt, "mcp-http-regenerate"));
    assert!(has(&rt, "mcp-permission-read_only"));
    assert!(has(&rt, "mcp-permission-safe_write"));
    assert!(has(&rt, "mcp-permission-high_risk_write"));
    assert!(
        has(&rt, "mcp-allowlist-row"),
        "the setting row (the list key only exists with connections)"
    );
    assert!(has(&rt, "mcp-scope-databases"));
    assert!(has(&rt, "mcp-scope-namespaces"));
    assert!(has(&rt, "mcp-agent-snippet"));
    assert!(has(&rt, "mcp-agent-json"));
    assert!(has(&rt, "mcp-audit-refresh"));
    assert!(!has(&rt, "mcp-tools"), "no tools list without tools");
    assert!(
        !has(&rt, "mcp-http-token"),
        "no token display before a token"
    );
    assert!(has(&rt, "mcp-scope-save"));
}

#[test]
fn the_status_lines_render_http_snapshot_only() {
    let scene = AuditState::empty();
    let mut runtime = rt(scene);
    assert_eq!(
        text_of(&runtime, "mcp-http-status-dot-label"),
        datazen_ui::i18n::t("mcp.http.stopped")
    );
    runtime.update(|s, _| s.section.deliver_http_status(Some(status(true, true, 8424))));
    settle(&mut runtime);
    assert_eq!(
        text_of(&runtime, "mcp-http-status-dot-label"),
        datazen_ui::i18n::t("mcp.http.running")
    );
    assert!(has(&runtime, "mcp-http-actual-port"));
    assert!(!has(&runtime, "mcp-stdio-status"));
}

#[test]
fn the_permission_and_http_controls_emit_intents_without_faking_receipts() {
    let mut scene = AuditState::empty();
    scene.section.http_port = TextEdit::new("8423".to_owned());
    let mut rt = rt(scene);
    let baseline = rt.state.section.settings.permission_mode;
    press(&mut rt, "mcp-permission-radio-read_only");
    assert_eq!(rt.state.permissions, [McpPermissionMode::ReadOnly]);
    assert_eq!(rt.state.section.settings.permission_mode, baseline);
    press(&mut rt, "mcp-http-toggle");
    assert_eq!(rt.state.http_toggles, [true]);
    assert!(!has(&rt, "mcp-http-token"));
    assert!(!rt.state.section.settings.http_enabled);
    press(&mut rt, "mcp-http-apply-port");
    assert_eq!(rt.state.ports_applied, 1);
    press(&mut rt, "mcp-http-regenerate");
    assert_eq!(rt.state.regenerated, 1);
    assert!(rt.state.section.http_token.is_none());
    assert!(!has(&rt, "mcp-http-copy"));
}

#[test]
fn the_tools_block_renders_and_fires() {
    let mut scene = AuditState::empty();
    scene.section.all_tools = vec!["query".to_owned(), "fetch".to_owned()];
    scene.section.resync_from_settings();
    let mut rt = rt(scene);
    assert!(has(&rt, "mcp-tools"));
    assert!(has(&rt, "mcp-tool-query"));
    assert!(has(&rt, "mcp-tool-fetch"));
    assert!(has(&rt, "mcp-tools-save"));
    assert!(has(&rt, "mcp-tools-enable-all"));
    press(&mut rt, "mcp-tool-query");
    assert_eq!(rt.state.tools_toggled, ["query".to_owned()]);
    assert_eq!(rt.state.section.disabled_tools, ["query"]);
    assert!(rt.state.section.tools_dirty());
    press(&mut rt, "mcp-tools-save");
    assert_eq!(rt.state.tools_saved, 1);
    assert!(!has(&rt, "mcp-tools-saved"));
    assert!(rt.state.section.settings.disabled_tools.is_empty());
    press(&mut rt, "mcp-tools-disable-all");
    assert_eq!(rt.state.section.disabled_tools.len(), 2);
    press(&mut rt, "mcp-tools-enable-all");
    assert!(rt.state.section.disabled_tools.is_empty());
}

#[test]
fn the_allowlist_renders_and_fires() {
    let mut scene = AuditState::empty();
    scene.section.connections = vec![
        McpConnectionVm {
            id: "conn-123456789".to_owned(),
            name: "Prod".to_owned(),
        },
        McpConnectionVm {
            id: "local-1".to_owned(),
            name: "Local".to_owned(),
        },
    ];
    let mut rt = rt(scene);
    assert!(has(&rt, "mcp-allowlist-conn-123456789"));
    assert!(has(&rt, "mcp-allowlist-local-1"));
    press(&mut rt, "mcp-allowlist-conn-123456789");
    assert_eq!(rt.state.allowed_toggled, ["conn-123456789".to_owned()]);
    assert_eq!(rt.state.section.allowed_ids, ["conn-123456789"]);
    assert!(rt.state.section.settings.allowed_connection_ids.is_empty());
}

#[test]
fn the_audit_table_renders_rows() {
    let mut scene = AuditState::empty();
    scene.section.audit_rows = vec![
        audit_row("a1", McpAuditDecision::Allow),
        audit_row("a2", McpAuditDecision::Deny),
    ];
    let table = rt(scene.clone());
    assert!(has(&table, "mcp-audit-table"));
    assert!(has(&table, "mcp-audit-table-row-0"));
    assert!(has(&table, "mcp-audit-table-row-1"));
    let mut refresh = rt(scene);
    press(&mut refresh, "mcp-audit-refresh");
    assert_eq!(refresh.state.audit_refreshes, 1);
    assert_eq!(refresh.state.section.audit_rows.len(), 2);
    assert!(!refresh.state.section.audit_loading);
}

#[test]
fn the_snippet_tabs_and_copy() {
    let mut rt = rt(AuditState::empty());
    let cursor_json = text_of(&rt, "mcp-agent-json");
    press(&mut rt, "mcp-agent-tab-claude");
    assert_eq!(rt.state.targets, [McpAgentTarget::Claude]);
    let claude_json = text_of(&rt, "mcp-agent-json");
    assert_eq!(
        cursor_json, claude_json,
        "same command, same JSON — only the path hint differs"
    );
    press(&mut rt, "mcp-agent-copy");
    assert_eq!(rt.state.snippet_copies, 1);
    assert!(rt.state.section.copied(rt.state.now));
}
