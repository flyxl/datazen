//! T198 audit: the AiToolBridgeSection port, verified against the React
//! source re-read line by line (there is no dedicated React test for
//! this file — its only React coverage is the mount-effect wiring in
//! AiSettingsSection.test.tsx, mirrored by the load-seam pins below).
//! Element evidence comes from `Runtime::elements()`, presses go
//! through real pointer events.
//!
//! Tester-written: every expectation below is re-derived from the JSX
//! and its handlers.

use rune::{col, El, Env, Runtime};

use datazen_ui::views::ai_tool_bridge_section::{
    AiToolBridgeSection, AiToolBridgeSectionState, BridgeWorkflowVm,
};
use datazen_ui_api::types::wapp::{WappAiToolSummary, WappSummary};

fn wapp(id: &str, name: &str, enabled: bool, tools: &[(&str, bool)]) -> WappSummary {
    WappSummary {
        id: id.to_owned(),
        name: name.to_owned(),
        version: "1.0.0".to_owned(),
        api_version: 2,
        author: None,
        description: Some("fixture manifest description not shown here".into()),
        icon: None,
        enabled,
        permissions: Vec::new(),
        pages: Vec::new(),
        themes: Vec::new(),
        ai_tools: Some(
            tools
                .iter()
                .map(|(name, read_only)| WappAiToolSummary {
                    name: name.to_string(),
                    description: Some("fixture tool description not shown here".into()),
                    read_only: *read_only,
                })
                .collect(),
        ),
    }
}

fn workflow(id: &str, name: &str, description: &str) -> BridgeWorkflowVm {
    BridgeWorkflowVm {
        id: id.to_owned(),
        name: name.to_owned(),
        description: description.to_owned(),
    }
}

#[derive(Clone)]
struct AuditState {
    bridge: AiToolBridgeSectionState,
    wapps: Vec<WappSummary>,
    plugin_ids: Vec<String>,
    workflow_ids: Vec<String>,
    dark: bool,
    plugin_toggles: Vec<(String, bool)>,
    workflow_toggles: Vec<(String, bool)>,
}

impl AuditState {
    fn empty() -> Self {
        Self {
            bridge: AiToolBridgeSectionState::new(),
            wapps: Vec::new(),
            plugin_ids: Vec::new(),
            workflow_ids: Vec::new(),
            dark: true,
            plugin_toggles: Vec::new(),
            workflow_toggles: Vec::new(),
        }
    }
}

fn view(s: &AuditState, _cx: &mut rune::Cx<AuditState>) -> El {
    let mut layer = Vec::new();
    let section =
        AiToolBridgeSection::<AuditState>::new(&s.bridge, &s.wapps, &s.plugin_ids, &s.workflow_ids)
            .on_toggle_plugin(|s: &mut AuditState, id: String, enabled: bool| {
                s.plugin_toggles.push((id, enabled));
            })
            .on_toggle_workflow(|s: &mut AuditState, id: String, enabled: bool| {
                s.workflow_toggles.push((id, enabled));
            })
            .build(s.dark, &mut layer);
    col().max_w(640.0).h_full().child(section).children(layer)
}

