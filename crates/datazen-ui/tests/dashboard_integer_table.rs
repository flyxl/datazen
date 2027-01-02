//! Mounted Light UI with an instrumented typed adapter. This verifies the
//! callbacks, not the SQLite or on-disk store (covered by host tests).
use datazen_ui::{app_poll, test_support::view, AppState};
use datazen_ui_api::{
    native_dashboard_integer_table::*, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter,
    NativeDashboardBoard, NativeDashboardCatalogError, NativeDashboardReadback,
    NativeDashboardWidgetIdentity, NativeDashboardWidgetSource, TablePage,
};
use rune::{Env, Runtime};
use std::{cell::{Cell, RefCell}, rc::Rc};
#[derive(Default)]
enum Configuration {
    #[default]
    Saved,
    Missing,
    NoSeries,
    WrongColumn,
}

#[derive(Default)]
struct Recorder {
    chart: bool,
    config: Configuration,
    chart_config_reads: Cell<usize>,
    scalar: bool,
    releases: usize,
    calls: Vec<Action>,
    log: Vec<String>,
    pending: Option<Action>,
    valid: bool,
    paused: bool,
}
struct Host(Rc<RefCell<Recorder>>);
fn target() -> Target {
    Target {
        board: "default".into(),
        widget: "44".into(),
        workflow: "recipe".into(),
    }
}
fn board() -> NativeDashboardBoard {
    NativeDashboardBoard {
        id: "default".into(),
        name: "Test".into(),
    }
}
datazen_ui_api::default_desktop_ports!(Host, except DashboardPort);

impl datazen_ui_api::ports::ConnectionPort for Host {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(vec![])
    }
}

impl datazen_ui_api::ports::DashboardPort for Host {
    fn native_dashboard_board(&self) -> Result<Option<NativeDashboardBoard>, String> {
        Ok(Some(board()))
    }

    fn list_native_dashboard_boards(
        &self,
    ) -> Result<Vec<NativeDashboardBoard>, NativeDashboardCatalogError> {
        Ok(vec![board()])
    }

    fn read_native_dashboard(
        &self,
        id: &str,
    ) -> Result<Option<NativeDashboardReadback>, NativeDashboardCatalogError> {
        assert_eq!(id, "default");
        Ok(Some(NativeDashboardReadback {
            board: board(),
            widgets: vec![NativeDashboardWidgetIdentity {
                id: "44".into(),
                title: "Integer table".into(),
                workflow_id: "recipe".into(),
                captured_run_id: None,
                layout: Default::default(),
                source: if self.0.borrow().chart {
                    NativeDashboardWidgetSource::IdleSqlChart
                } else {
                    NativeDashboardWidgetSource::IdleSqlTable
                },
            }],
        }))
    }

    fn supports_native_dashboard_integer_table(&self, t: &Target) -> bool {
        *t == target()
    }

    fn begin_native_dashboard_integer_table(&mut self, t: &Target, a: Action) -> bool {
        assert_eq!(*t, target());
        let mut r = self.0.borrow_mut();
        if r.pending.is_some() {
            return false;
        }
        r.calls.push(a.clone());
        r.pending = Some(a);
        true
    }

