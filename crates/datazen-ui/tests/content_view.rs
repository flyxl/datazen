
use rune::{col, tok, Cx, El, Env, Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};

use datazen_ui::i18n::t;
use datazen_ui::state_def::AppState;
use datazen_ui::views::content_view::{build, ContentViewVm};

fn env() -> Env {
    Env {
        system_dark: true,
        scale: 1.0,
    }
}

thread_local! {
    static FIXTURE: std::cell::RefCell<(ContentViewVm, bool)> =
        std::cell::RefCell::new((ContentViewVm::default(), true));
}

#[derive(Clone)]
struct Probe {
    vm: ContentViewVm,
    dark: bool,
}

impl Default for Probe {
    fn default() -> Self {
        Self {
            vm: ContentViewVm {
                react_toolbar_gate: true,
                react_status_gate: true,
                detail_panel_applicable: true,
                ..Default::default()
            },
            dark: true,
        }
    }
}

fn view(state: &AppState, _cx: &mut Cx<AppState>) -> El {
    let (vm, dark) = FIXTURE.with(|f| f.borrow().clone());
    col()
        .w_full()
        .h_full()
        .child(build(state, tok::theme(dark), dark, &vm, &mut Vec::new()))
}

fn query_view(state: &AppState, cx: &mut Cx<AppState>) -> El {
    let dark = cx.system_dark();
    let vm = ContentViewVm::from_host(state);
    let mut layer = Vec::new();
    col()
        .key("query-detail-keyboard-root")
        .w_full()
        .h_full()
        .on_key_preview(datazen_ui::views::content_view::query_detail_key_preview)
        .child(build(state, tok::theme(dark), dark, &vm, &mut layer))
        .child(
            rune::el()
                .key("query-detail-keyboard-target")
                .size(1.0, 1.0)
                .focusable(true),
        )
}

fn query_runtime() -> Runtime<AppState> {
    query_runtime_at((960.0, 640.0), true)
}