fn rt(scene: AuditState) -> Runtime<AuditState> {
    let mut rt = Runtime::new(
        scene,
        view,
        (960.0, 640.0),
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

// The authoritative host owns merging, deduping and persisting allowlists.
// Its actual repository journey tests cover those semantics. This view fixture
// records requests and only installs explicit synthetic host receipts.

// ---- the bridge filter and the rows ------------------------------------------

/// Only wapps declaring at least one AI tool are bridge plugins; the
/// rest never render a row.
#[test]
fn only_wapps_with_tools_render_plugin_rows() {
    let mut scene = AuditState::empty();
    scene.wapps = vec![
        wapp("with-tools", "Query helper", true, &[("run_query", true)]),
        wapp("no-tools", "Plain wapp", true, &[]),
        WappSummary {
            ai_tools: None,
            ..wapp("no-declaration", "No declaration", true, &[])
        },
        wapp("disabled-tools", "Sleepy", false, &[("dream", false)]),
    ];
    let rt = rt(scene);
    assert!(has(&rt, "ai-tool-bridge-section"));
    assert!(has(&rt, "ai-plugin-tool-with-tools"));
    assert!(has(&rt, "ai-plugin-tool-disabled-tools"));
    assert!(
        !has(&rt, "ai-plugin-tool-no-tools"),
        "no declared tools, no row"
    );
    assert!(!has(&rt, "ai-plugin-tool-no-declaration"));
    assert!(!has(&rt, "ai-tool-bridge-section-plugins-empty"));
}

/// The empty plugins line.
#[test]
fn no_plugins_renders_the_empty_line() {
    let scene = AuditState::empty();
    let rt = rt(scene);
    assert!(has(&rt, "ai-tool-bridge-section-plugins-empty"));
    assert_eq!(
        text_of(&rt, "ai-tool-bridge-section-plugins-empty"),
        "没有已安装插件声明 AI 工具。"
    );
    // No workflows either: its own empty line (the error is absent).
    assert!(has(&rt, "ai-tool-bridge-section-workflows-empty"));
    assert_eq!(
        text_of(&rt, "ai-tool-bridge-section-workflows-empty"),
        "没有已保存的 Workflow。"
    );
}

/// The rows press into the host with the right id and the flipped value,
/// and the state's set logic applies (the handler's contract).
#[test]
fn plugin_presses_toggle_the_setting() {
    let mut scene = AuditState::empty();
    scene.wapps = vec![wapp("w1", "Helper", true, &[("run_query", true)])];
    let mut rt = rt(scene);
    press(&mut rt, "ai-plugin-tool-w1-switch");
    assert!(
        rt.state.plugin_ids.is_empty(),
        "a press alone is not persistence"
    );
    assert_eq!(rt.state.plugin_toggles, vec![("w1".to_owned(), true)]);
    rt.state.plugin_ids = vec!["w1".into()]; // verified host receipt
    rt.invalidate();
    settle(&mut rt);
    press(&mut rt, "ai-plugin-tool-w1-switch");
    assert_eq!(rt.state.plugin_ids, vec!["w1"]);
    assert_eq!(
        rt.state.plugin_toggles.last(),
        Some(&("w1".to_owned(), false))
    );
    rt.state.plugin_ids.clear(); // host's subsequent receipt
    rt.invalidate();
    settle(&mut rt);
    assert!(rt.state.plugin_ids.is_empty());
}

/// Workflow rows: press toggles `aiWorkflowToolIds`; the empty line
/// yields to rows; the hint falls back to the id when the description is
/// empty.
#[test]
fn workflow_rows_toggle_and_fall_back() {
    let mut scene = AuditState::empty();
    scene.bridge.note_workflow_rows(Some(vec![
        workflow("wf-1", "Nightly ETL", "Rebuilds the warehouse"),
        workflow("wf-2", "Unnamed", ""),
    ]));
    let mut rt = rt(scene);
    assert!(has(&rt, "ai-workflow-tool-wf-1"));
    assert!(has(&rt, "ai-workflow-tool-wf-2"));
    assert!(!has(&rt, "ai-tool-bridge-section-workflows-empty"));
    press(&mut rt, "ai-workflow-tool-wf-1-switch");
    assert!(rt.state.workflow_ids.is_empty());
    assert_eq!(rt.state.workflow_toggles, vec![("wf-1".to_owned(), true)]);
    rt.state.workflow_ids = vec!["wf-1".into()];
    rt.invalidate();
    settle(&mut rt);
    press(&mut rt, "ai-workflow-tool-wf-2-switch");
    assert_eq!(rt.state.workflow_ids, vec!["wf-1"]);
    assert_eq!(
        rt.state.workflow_toggles.last(),
        Some(&("wf-2".to_owned(), true))
    );
    rt.state.workflow_ids = vec!["wf-1".into(), "wf-2".into()];
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(rt.state.workflow_ids, vec!["wf-1", "wf-2"]);
}

/// The workflow load seam: a null answer is an empty list, a rejection
/// is the error line (and the empty line yields to it).
#[test]
fn the_workflow_load_seam() {
    let mut state = AiToolBridgeSectionState::new();
    // `rows ?? []`: None is empty, not an error.
    state.note_workflow_rows(None);
    assert!(state.workflows().is_empty());
    assert!(state.workflow_error().is_none());
    state.note_workflow_rows(Some(vec![workflow("wf-1", "A", "desc")]));
    assert_eq!(state.workflows().len(), 1);
    // A rejection surfaces the message and keeps the rows.
    state.note_workflow_error("backend unreachable".to_owned());
    assert_eq!(state.workflow_error(), Some("backend unreachable"));
    assert_eq!(state.workflows().len(), 1);
    // A later success clears the error.
    state.note_workflow_rows(None);
    assert!(state.workflow_error().is_none());

    // The rendered halves: the error line replaces the empty line.
    let mut scene = AuditState::empty();
    scene
        .bridge
        .note_workflow_error("backend unreachable".to_owned());
    let rt = rt(scene);
    assert!(has(&rt, "ai-tool-bridge-section-error"));
    assert_eq!(
        text_of(&rt, "ai-tool-bridge-section-error"),
        "backend unreachable"
    );
    assert!(!has(&rt, "ai-tool-bridge-section-workflows-empty"));
}

/// Plugin descriptions are attached to the shared settings hint triggers;
/// disabled wapps expose the disabled reason through the same hint.
#[test]
fn plugin_rows_use_the_shared_settings_hints() {
    let mut scene = AuditState::empty();
    scene.wapps = vec![
        wapp(
            "w1",
            "Helper",
            true,
            &[("run_query", true), ("list", false)],
        ),
        wapp("w2", "Sleepy", false, &[("dream", false)]),
    ];
    let mut rt = rt(scene);
    assert!(has(&rt, "ai-plugin-tool-w1-hint-tooltip-trigger"));
    assert!(has(&rt, "ai-plugin-tool-w2-hint-tooltip-trigger"));
    assert!(has(&rt, "ai-plugin-tool-w1-switch"));
    assert!(has(&rt, "ai-plugin-tool-w2-switch"));
    let elements = rt.elements();
    assert!(elements
        .iter()
        .any(|el| el.help.as_deref() == Some("w1 · run_query (read-only), list")));
    assert!(elements
        .iter()
        .any(|el| el.help.as_deref() == Some("请先启用该插件。")));
    assert!(elements.iter().all(|el| [
        el.text.as_deref(),
        el.help.as_deref(),
        el.description.as_deref()
    ]
    .into_iter()
    .flatten()
    .all(|text| !text.contains("description not shown here"))));
    press(&mut rt, "ai-plugin-tool-w2-switch");
    assert!(
        rt.state.plugin_toggles.is_empty(),
        "disabled wapp cannot request a write"
    );
}

/// A stored id renders checked (absent from the list = unchecked).
#[test]
fn stored_ids_render_checked() {
    let mut scene = AuditState::empty();
    scene.wapps = vec![wapp("w1", "Helper", true, &[("t", true)])];
    scene.plugin_ids = vec!["w1".to_owned()];
    let mut rt = rt(scene);
    // Pressing the checked row flips it off.
    press(&mut rt, "ai-plugin-tool-w1-switch");
    assert_eq!(rt.state.plugin_ids, vec!["w1"]);
    assert_eq!(rt.state.plugin_toggles, vec![("w1".to_owned(), false)]);
}
