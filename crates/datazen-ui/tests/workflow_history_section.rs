
use std::{collections::BTreeMap, rc::Rc};

use rune::{col, Cx, El, Env, Runtime};

use datazen_ui::i18n::t;
use datazen_ui::views::{
    locale_string, locale_string_with_offset, HistoryListItem, HistoryListSlots,
    HistoryTabSlots, StepExecutionResult, StepUi, StepUiSlots, WorkflowExecutionResult,
    WorkflowHistoryList, WorkflowHistoryTab, WorkflowStepStatus,
};

#[derive(Default)]
struct HistoryState {
    dark: bool,
    items: Vec<HistoryListItem>,
    detail: Option<WorkflowExecutionResult>,
    viewed: Vec<(String, String)>,
    viewed_tab: Vec<String>,
    cleared: u32,
    closed_detail: u32,
    steps: BTreeMap<usize, StepUi>,
}

fn list_view(state: &HistoryState, _cx: &mut Cx<HistoryState>) -> El {
    col()
        .w_full()
        .h_full()
        .padding(16.0)
        .child(WorkflowHistoryList::new(&state.items, list_slots()).build(state.dark))
}

fn tab_view(state: &HistoryState, _cx: &mut Cx<HistoryState>) -> El {
    let mut layer = Vec::new();
    let detail = state.detail.as_ref().map(|report| {
        (report, StepUiSlots {
            read: |state: &HistoryState, index| state.steps.get(&index),
            change: Rc::new(|state: &mut HistoryState, index, action| {
                state.steps.entry(index).or_default().apply(action);
                true
            }),
        })
    });
    let tab = WorkflowHistoryTab::new(&state.items, detail, tab_slots())
        .build(state, state.dark, &mut layer);
    col().w_full().h_full().padding(16.0).child(tab).children(layer)
}