    fn poll_native_dashboard_integer_table(&mut self) -> Option<(Target, Action, Outcome)> {
        let mut r = self.0.borrow_mut();
        if r.paused {
            return None;
        }
        let a = r.pending.take()?;
        let result = match &a {
            Action::Run => {
                r.log.insert(0, "new".into());
                Outcome::Published("new".into())
            }
            Action::History => Outcome::History(
                r.log
                    .iter()
                    .map(|id| RunSummary {
                        execution: id.clone(),
                        completed_at_ms: 1700000000000,
                        row_count: 1,
                    })
                    .collect(),
            ),
            Action::Detail(id) if id == "failed" => Outcome::Unavailable,
            Action::Detail(id) if id == "empty" && r.log.contains(id) => {
                Outcome::ScalarDetail(ScalarTable {
                    columns: vec!["label".into(), "amount".into()],
                    rows: Vec::new(),
                })
            }
            Action::Detail(id) if id == "non-numeric" && r.log.contains(id) => {
                Outcome::ScalarDetail(ScalarTable {
                    columns: vec!["label".into(), "amount".into()],
                    rows: vec![vec![
                        ReportScalar::Text("plain".into()),
                        ReportScalar::Text("text".into()),
                    ]],
                })
            }
            Action::Detail(id) if r.chart && r.log.contains(id) => {
                Outcome::ScalarDetail(ScalarTable {
                    columns: vec!["label".into(), "amount".into()],
                    rows: vec![
                        vec![
                            ReportScalar::Text(format!("标签-{id}")),
                            ReportScalar::Real(-0.125),
                        ],
                        vec![
                            ReportScalar::Text("二".into()),
                            ReportScalar::Integer(i64::MAX),
                        ],
                    ],
                })
            }
            Action::Detail(id) if r.scalar && r.log.contains(id) => {
                Outcome::ScalarDetail(ScalarTable {
                    columns: vec!["mixed".into()],
                    rows: vec![
                        vec![ReportScalar::Text(format!("标签-{id}"))],
                        vec![ReportScalar::Real(-0.125)],
                        vec![ReportScalar::Integer(i64::MAX)],
                        vec![ReportScalar::Null],
                    ],
                })
            }
            Action::Detail(id) if r.log.contains(id) => Outcome::Detail(IntegerTable {
                columns: vec!["real_integer".into(), "nullable".into()],
                rows: vec![vec![
                    Some(if id == "old" { i64::MIN } else { i64::MAX }),
                    None,
                ]],
            }),
            _ => Outcome::Unavailable,
        };
        Some((target(), a, result))
    }

    fn native_dashboard_integer_table_display_lease(&mut self, _: &Target) -> Option<DisplayLease> {
        self.0
            .borrow()
            .valid
            .then(|| DisplayLease::from_host_nonce([5; 16]))
    }

    fn native_dashboard_integer_chart_config(
        &self,
        t: &Target,
        l: &DisplayLease,
    ) -> Option<datazen_ui_api::ChartConfig> {
        if !self.native_dashboard_integer_table_display_current(t, l) {
            return None;
        }
        let recorder = self.0.borrow();
        recorder.chart_config_reads.set(recorder.chart_config_reads.get() + 1);
        if !recorder.chart {
            return None;
        }
        let y_axes = match recorder.config {
            Configuration::Saved => vec!["amount".into()],
            Configuration::Missing => return None,
            Configuration::NoSeries => Vec::new(),
            Configuration::WrongColumn => vec!["undeclared".into()],
        };
        Some(datazen_ui_api::ChartConfig {
            x_axis: Some("label".into()),
            y_axes,
            ..Default::default()
        })
    }

    fn release_native_dashboard_integer_display(&mut self, t: &Target, l: &DisplayLease) {
        assert_eq!(*t, target());
        assert_eq!(l, &DisplayLease::from_host_nonce([5; 16]));
        self.0.borrow_mut().releases += 1;
    }

    fn native_dashboard_integer_table_display_current(&self, t: &Target, l: &DisplayLease) -> bool {
        *t == target() && self.0.borrow().valid && l == &DisplayLease::from_host_nonce([5; 16])
    }
}

impl datazen_ui_api::ports::TablePort for Host {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        panic!("unexpected table read")
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("unexpected write")
    }
}

