use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{self, Sender};

use datazen_ui::{app_key, app_poll, view, AppState, Section};
use datazen_ui_api::native_approvals::{
    ApprovalDecision, ApprovalError, ApprovalEvent, ApprovalOutcome, NativeApprovalPort,
    PendingApproval,
};
use datazen_ui_api::{
    AiWriteImpact, AiWriteProposal, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter,
    McpApprovalDecision, McpApprovalRequest, TablePage, DESKTOP_NOT_IMPLEMENTED,
};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

#[derive(Clone, Default)]
struct Fixture(Rc<RefCell<FixtureState>>);

type Reply = Sender<Result<ApprovalOutcome, ApprovalError>>;

#[derive(Default)]
struct FixtureState {
    events: Vec<ApprovalEvent>,
    decisions: Vec<(ApprovalDecision, Reply)>,
}

impl Fixture {
    fn publish(&self, event: ApprovalEvent) {
        self.0.borrow_mut().events.push(event);
    }

    fn take_decision(&self) -> (ApprovalDecision, Reply) {
        let mut state = self.0.borrow_mut();
        assert_eq!(
            state.decisions.len(),
            1,
            "expected exactly one host operation"
        );
        state.decisions.pop().unwrap()
    }

    fn quiet(&self) {
        assert!(self.0.borrow().decisions.is_empty());
    }
}

datazen_ui_api::default_desktop_ports!(Fixture, except AiPort);

impl datazen_ui_api::ports::AiPort for Fixture {
    fn native_approval_port(&mut self) -> Option<&mut dyn NativeApprovalPort> {
        Some(self)
    }
}

impl datazen_ui_api::ports::ConnectionPort for Fixture {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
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

impl NativeApprovalPort for Fixture {
    fn poll_approvals(&mut self) -> Vec<ApprovalEvent> {
        std::mem::take(&mut self.0.borrow_mut().events)
    }

    fn submit_decision(
        &mut self,
        decision: ApprovalDecision,
    ) -> Result<PendingApproval, ApprovalError> {
        let (sender, receiver) = mpsc::channel();
        self.0.borrow_mut().decisions.push((decision, sender));
        Ok(receiver)
    }
}

fn expiry() -> String {
    (chrono::Utc::now() + chrono::TimeDelta::minutes(1)).to_rfc3339()
}

fn mcp(id: &str, expires_at: String) -> ApprovalEvent {
    ApprovalEvent::McpRequested(McpApprovalRequest {
        request_id: id.into(),
        tool: "query".into(),
        connection_id: Some("fixture-profile".into()),
        database: Some("fixture-db".into()),
        namespace: None,
        sql: Some("SELECT '[REDACTED]'".into()),
        arguments: serde_json::Map::from_iter([("token".into(), "[REDACTED]".into())]),
        created_at: chrono::Utc::now().to_rfc3339(),
        expires_at,
        timeout_ms: 60_000,
    })
}

const SQL: &str = "UPDATE fixture SET note = 'checked' WHERE id = 7\n";

fn proposal(id: &str, protected: bool, expires_at: String) -> ApprovalEvent {
    ApprovalEvent::AiWriteProposed(AiWriteProposal {
        proposal_id: id.into(),
        token: id.into(),
        connection_id: "fixture-profile".into(),
        database: "fixture-db".into(),
        sql: SQL.into(),
        sql_hash: "fixture-hash".into(),
        created_at: chrono::Utc::now().to_rfc3339(),
        expires_at,
        diff: None,
        statements: Vec::new(),
        impact: AiWriteImpact {
            statement_count: 1,
            tables: vec!["fixture".into()],
            has_where: true,
            destructive: false,
            writes_data: true,
            schema_changes: false,
            summary: "Fixture update".into(),
        },
        production_protected: protected,
        apply_allowed: true,
    })
}

fn runtime(fixture: &Fixture, size: (f32, f32), dark: bool) -> Runtime<AppState> {
    let mut state = AppState::default();
    state.desktop = Box::new(fixture.clone());
    let mut rt = Runtime::new(
        state,
        view,
        size,
        Env {
            system_dark: dark,
            scale: 1.0,
        },
    );
    rt.on_key = Some(app_key);
    rt.poll = Some(app_poll);
    rt.frame(0.0);
    rt
}

fn frame(rt: &mut Runtime<AppState>) {
    rt.frame(0.12);
}

fn press(rt: &mut Runtime<AppState>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    frame(rt);
}

fn focus(rt: &mut Runtime<AppState>, key: &str) {
    for _ in 0..80 {
        if has_focus(rt, key) {
            return;
        }
        press(rt, Key::Tab);
    }
    panic!("Tab could not focus {key}");
}

fn has_focus(rt: &Runtime<AppState>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|item| item.focused && item.key.as_deref() == Some(key))
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    frame(rt);
}