fn list_runtime(items: Vec<HistoryListItem>, dark: bool) -> Runtime<HistoryState> {
    let mut rt = Runtime::new(
        HistoryState {
            items,
            dark,
            ..HistoryState::default()
        },
        list_view,
        (280.0, 640.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt
}

fn tab_runtime(
    items: Vec<HistoryListItem>,
    detail: Option<WorkflowExecutionResult>,
    dark: bool,
) -> Runtime<HistoryState> {
    let mut rt = Runtime::new(
        HistoryState {
            items,
            detail,
            dark,
            ..HistoryState::default()
        },
        tab_view,
        (480.0, 640.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt
}

fn element(rt: &Runtime<HistoryState>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("{key} is laid out"))
}

fn has_key(rt: &Runtime<HistoryState>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn click(rt: &mut Runtime<HistoryState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

fn run(
    id: &str,
    name: &str,
    success: bool,
    total_time_ms: u64,
    created_at: &str,
) -> HistoryListItem {
    HistoryListItem {
        id: id.to_owned(),
        workflow_id: format!("wf-{id}"),
        workflow_name: name.to_owned(),
        success,
        total_time_ms,
        created_at: created_at.to_owned(),
    }
}

fn detail_result() -> WorkflowExecutionResult {
    WorkflowExecutionResult {
        success: true,
        final_output: String::new(),
        steps: vec![StepExecutionResult {
            step_id: "s1".to_owned(),
            step_type: String::new(),
            status: WorkflowStepStatus::Success,
            result: None,
            execution_time_ms: 5,
            error: None,
            connection_name: None,
            sql_executed: Some("SELECT 1".to_owned()),
        }],
        total_time_ms: 42,
        error: None,
    }
}

fn list_slots() -> HistoryListSlots<HistoryState> {
    HistoryListSlots {
        view: |s, id, name| s.viewed.push((id, name)),
        clear: |s| s.cleared += 1,
    }
}

fn tab_slots() -> HistoryTabSlots<HistoryState> {
    HistoryTabSlots {
        view: |s, id| s.viewed_tab.push(id),
        clear: |s| s.cleared += 1,
        close_detail: |s| {
            s.closed_detail += 1;
            s.detail = None;
        },
    }
}


#[test]
fn the_list_renders_each_runs_clock_name_formatted_time_and_mark() {
    let items = vec![
        run("r1", "Nightly ETL", true, 900, "2024-06-01T12:00:00Z"),
        run("r2", "Nightly ETL", false, 0, "2024-06-02T03:04:05+08:00"),
    ];
    let rt = list_runtime(items, true);
    for id in ["r1", "r2"] {
        assert!(
            has_key(&rt, &format!("workflow-history-list-item-{id}")),
            "run {id} renders its row"
        );
        assert!(has_key(&rt, &format!("workflow-history-list-item-{id}-clock")));
        assert_eq!(
            element(&rt, &format!("workflow-history-list-item-{id}-name"))
                .text
                .as_deref(),
            Some("Nightly ETL")
        );
    }
    assert_eq!(
        element(&rt, "workflow-history-list-item-r1-created")
            .text
            .as_deref(),
        Some(locale_string("2024-06-01T12:00:00Z").as_str())
    );
    assert_ne!(
        element(&rt, "workflow-history-list-item-r1-created")
            .text
            .as_deref(),
        Some("2024-06-01T12:00:00Z")
    );
    assert!(
        element(&rt, "workflow-history-list-item-r1-created")
            .text
            .as_deref()
            .is_some_and(is_local_datetime_shape),
        "the created line renders YYYY-MM-DD HH:MM:SS"
    );

    let ok = element(&rt, "workflow-history-list-item-r1-status");
    let fail = element(&rt, "workflow-history-list-item-r2-status");
    assert_eq!(ok.text.as_deref(), Some("✓"));
    assert_eq!(fail.text.as_deref(), Some("✗"));
    assert_ne!(
        ok.text_color, fail.text_color,
        "the mark's ink follows the outcome"
    );
    assert_eq!(
        ok.text_color,
        Some(datazen_ui::ui::kit::kit(true).c.success.fg),
        "✓ reads the success ink"
    );
    assert_eq!(
        fail.text_color,
        Some(datazen_ui::ui::kit::kit(true).c.danger.fg),
        "✗ reads the danger ink"
    );
    let body = element(&rt, "workflow-history-list-item-r1-body");
    assert!(
        ok.rect[0] > body.rect[0] + body.rect[2],
        "the mark is right of the body block: mark {:?}, body {:?}",
        ok.rect,
        body.rect
    );

    assert!(has_key(&rt, "workflow-history-list-clear-bar"));
    assert_eq!(
        element(&rt, "workflow-history-list-clear-text")
            .text
            .as_deref(),
        Some(t("workflows.history.clear"))
    );
    assert!(!has_key(&rt, "workflow-history-list-empty"));
    assert_eq!(
        element(&rt, "workflow-history-list-clear-text").text_color,
        Some(datazen_ui::ui::kit::kit(true).c.text_faint),
        "the list's clear link reads the faint ink (React text-fg-muted)"
    );
    let bar = element(&rt, "workflow-history-list-clear-bar");
    let clear = element(&rt, "workflow-history-list-clear");
    assert!(
        (clear.rect[0] + clear.rect[2] - bar.rect[0] - bar.rect[2]).abs() < 0.5,
        "the clear link is right-aligned in its bar: link {:?}, bar {:?}",
        clear.rect,
        bar.rect
    );
    let row = element(&rt, "workflow-history-list-item-r1");
    assert_eq!(row.role, "button");
    assert!(row.focusable, "the run row is a tab stop");
    assert_eq!(row.label.as_deref(), Some("Nightly ETL"));
    assert_eq!(element(&rt, "workflow-history-list-clear").role, "button");
    assert!(element(&rt, "workflow-history-list-clear").focusable);
}

#[test]
fn the_list_hands_the_host_the_run_id_and_name_and_clears() {
    let mut rt = list_runtime(
        vec![run("r1", "Nightly ETL", true, 900, "2024-06-01T12:00:00Z")],
        true,
    );
    click(&mut rt, "workflow-history-list-item-r1");
    assert_eq!(
        rt.state.viewed,
        vec![("r1".to_owned(), "Nightly ETL".to_owned())],
        "onView hands the host the run id and the workflow name"
    );
    click(&mut rt, "workflow-history-list-clear");
    assert_eq!(rt.state.cleared, 1, "the clear link pressed the host's slot");
    assert!(
        rt.state.viewed.len() == 1,
        "clear did not open a run (React's two controls are separate)"
    );
}

#[test]
fn an_empty_list_reads_the_sentence_and_mounts_neither_clear_nor_rows() {
    let rt = list_runtime(Vec::new(), true);
    assert_eq!(
        element(&rt, "workflow-history-list-empty-text")
            .text
            .as_deref(),
        Some(t("workflows.history.empty"))
    );
    assert!(!has_key(&rt, "workflow-history-list-clear-bar"));
    assert!(!has_key(&rt, "workflow-history-list-clear"));
    assert!(has_key(&rt, "workflow-history-list-empty"));
    assert!(!has_key(&rt, "workflow-history-list-item-r1"));
}


#[test]
fn the_tab_lists_names_meta_and_marks_and_hands_the_host_the_id() {
    let mut rt = tab_runtime(
        vec![
            run("r1", "Nightly ETL", true, 900, "2024-06-01T12:00:00Z"),
            run("r2", "Backfill", false, 0, "2024-06-02T03:04:05+08:00"),
        ],
        None,
        true,
    );
    assert_eq!(
        element(&rt, "workflow-history-tab-item-r1-name")
            .text
            .as_deref(),
        Some("Nightly ETL")
    );
    assert!(has_key(&rt, "workflow-history-tab-item-r1-clock"));
    assert_eq!(
        element(&rt, "workflow-history-tab-item-r1-created")
            .text
            .as_deref(),
        Some(locale_string("2024-06-01T12:00:00Z").as_str())
    );
    assert_eq!(
        element(&rt, "workflow-history-tab-item-r1-time")
            .text
            .as_deref(),
        Some("900ms")
    );
    assert_eq!(
        element(&rt, "workflow-history-tab-item-r2-time")
            .text
            .as_deref(),
        Some("0ms")
    );

    let ok = element(&rt, "workflow-history-tab-item-r1-status");
    let fail = element(&rt, "workflow-history-tab-item-r2-status");
    assert_eq!(ok.text.as_deref(), Some("✓"));
    assert_eq!(fail.text.as_deref(), Some("✗"));
    assert_ne!(ok.text_color, fail.text_color);
    assert_eq!(
        ok.text_color,
        Some(datazen_ui::ui::kit::kit(true).c.success.fg),
        "✓ reads the success ink"
    );
    assert_eq!(
        fail.text_color,
        Some(datazen_ui::ui::kit::kit(true).c.danger.fg),
        "✗ reads the danger ink"
    );
    let body = element(&rt, "workflow-history-tab-item-r1-body");
    assert!(
        ok.rect[0] > body.rect[0] + body.rect[2],
        "the mark is right of the body block: mark {:?}, body {:?}",
        ok.rect,
        body.rect
    );

    let row = element(&rt, "workflow-history-tab-item-r1");
    assert_eq!(row.role, "button");
    assert!(row.focusable, "the run row is a tab stop");

    click(&mut rt, "workflow-history-tab-item-r1");
    assert_eq!(rt.state.viewed_tab, vec!["r1".to_owned()]);
}

#[test]
fn the_tab_clear_link_reads_danger_ink_and_clears_only_with_runs() {
    let mut rt = tab_runtime(
        vec![run("r1", "Nightly ETL", true, 900, "2024-06-01T12:00:00Z")],
        None,
        true,
    );
    let clear = element(&rt, "workflow-history-tab-clear-text");
    assert_eq!(
        clear.text.as_deref(),
        Some(t("workflows.history.clear"))
    );
    assert_eq!(
        clear.text_color,
        Some(datazen_ui::ui::kit::kit(true).c.danger.fg),
        "the tab's clear link reads the danger ink (React text-red-400)"
    );
    click(&mut rt, "workflow-history-tab-clear");
    assert_eq!(rt.state.cleared, 1);
    assert_eq!(element(&rt, "workflow-history-tab-clear").role, "button");
    assert!(element(&rt, "workflow-history-tab-clear").focusable);

    let empty = tab_runtime(Vec::new(), None, true);
    assert!(!has_key(&empty, "workflow-history-tab-clear"));
    assert_eq!(
        element(&empty, "workflow-history-tab-empty-text")
            .text
            .as_deref(),
        Some(t("workflows.history.empty"))
    );
}

#[test]
fn a_detail_mounts_the_back_link_over_the_embedded_panel_not_the_rows() {
    let mut rt = tab_runtime(
        vec![run("r1", "Nightly ETL", true, 900, "2024-06-01T12:00:00Z")],
        Some(detail_result()),
        true,
    );
    assert!(has_key(&rt, "workflow-history-tab-back-icon"));
    let back = element(&rt, "workflow-history-tab-back-text");
    assert_eq!(back.text.as_deref(), Some(t("workflows.history.back")));
    assert_eq!(
        back.text_color,
        Some(datazen_ui::ui::kit::kit(true).c.text_accent),
        "the back link reads the accent ink (React text-accent)"
    );
    assert_eq!(element(&rt, "workflow-history-tab-back").role, "button");
    assert!(element(&rt, "workflow-history-tab-back").focusable);

    assert!(has_key(&rt, "workflow-execution-result"));
    assert_eq!(
        element(&rt, "workflow-execution-result-status")
            .text
            .as_deref(),
        Some(format!("✓ {}", t("workflows.result")).as_str())
    );
    assert_eq!(
        element(&rt, "workflow-execution-result-total-time")
            .text
            .as_deref(),
        Some("42ms")
    );
    assert!(has_key(&rt, "workflow-execution-result-step-0-row"));

    assert!(!has_key(&rt, "workflow-history-tab-item-r1"));
    assert!(!has_key(&rt, "workflow-history-tab-clear"));

    click(&mut rt, "workflow-history-tab-back");
    assert_eq!(rt.state.closed_detail, 1);
    assert!(rt.state.detail.is_none());
    assert!(has_key(&rt, "workflow-history-tab-item-r1"));
    assert!(!has_key(&rt, "workflow-history-tab-back"));
}

#[test]
fn the_detail_branch_keeps_the_panels_step_state_in_the_host() {
    let mut rt = tab_runtime(
        vec![run("r1", "Nightly ETL", true, 900, "2024-06-01T12:00:00Z")],
        Some(detail_result()),
        true,
    );
    assert!(!has_key(&rt, "workflow-execution-result-step-0-body"));
    click(&mut rt, "workflow-execution-result-step-0-row");
    assert!(
        rt.state.steps[&0].expanded,
        "the panel's toggle slot wrote the expansion into the host's state"
    );
    assert!(has_key(&rt, "workflow-execution-result-step-0-body"));
    assert_eq!(
        element(&rt, "workflow-execution-result-step-0-sql-text")
            .text
            .as_deref(),
        Some("SELECT 1")
    );
    assert!(has_key(&rt, "workflow-history-tab-back"));
    assert_eq!(rt.state.closed_detail, 0);
}


fn is_local_datetime_shape(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() == 19
        && b[4] == b'-'
        && b[7] == b'-'
        && b[10] == b' '
        && b[13] == b':'
        && b[16] == b':'
        && b
            .iter()
            .enumerate()
            .all(|(i, c)| matches!(i, 4 | 7 | 10 | 13 | 16) || c.is_ascii_digit())
}

#[test]
fn locale_string_formats_the_zoned_instant_in_the_supplied_offset() {
    assert_eq!(
        locale_string_with_offset("2024-06-01T12:00:00Z", 8 * 3_600),
        "2024-06-01 20:00:00"
    );
    assert_eq!(
        locale_string_with_offset("2024-06-01T12:00:00Z", -5 * 3_600),
        "2024-06-01 07:00:00"
    );
    assert_eq!(
        locale_string_with_offset("2024-06-01T00:00:00+08:00", 0),
        "2024-05-31 16:00:00"
    );
}

#[test]
fn locale_string_keeps_zone_less_or_unparseable_text_verbatim() {
    assert_eq!(
        locale_string_with_offset("2024-06-01 12:00:00", 0),
        "2024-06-01 12:00:00"
    );
    assert_eq!(locale_string_with_offset("not-a-date", 0), "not-a-date");
    assert_eq!(locale_string("not-a-date"), "not-a-date");
}


#[test]
fn both_views_fit_their_windows_in_either_theme() {
    let items = vec![
        run("r1", "Nightly ETL", true, 900, "2024-06-01T12:00:00Z"),
        run("r2", "Backfill", false, 0, "2024-06-02T03:04:05+08:00"),
    ];
    for dark in [true, false] {
        let list = list_runtime(items.clone(), dark);
        assert_fits(&list, 280.0, 640.0, &["workflow-history-list"]);
        let tab = tab_runtime(items.clone(), Some(detail_result()), dark);
        assert_fits(
            &tab,
            480.0,
            640.0,
            &["workflow-history-tab", "workflow-execution-result"],
        );
    }
}

fn assert_fits(rt: &Runtime<HistoryState>, w: f32, h: f32, prefixes: &[&str]) {
    let mut outside = Vec::new();
    for e in rt.elements() {
        let Some(key) = e.key.as_deref() else {
            continue;
        };
        if !prefixes.iter().any(|prefix| key.starts_with(prefix)) {
            continue;
        }
        let [x, y, ew, eh] = e.rect;
        if x < -0.5 || y < -0.5 || x + ew > w + 0.5 || y + eh > h + 0.5 {
            outside.push(format!("{key} {:?}", e.rect));
        }
    }
    assert!(
        outside.is_empty(),
        "{w}x{h}: {} element(s) overflow the window: {outside:?}",
        outside.len()
    );
}