impl DesktopAdapter for Host {}
fn mount(r: Rc<RefCell<Recorder>>, size: (f32, f32)) -> Runtime<AppState> {
    let mut rt = Runtime::new(
        AppState::default(),
        view,
        size,
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.state.desktop = Box::new(Host(r));
    rt.poll = Some(app_poll);
    click(&mut rt, "rail-dashboards");
    rt
}
fn frames(rt: &mut Runtime<AppState>) {
    for _ in 0..12 {
        rt.frame(1.0 / 60.0);
    }
}
fn click(rt: &mut Runtime<AppState>, key: &str) {
    frames(rt);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x, y);
    rt.frame(0.016);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    frames(rt);
}
#[test]
fn mounted_integer_run_restart_history_detail_and_revocation() {
    for size in [(960., 640.), (1440., 900.)] {
        let r = Rc::new(RefCell::new(Recorder {
            valid: true,
            log: vec!["old".into()],
            ..Recorder::default()
        }));
        let mut rt = mount(r.clone(), size);
        assert!(r.borrow().calls.is_empty());
        click(&mut rt, "dashboard-integer-44-run");
        assert_eq!(
            r.borrow().calls,
            [Action::Run, Action::Detail("new".into())]
        );
        assert!(rt.find("dashboard-exact-cell-0-1").is_some());
        let tree = rt.accessibility_json().to_string();
        assert!(tree.contains("9223372036854775807") && tree.contains("NULL"));
        drop(rt);
        r.borrow_mut().calls.clear();
        let mut rt = mount(r.clone(), size);
        assert!(r.borrow().calls.is_empty());
        click(&mut rt, "dashboard-integer-44-history");
        assert_eq!(
            r.borrow().calls,
            [Action::History, Action::Detail("new".into())]
        );
        click(&mut rt, "run-history-drawer-entry-old");
        assert_eq!(r.borrow().calls.last(), Some(&Action::Detail("old".into())));
        assert!(rt
            .accessibility_json()
            .to_string()
            .contains("-9223372036854775808"));
        r.borrow_mut().valid = false;
        rt.invalidate();
        frames(&mut rt);
        assert!(rt.find("dashboard-exact-data-grid").is_none());
        assert!(!rt
            .accessibility_json()
            .to_string()
            .contains("-9223372036854775808"));
        assert!(!r.borrow().calls.contains(&Action::Run));
        assert_eq!(r.borrow().chart_config_reads.get(), 0, "a plain table never reads chart configuration");
    }
}
#[test]
fn closing_history_during_index_fetch_drops_late_reply() {
    let r = Rc::new(RefCell::new(Recorder {
        valid: true,
        paused: true,
        log: vec!["old".into()],
        ..Recorder::default()
    }));
    let mut rt = mount(r.clone(), (1440., 900.));
    click(&mut rt, "dashboard-integer-44-history");
    click(&mut rt, "run-history-drawer-close");
    r.borrow_mut().paused = false;
    rt.invalidate();
    frames(&mut rt);
    assert_eq!(r.borrow().calls, [Action::History]);
    assert_eq!(
        r.borrow().releases,
        1,
        "orphaned terminal reply must release its exact lease"
    );
    assert!(
        rt.find("run-history-drawer").is_none() && rt.find("dashboard-exact-data-grid").is_none()
    );
}

#[test]
fn closing_visible_history_releases_the_display_observation() {
    let r = Rc::new(RefCell::new(Recorder {
        valid: true,
        log: vec!["old".into()],
        ..Recorder::default()
    }));
    let mut rt = mount(r.clone(), (960., 640.));
    click(&mut rt, "dashboard-integer-44-history");
    assert!(rt.find("dashboard-exact-data-grid").is_some());
    click(&mut rt, "run-history-drawer-close");
    assert_eq!(r.borrow().releases, 1);
    assert_eq!(
        r.borrow().calls,
        [Action::History, Action::Detail("old".into())]
    );
}