fn visible(rt: &Runtime<AppState>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|item| !item.exiting && item.key.as_deref() == Some(key))
}

fn inside_viewport(rt: &Runtime<AppState>, key: &str, size: (f32, f32)) {
    let item = rt
        .elements()
        .into_iter()
        .find(|item| !item.exiting && item.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"));
    let [x, y, w, h] = item.rect;
    assert!(
        x >= 0.0 && y >= 0.0 && x + w <= size.0 && y + h <= size.1,
        "{key}: {:?}",
        item.rect
    );
}

fn mcp_decision(fixture: &Fixture, id: &str, expected: McpApprovalDecision) -> Reply {
    let (decision, reply) = fixture.take_decision();
    assert!(matches!(decision, ApprovalDecision::Mcp {
        request_id,
        decision,
    } if request_id == id && decision == expected));
    reply
}

#[test]
fn mcp_main_window_cancel_error_and_exact_allow_are_routed_with_focus_restore() {
    for (size, dark) in [((1440.0, 900.0), false), ((960.0, 640.0), true)] {
        let fixture = Fixture::default();
        let mut rt = runtime(&fixture, size, dark);
        focus(&mut rt, "rail-settings");

        fixture.publish(mcp("stop-me", expiry()));
        frame(&mut rt);
        inside_viewport(&rt, "mcp-approval-host-approval", size);
        for control in ["stop", "deny", "allow-once"] {
            inside_viewport(&rt, &format!("mcp-approval-host-{control}"), size);
        }
        click(&mut rt, "rail-settings");
        assert_ne!(rt.state.active, Section::Settings);
        press(&mut rt, Key::Escape);
        let reply = mcp_decision(&fixture, "stop-me", McpApprovalDecision::Cancel);
        click(&mut rt, "mcp-approval-host-allow-once");
        fixture.quiet();
        reply.send(Err(ApprovalError)).ok().unwrap();
        frame(&mut rt);
        assert!(visible(&rt, "mcp-approval-host-error"));

        focus(&mut rt, "mcp-approval-host-deny");
        press(&mut rt, Key::Enter);
        mcp_decision(&fixture, "stop-me", McpApprovalDecision::Deny)
            .send(Ok(ApprovalOutcome::Resolved))
            .ok()
            .unwrap();
        frame(&mut rt);
        assert!(!visible(&rt, "mcp-approval-host-approval"));
        assert!(has_focus(&rt, "rail-settings"));

        fixture.publish(mcp("allow-me", expiry()));
        frame(&mut rt);
        focus(&mut rt, "mcp-approval-host-allow-once");
        press(&mut rt, Key::Enter);
        mcp_decision(&fixture, "allow-me", McpApprovalDecision::AllowOnce)
            .send(Ok(ApprovalOutcome::Resolved))
            .ok()
            .unwrap();
        frame(&mut rt);
        assert!(!visible(&rt, "mcp-approval-host-approval"));
        fixture.quiet();
    }
}

#[test]
fn a_retired_mcp_approval_cannot_send_its_request_to_the_next_modal() {
    let fixture = Fixture::default();
    let mut rt = runtime(&fixture, (960.0, 640.0), false);
    fixture.publish(mcp("expired", "invalid expiry".into()));
    fixture.publish(mcp("next", expiry()));
    frame(&mut rt);
    let old_reply = mcp_decision(&fixture, "expired", McpApprovalDecision::Timeout);

    fixture.publish(ApprovalEvent::McpRetired("expired".into()));
    frame(&mut rt);
    assert!(old_reply.send(Ok(ApprovalOutcome::Resolved)).is_err());
    assert!(visible(&rt, "mcp-approval-host-approval"));
    press(&mut rt, Key::Escape);
    mcp_decision(&fixture, "next", McpApprovalDecision::Cancel)
        .send(Ok(ApprovalOutcome::Resolved))
        .ok()
        .unwrap();
    frame(&mut rt);
    assert!(!visible(&rt, "mcp-approval-host-approval"));
    fixture.quiet();
}

#[test]
fn ai_protection_escape_exact_apply_and_receipt_follow_the_app_host() {
    let size = (960.0, 640.0);
    let fixture = Fixture::default();
    let mut rt = runtime(&fixture, size, false);
    focus(&mut rt, "rail-settings");
    fixture.publish(proposal("protected", true, expiry()));
    frame(&mut rt);
    inside_viewport(&rt, "ai-write-proposal-dialog", size);
    assert!(visible(&rt, "ai-write-proposal-production-warning"));
    click(&mut rt, "ai-write-proposal-allow");
    frame(&mut rt);
    fixture.quiet();
    press(&mut rt, Key::Escape);
    // Rune polls before dispatching input. The next poll sends the AI decision.
    frame(&mut rt);
    let (decision, reply) = fixture.take_decision();
    assert!(
        matches!(decision, ApprovalDecision::DenyAiWrite { proposal_id } if proposal_id == "protected")
    );
    reply.send(Ok(ApprovalOutcome::Resolved)).ok().unwrap();
    frame(&mut rt);
    assert!(!visible(&rt, "ai-write-proposal-dialog"));
    assert!(has_focus(&rt, "rail-settings"));

    fixture.publish(proposal("exact", false, expiry()));
    frame(&mut rt);
    focus(&mut rt, "ai-write-proposal-allow");
    press(&mut rt, Key::Enter);
    frame(&mut rt);
    let (decision, reply) = fixture.take_decision();
    assert!(matches!(decision, ApprovalDecision::ApplyAiWrite {
        proposal_id, connection_id, database, sql
    } if proposal_id == "exact" && connection_id == "fixture-profile" && database == "fixture-db" && sql == SQL));
    click(&mut rt, "ai-write-proposal-allow");
    frame(&mut rt);
    fixture.quiet();
    reply
        .send(Ok(ApprovalOutcome::AiWriteApplied { row_count: Some(1) }))
        .ok()
        .unwrap();
    frame(&mut rt);
    assert!(!visible(&rt, "ai-write-proposal-dialog"));
    assert!(visible(&rt, "ai-write-applied-receipt"));
    assert!(has_focus(&rt, "rail-settings"));
}

#[test]
fn concurrent_approvals_give_mcp_keyboard_priority_and_restore_focus() {
    let fixture = Fixture::default();
    let mut rt = runtime(&fixture, (960.0, 640.0), false);
    focus(&mut rt, "rail-settings");

    fixture.publish(mcp("mcp-top", expiry()));
    fixture.publish(proposal("ai-next", false, expiry()));
    frame(&mut rt);
    press(&mut rt, Key::Escape);
    mcp_decision(&fixture, "mcp-top", McpApprovalDecision::Cancel)
        .send(Ok(ApprovalOutcome::Resolved))
        .ok()
        .unwrap();
    frame(&mut rt);

    assert!(!visible(&rt, "mcp-approval-host-approval"));
    assert!(visible(&rt, "ai-write-proposal-dialog"));
    press(&mut rt, Key::Escape);
    // Rune polls before dispatching input. The next poll sends the AI decision.
    frame(&mut rt);
    let (decision, reply) = fixture.take_decision();
    assert!(
        matches!(decision, ApprovalDecision::DenyAiWrite { proposal_id } if proposal_id == "ai-next")
    );
    reply.send(Ok(ApprovalOutcome::Resolved)).ok().unwrap();
    frame(&mut rt);
    assert!(!visible(&rt, "ai-write-proposal-dialog"));
    assert!(has_focus(&rt, "rail-settings"));
    fixture.quiet();
}

fn preview_offset(rt: &Runtime<AppState>, viewport: &str, text: &str) -> f32 {
    let items = rt.elements();
    let offset = |key| {
        items
            .iter()
            .find(|item| !item.exiting && item.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"))
            .scrolled[1]
    };
    offset(text) - offset(viewport)
}

fn review_preview(rt: &mut Runtime<AppState>, viewport: &str, text: &str) {
    focus(rt, viewport);
    press(rt, Key::Home);
    let top = preview_offset(rt, viewport, text);
    press(rt, Key::PageDown);
    let page = preview_offset(rt, viewport, text);
    assert!(
        page > top + 1.0,
        "{viewport} did not page down: {top} → {page}"
    );
    press(rt, Key::End);
    let end = preview_offset(rt, viewport, text);
    assert!(
        end > page + 1.0,
        "{viewport} did not reach the end: {page} → {end}"
    );
    press(rt, Key::PageUp);
    assert!(preview_offset(rt, viewport, text) < end - 1.0);
    press(rt, Key::Home);
    assert!((preview_offset(rt, viewport, text) - top).abs() < 1.0);
    assert!(has_focus(rt, viewport));
}

#[test]
fn narrow_approval_dialogs_page_each_long_preview_from_the_keyboard() {
    let size = (960.0, 640.0);
    let fixture = Fixture::default();
    let mut rt = runtime(&fixture, size, false);
    let ApprovalEvent::McpRequested(mut request) = mcp("review", expiry()) else {
        unreachable!();
    };
    request.sql = Some("SELECT '[REDACTED]';\n".repeat(160));
    request.arguments.insert(
        "keys".into(),
        serde_json::Value::Array((0..160).map(|_| "[REDACTED]".into()).collect()),
    );
    fixture.publish(ApprovalEvent::McpRequested(request));
    frame(&mut rt);
    inside_viewport(&rt, "mcp-approval-host-approval", size);
    review_preview(
        &mut rt,
        "mcp-approval-host-sql-scroll",
        "mcp-approval-host-sql-text",
    );
    review_preview(
        &mut rt,
        "mcp-approval-host-arguments-scroll",
        "mcp-approval-host-arguments-text",
    );
    fixture.quiet();
    press(&mut rt, Key::Escape);
    mcp_decision(&fixture, "review", McpApprovalDecision::Cancel)
        .send(Ok(ApprovalOutcome::Resolved))
        .ok()
        .unwrap();
    frame(&mut rt);

    let ApprovalEvent::AiWriteProposed(mut request) = proposal("review-ai", false, expiry()) else {
        unreachable!();
    };
    request.sql = SQL.repeat(160);
    request.diff = Some("-before\n+after\n".repeat(160));
    fixture.publish(ApprovalEvent::AiWriteProposed(request));
    frame(&mut rt);
    inside_viewport(&rt, "ai-write-proposal-dialog", size);
    review_preview(
        &mut rt,
        "ai-write-proposal-sql",
        "ai-write-proposal-sql-text",
    );
    review_preview(
        &mut rt,
        "ai-write-proposal-diff",
        "ai-write-proposal-diff-text",
    );
    fixture.quiet();
}