fn query_runtime_at(size: (f32, f32), dark: bool) -> Runtime<AppState> {
    let mut state = AppState::default();
    state.active = datazen_ui::types::Section::Workspace;
    assert!(state.open_query_tab("Query").is_some());
    let mut rt = Runtime::new(
        state,
        query_view,
        size,
        Env {
            system_dark: dark,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt
}

fn press_space(rt: &mut Runtime<AppState>) {
    let mods = Mods::default();
    let logical = KeyEvent {
        key: Key::Text(" ".to_owned()),
        mods,
    };
    rt.physical_key_input(
        PhysicalInput::Key {
            key: PhysicalKeyCode::Space,
            mods,
            pressed: true,
            repeat: false,
            text: None,
            consumed_mods: Default::default(),
        },
        logical.clone(),
        Some(' '),
    );
    rt.frame(0.1);
    rt.physical_key_input(
        PhysicalInput::Key {
            key: PhysicalKeyCode::Space,
            mods,
            pressed: false,
            repeat: false,
            text: None,
            consumed_mods: Default::default(),
        },
        logical,
        Some(' '),
    );
    rt.frame(0.1);
}

fn runtime(probe: Probe, size: (f32, f32)) -> Runtime<AppState> {
    FIXTURE.with(|f| *f.borrow_mut() = (probe.vm, probe.dark));
    let mut rt = Runtime::new(AppState::default(), view, size, env());
    rt.frame(0.0);
    rt
}

fn element<S>(rt: &Runtime<S>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is laid out"))
}

fn has_key<S>(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn live<S>(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn settle(rt: &mut Runtime<AppState>) {
    for i in 0..60 {
        let moving = rt.frame(1.0 / 60.0);
        if i >= 2 && !moving {
            break;
        }
    }
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    settle(rt);
    let target = element(rt, key);
    let [left, top, width, height] = target.visible;
    assert!(
        width > 0.0 && height > 0.0,
        "{key} has no painted hit area: {:?}",
        target.visible
    );
    let (x, y) = (left + width / 2.0, top + height / 2.0);
    eprintln!(
        "{key}: pointer=({x:.1},{y:.1}) rect={:?} visible={:?}",
        target.rect, target.visible
    );
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn assert_in_window<S>(rt: &Runtime<S>, w: f32, h: f32, label: &str) {
    let outside: Vec<String> = rt
        .elements()
        .iter()
        .filter(|e| {
            let r = e.rect;
            r[0] < -0.5 || r[1] < -0.5 || r[0] + r[2] > w + 0.5 || r[1] + r[3] > h + 0.5
        })
        .map(|e| format!("{} {:?}", e.key.as_deref().unwrap_or(&e.path), e.rect))
        .collect();
    assert!(
        outside.is_empty(),
        "{label}: {} node(s) outside {w}x{h}: {outside:?}",
        outside.len()
    );
}

#[test]
fn content_view_composes_the_react_structure_keys() {
    let mut probe = Probe::default();
    probe.vm.has_active_panel = true;
    let rt = runtime(probe, (1440.0, 816.0));
    for key in [
        "content-view",
        "content-view-main",
        "content-view-panes",
        "content-toolbar",
        "tab-strip-absent",
        "content-status-bar",
    ] {
        assert!(has_key(&rt, key), "composed key: {key}");
    }
    assert!(!has_key(&rt, "content-view-dialogs"));
    assert!(has_key(&rt, "content-view-drawers-absent"));
    assert!(!has_key(&rt, "content-view-detail"));
    assert!(!has_key(&rt, "content-view-ai"));
}

#[test]
fn a_kv_panel_skips_the_toolbar_band_but_keeps_the_status_bar() {
    let mut probe = Probe::default();
    probe.vm.has_active_panel = true;
    probe.vm.is_kv_panel = true;
    let rt = runtime(probe, (960.0, 640.0));

    assert!(
        has_key(&rt, "content-toolbar-absent"),
        "KV hides the 48px band"
    );
    assert!(
        !has_key(&rt, "content-toolbar"),
        "no toolbar actions on a KV panel"
    );
    assert!(
        has_key(&rt, "content-status-bar"),
        "React still mounts the footer"
    );
}

#[test]
fn live_drawer_actions_close_only_their_own_pane() {
    let mut rt = query_runtime();
    assert!(!live(&rt, "content-view-detail"));
    assert!(!live(&rt, "ai-chat-aside"));
    click(&mut rt, "content-toolbar-detail-toggle");
    assert!(live(&rt, "content-view-detail"));
    assert!(live(&rt, "content-view-detail-close"));
    assert_eq!(
        element(&rt, "content-view-detail").label.as_deref(),
        Some(t("detail.title"))
    );
    assert!(!live(&rt, "ai-chat-aside"));
    click(&mut rt, "conn-toolbar-ai");
    assert!(live(&rt, "content-view-detail"));
    assert!(live(&rt, "ai-chat-aside"));
    assert!(live(&rt, "splitter:ai-sidebar-width"));
    click(&mut rt, "content-view-detail-close");
    assert!(!live(&rt, "content-view-detail"));
    assert!(!live(&rt, "content-view-detail-close"));
    assert!(live(&rt, "ai-chat-aside"));
    click(&mut rt, "content-toolbar-detail-toggle");
    click(&mut rt, "conn-toolbar-ai");
    assert!(live(&rt, "content-view-detail"));
    assert!(!live(&rt, "ai-chat-aside"));
    assert!(!rt.state.ai.ai_chat_open);
    rt.state.active = datazen_ui::types::Section::Connections;
    rt.invalidate();
    settle(&mut rt);
    assert!(!live(&rt, "content-view-detail"));
    assert!(!live(&rt, "ai-chat-aside"));
}

#[test]
fn active_query_space_opens_and_closes_the_migrated_empty_detail_panel() {
    let mut rt = query_runtime();
    assert!(!has_key(&rt, "detail-panel-no-selection"));

    rt.update(|_, tx| tx.focus("query-detail-keyboard-target", true));
    press_space(&mut rt);
    assert!(has_key(&rt, "detail-panel-no-selection"));

    rt.update(|_, tx| tx.focus("query-detail-keyboard-target", true));
    press_space(&mut rt);
    assert!(has_key(&rt, "content-view-drawers-absent"));
}

#[test]
fn toolbar_button_keeps_its_own_space_activation() {
    let mut rt = query_runtime();
    assert!(has_key(&rt, "content-toolbar-detail-toggle"));

    rt.update(|_, tx| tx.focus("content-toolbar-detail-toggle", true));
    press_space(&mut rt);
    assert!(has_key(&rt, "detail-panel-no-selection"));

    rt.update(|_, tx| tx.focus("content-toolbar-detail-toggle", true));
    press_space(&mut rt);
    assert!(has_key(&rt, "content-view-drawers-absent"));
}

#[test]
fn a_new_unsplit_query_does_not_invent_a_secondary_editor_pane() {
    let rt = query_runtime();
    assert!(live(&rt, "content-view-panes"));
    assert!(!live(&rt, "content-view-pane-secondary"));
    assert!(!live(&rt, "content-view-split"));
}

#[test]
fn panel_gates_are_independently_representable() {
    let mut probe = Probe::default();
    probe.vm.has_active_panel = true;
    assert!(probe.vm.show_toolbar());
    assert!(probe.vm.show_status_bar());

    probe.vm.is_kv_panel = true;
    assert!(!probe.vm.show_toolbar(), "KV suppresses the toolbar");
    assert!(probe.vm.show_status_bar(), "KV keeps the footer");

    probe.vm.has_active_panel = false;
    assert!(!probe.vm.show_toolbar());
    assert!(!probe.vm.show_status_bar());
}

#[test]
fn live_query_drawers_and_long_values_fit_both_sizes_and_palettes() {
    let long = "x".repeat(300);
    for (w, h) in [(960.0, 640.0), (1440.0, 816.0)] {
        for dark in [true, false] {
            let mut rt = query_runtime_at((w, h), dark);
            let generation = rt.state.next_query_generation();
            rt.state.deliver_query_result(
                generation,
                datazen_ui_api::TablePage::read_only_query_result(
                    vec![long.clone()],
                    vec![vec![long.clone()]],
                ),
            );
            rt.state
                .query.active_editor.results
                .grid
                .as_mut()
                .expect("mounted result")
                .select(0, 0);
            rt.frame(0.1);
            click(&mut rt, "content-toolbar-detail-toggle");
            click(&mut rt, "conn-toolbar-ai");
            for key in [
                "content-view",
                "content-view-main",
                "content-view-panes",
                "content-view-drawers",
                "content-view-detail",
                "content-view-detail-close",
                "detail-owned-field-0",
                "detail-owned-field-0-name",
                "detail-owned-field-0-scalar",
                "ai-chat-aside",
                "splitter:ai-sidebar-width",
                "content-toolbar",
                "content-toolbar-detail-toggle",
                "conn-toolbar-ai",
                "content-status-bar",
            ] {
                assert!(live(&rt, key), "{key} at {w}x{h} dark={dark}");
                let node = element(&rt, key);
                assert!(
                    node.visible[2] > 0.0 && node.visible[3] > 0.0,
                    "{key} has no painted area at {w}x{h} dark={dark}: {:?}",
                    node.visible
                );
            }
            for key in ["detail-owned-field-0-name", "detail-owned-field-0-scalar"] {
                assert_eq!(
                    element(&rt, key).text.as_deref(),
                    Some(long.as_str()),
                    "{key}"
                );
            }
            for e in rt.elements().iter().filter(|e| !e.exiting) {
                let [x, y, ew, eh] = e.visible;
                if ew > 0.0 && eh > 0.0 {
                    assert!(
                        x >= -0.5 && y >= -0.5 && x + ew <= w + 0.5 && y + eh <= h + 0.5,
                        "{w}x{h} dark={dark}: {} visible={:?} rect={:?} crosses window",
                        e.key.as_deref().unwrap_or(&e.path),
                        e.visible,
                        e.rect
                    );
                }
            }
            let mut probe = Probe::default();
            probe.dark = dark;
            probe.vm.has_active_panel = true;
            probe.vm.is_kv_panel = true;
            let rt = runtime(probe, (w, h));
            assert_in_window(&rt, w, h, &format!("KV content view {w}x{h} dark={dark}"));
        }
    }
}

#[test]
fn live_query_detail_only_shows_the_selected_editor_result_and_keeps_it_read_only() {
    let mut rt = query_runtime();
    let first = rt.state.tabs.selected().unwrap().id;
    let deliver = |rt: &mut Runtime<AppState>, value: &str| {
        let generation = rt.state.next_query_generation();
        rt.state.deliver_query_result(
            generation,
            datazen_ui_api::TablePage::read_only_query_result(
                vec!["id".into()],
                vec![vec![value.into()]],
            ),
        );
        rt.state.query.active_editor.results.grid.as_mut().unwrap().select(0, 0);
        rt.invalidate();
        settle(rt);
    };
    let check_detail = |rt: &Runtime<AppState>, value: &str| {
        let field = element(rt, "detail-owned-field-0-scalar");
        assert_eq!(field.text.as_deref(), Some(value));
        assert!(field.visible[2] > 0.0 && field.visible[3] > 0.0);
        let reason = element(rt, "result-grid-readonly-reason");
        assert_eq!(
            reason.text.as_deref(),
            Some(t("query.gridReadOnly.unknownOrigin"))
        );
        assert_eq!(
            rt.elements()
                .iter()
                .filter(|node| !node.exiting
                    && node.key.as_deref() == Some("result-grid-readonly-reason"))
                .count(),
            1
        );
        assert!(!rt.state.query.active_editor.results.grid.as_ref().unwrap().is_editable());
        assert!(!live(rt, "result-pending-changes"));
    };

    deliver(&mut rt, "first-owned-row");
    click(&mut rt, "content-toolbar-detail-toggle");
    check_detail(&rt, "first-owned-row");

    let second = rt.state.open_query_tab("Other").unwrap();
    assert_ne!(first, second);
    rt.invalidate();
    settle(&mut rt);
    assert!(rt.state.query.active_editor.results.grid.is_none());
    assert!(live(&rt, "detail-panel-no-selection"));
    assert!(!live(&rt, "detail-owned-field-0-scalar"));

    deliver(&mut rt, "second-owned-row");
    check_detail(&rt, "second-owned-row");

    assert!(rt.state.select_tab(first));
    rt.state.query.active_editor.results.grid.as_mut().unwrap().select(0, 0);
    rt.invalidate();
    settle(&mut rt);
    check_detail(&rt, "first-owned-row");

    assert!(rt.state.select_tab(second));
    rt.state.query.active_editor.results.grid.as_mut().unwrap().clear_selection();
    rt.invalidate();
    settle(&mut rt);
    assert!(live(&rt, "detail-panel-no-selection"));
    assert!(!live(&rt, "detail-owned-field-0-scalar"));
}