#[test]
fn mounted_scalar_snapshot_run_and_history_keep_types_without_reexecution() {
    for size in [(960., 640.), (1440., 900.)] {
        let r = Rc::new(RefCell::new(Recorder {
            scalar: true,
            valid: true,
            log: vec!["old".into()],
            ..Recorder::default()
        }));
        let mut rt = mount(r.clone(), size);
        click(&mut rt, "dashboard-integer-44-run");
        assert_eq!(
            r.borrow().calls,
            [Action::Run, Action::Detail("new".into())]
        );
        let rendered = rt.accessibility_json().to_string();
        for value in ["标签-new", "-0.125", "9223372036854775807", "NULL"] {
            assert!(rendered.contains(value), "{value}");
        }
        drop(rt);
        r.borrow_mut().calls.clear();
        let mut rt = mount(r.clone(), size);
        click(&mut rt, "dashboard-integer-44-history");
        click(&mut rt, "run-history-drawer-entry-old");
        assert_eq!(
            r.borrow().calls,
            [
                Action::History,
                Action::Detail("new".into()),
                Action::Detail("old".into())
            ]
        );
        let rendered = rt.accessibility_json().to_string();
        assert!(rendered.contains("标签-old") && !rendered.contains("标签-new"));
        assert_eq!(r.borrow().chart_config_reads.get(), 0, "a plain scalar table has no chart to load");
        r.borrow_mut().valid = false;
        rt.invalidate();
        frames(&mut rt);
        assert!(rt.find("dashboard-exact-data-grid").is_none());
        assert!(!rt.accessibility_json().to_string().contains("标签-old"));
    }
}

#[test]
fn mounted_saved_scalar_chart_history_toggle_is_read_only_and_revocation_hides_it() {
    for size in [(960., 640.), (1440., 900.)] {
        let r = Rc::new(RefCell::new(Recorder {
            valid: true,
            chart: true,
            log: vec!["old".into()],
            ..Recorder::default()
        }));
        let mut rt = mount(r.clone(), size);
        assert!(r.borrow().calls.is_empty());
        click(&mut rt, "dashboard-integer-44-run");
        assert_eq!(
            r.borrow().calls,
            [Action::Run, Action::Detail("new".into())]
        );
        assert!(rt.find("dashboard-stock-scalar-chart").is_some());
        assert!(r.borrow().chart_config_reads.get() > 0, "a chart still resolves its saved configuration");
        drop(rt);
        r.borrow_mut().calls.clear();
        let mut rt = mount(r.clone(), size);
        click(&mut rt, "dashboard-integer-44-history");
        assert!(rt.find("dashboard-stock-scalar-chart").is_some());
        click(&mut rt, "run-history-view-table");
        let tree = rt.accessibility_json().to_string();
        assert!(
            tree.contains("标签-new")
                && tree.contains("-0.125")
                && tree.contains("9223372036854775807")
        );
        click(&mut rt, "run-history-view-chart");
        assert!(rt.find("dashboard-stock-scalar-chart").is_some());
        assert_eq!(
            r.borrow().calls,
            [Action::History, Action::Detail("new".into())]
        );
        r.borrow_mut().valid = false;
        rt.invalidate();
        frames(&mut rt);
        assert!(rt.find("dashboard-stock-scalar-chart").is_none());
    }
}

fn assert_drawn_text(rt: &Runtime<AppState>, key: &str, expected: &str) {
    assert!(
        rt.elements().iter().any(|item| {
            !item.exiting
                && item.key.as_deref() == Some(key)
                && item.text.as_deref() == Some(expected)
        }),
        "{key} should visibly say {expected}"
    );
}

#[test]
fn the_saved_chart_renders_real_marks_and_the_same_table_without_another_run() {
    let r = Rc::new(RefCell::new(Recorder {
        chart: true,
        valid: true,
        log: vec!["old".into()],
        ..Recorder::default()
    }));
    let mut rt = mount(r.clone(), (1440., 900.));
    click(&mut rt, "dashboard-integer-44-history");
    assert!(rt.find("chart-canvas-container").is_some());
    assert!(rt.find("bar-chart-series-amount").is_some());
    assert!(rt.find("chart-empty-state").is_none());
    assert!(rt.find("run-history-view-toggle").is_some());
    click(&mut rt, "run-history-view-table");
    assert!(rt.find("dashboard-exact-data-grid").is_some());
    assert_drawn_text(&rt, "dashboard-exact-cell-0-0", "标签-old");
    assert_drawn_text(&rt, "dashboard-exact-cell-0-1", "-0.125");
    click(&mut rt, "run-history-view-chart");
    assert!(rt.find("chart-canvas-container").is_some());
    assert!(rt.find("dashboard-exact-data-grid").is_none());
    assert_eq!(
        r.borrow().calls,
        [Action::History, Action::Detail("old".into())]
    );
}

#[test]
fn absent_saved_chart_config_never_creates_a_chart_toggle_or_fake_series() {
    let r = Rc::new(RefCell::new(Recorder {
        chart: true,
        config: Configuration::Missing,
        valid: true,
        log: vec!["old".into()],
        ..Recorder::default()
    }));
    let mut rt = mount(r.clone(), (960., 640.));
    click(&mut rt, "dashboard-integer-44-history");
    assert_drawn_text(
        &rt,
        "chart-empty-state-text",
        datazen_ui::i18n::t("chart.empty.noConfig"),
    );
    assert!(rt.find("run-history-view-toggle").is_none());
    assert!(rt.find("chart-canvas-container").is_none());
    assert_eq!(
        r.borrow().calls,
        [Action::History, Action::Detail("old".into())]
    );
}

#[test]
fn an_empty_history_report_keeps_its_schema_and_both_read_only_views() {
    let r = Rc::new(RefCell::new(Recorder {
        chart: true,
        valid: true,
        log: vec!["empty".into()],
        ..Recorder::default()
    }));
    let mut rt = mount(r.clone(), (960., 640.));
    click(&mut rt, "dashboard-integer-44-history");
    assert_drawn_text(
        &rt,
        "chart-empty-state-text",
        datazen_ui::i18n::t("chart.empty.noData"),
    );
    assert!(rt.find("chart-canvas-container").is_none());
    click(&mut rt, "run-history-view-table");
    assert!(rt.find("dashboard-exact-no-rows").is_some());
    let tree = rt.accessibility_json().to_string();
    assert!(tree.contains("label") && tree.contains("amount"));
    assert!(rt.find("dashboard-exact-value-row-0").is_none());
    assert_eq!(
        r.borrow().calls,
        [Action::History, Action::Detail("empty".into())]
    );
}

#[test]
fn invalid_axes_cannot_manufacture_a_chart_and_cannot_hide_the_original_table() {
    for config in [Configuration::NoSeries, Configuration::WrongColumn] {
        let r = Rc::new(RefCell::new(Recorder {
            chart: true,
            config,
            valid: true,
            log: vec!["old".into()],
            ..Recorder::default()
        }));
        let mut rt = mount(r.clone(), (1440., 900.));
        click(&mut rt, "dashboard-integer-44-history");
        assert_drawn_text(
            &rt,
            "chart-empty-state-text",
            datazen_ui::i18n::t("chart.empty.noConfig"),
        );
        assert!(rt.find("chart-canvas-container").is_none());
        click(&mut rt, "run-history-view-table");
        assert_drawn_text(&rt, "dashboard-exact-cell-0-0", "标签-old");
        assert_eq!(
            r.borrow().calls,
            [Action::History, Action::Detail("old".into())]
        );
    }
}

#[test]
fn the_numeric_guard_rejects_text_series_with_the_real_chart_empty_reason() {
    let r = Rc::new(RefCell::new(Recorder {
        chart: true,
        valid: true,
        log: vec!["non-numeric".into()],
        ..Recorder::default()
    }));
    let mut rt = mount(r.clone(), (1440., 900.));
    click(&mut rt, "dashboard-integer-44-history");
    assert_drawn_text(
        &rt,
        "chart-empty-state-text",
        datazen_ui::i18n::t("chart.empty.noNumericField"),
    );
    assert!(rt.find("chart-canvas-container").is_none());
    click(&mut rt, "run-history-view-table");
    assert_drawn_text(&rt, "dashboard-exact-cell-0-0", "plain");
    assert_drawn_text(&rt, "dashboard-exact-cell-0-1", "text");
    assert_eq!(
        r.borrow().calls,
        [Action::History, Action::Detail("non-numeric".into())]
    );
}

#[test]
fn held_replacement_detail_cannot_present_the_retired_display_lease() {
    let r = Rc::new(RefCell::new(Recorder {
        chart: true,
        valid: true,
        log: vec!["old".into(), "next".into()],
        ..Recorder::default()
    }));
    let mut rt = mount(r.clone(), (1440., 900.));
    click(&mut rt, "dashboard-integer-44-history");
    click(&mut rt, "run-history-view-table");
    assert_drawn_text(&rt, "dashboard-exact-cell-0-0", "标签-old");
    r.borrow_mut().paused = true;
    click(&mut rt, "run-history-drawer-entry-next");
    assert!(rt.find("run-history-drawer-list-loading").is_some());
    assert!(rt.find("run-history-view-toggle").is_none());
    assert!(rt.find("dashboard-exact-data-grid").is_none());
    assert!(!rt.accessibility_json().to_string().contains("标签-old"));
    r.borrow_mut().paused = false;
    rt.invalidate();
    frames(&mut rt);
    assert_drawn_text(&rt, "dashboard-exact-cell-0-0", "标签-next");
    assert_eq!(
        r.borrow().calls,
        [
            Action::History,
            Action::Detail("old".into()),
            Action::Detail("next".into())
        ]
    );
}

#[test]
fn unavailable_history_detail_never_reuses_the_last_report_or_its_controls() {
    let r = Rc::new(RefCell::new(Recorder {
        chart: true,
        valid: true,
        log: vec!["old".into(), "failed".into()],
        ..Recorder::default()
    }));
    let mut rt = mount(r.clone(), (1440., 900.));
    click(&mut rt, "dashboard-integer-44-history");
    click(&mut rt, "run-history-view-table");
    assert_drawn_text(&rt, "dashboard-exact-cell-0-0", "标签-old");
    click(&mut rt, "run-history-drawer-entry-failed");
    assert_drawn_text(
        &rt,
        "run-history-drawer-index-error-text",
        datazen_ui::i18n::t("dashboard.legacyReportUnavailable"),
    );
    assert!(rt.find("dashboard-exact-data-grid").is_none());
    assert!(rt.find("run-history-view-toggle").is_none());
    assert!(!rt.accessibility_json().to_string().contains("标签-old"));
    assert_eq!(
        r.borrow().calls,
        [
            Action::History,
            Action::Detail("old".into()),
            Action::Detail("failed".into())
        ]
    );
}

#[test]
fn an_authorized_empty_history_does_not_fetch_or_invent_a_detail() {
    let recorder = Rc::new(RefCell::new(Recorder {
        valid: true,
        ..Recorder::default()
    }));
    let mut rt = mount(recorder.clone(), (960., 640.));
    click(&mut rt, "dashboard-integer-44-history");
    assert_drawn_text(
        &rt,
        "run-history-drawer-list-empty-text",
        datazen_ui::i18n::t("dashboard.noHistory"),
    );
    assert_drawn_text(
        &rt,
        "run-history-select-run-text",
        datazen_ui::i18n::t("dashboard.selectRun"),
    );
    assert!(rt.find("run-history-view-toggle").is_none());
    assert!(rt.find("dashboard-exact-data-grid").is_none());
    assert_eq!(recorder.borrow().calls, [Action::History]);
}

#[test]
fn reselecting_the_loaded_report_keeps_the_exact_detail_and_display_lease() {
    let recorder = Rc::new(RefCell::new(Recorder {
        scalar: true,
        valid: true,
        log: vec!["old".into(), "other".into()],
        ..Recorder::default()
    }));
    let mut rt = mount(recorder.clone(), (1440., 900.));
    click(&mut rt, "dashboard-integer-44-history");
    assert_drawn_text(&rt, "dashboard-exact-cell-0-0", "标签-old");
    let leases_before = recorder.borrow().releases;
    click(&mut rt, "run-history-drawer-entry-old");
    click(&mut rt, "run-history-drawer-entry-old");
    assert_drawn_text(&rt, "dashboard-exact-cell-0-0", "标签-old");
    let current = recorder.borrow();
    assert_eq!(
        current.calls,
        [Action::History, Action::Detail("old".into())]
    );
    assert_eq!(current.releases, leases_before);
}
