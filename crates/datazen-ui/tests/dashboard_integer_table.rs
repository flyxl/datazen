//! Mounted Light UI with an instrumented typed adapter. This verifies the
//! callbacks, not the SQLite or on-disk store (covered by host tests).
use datazen_ui::{app_poll, test_support::view, AppState};
use datazen_ui_api::{
    native_dashboard_integer_table::*, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter,
    NativeDashboardBoard, NativeDashboardCatalogError, NativeDashboardReadback,
    NativeDashboardWidgetIdentity, NativeDashboardWidgetSource, TablePage,
};
use rune::{Env, Runtime};
use std::{cell::RefCell, rc::Rc};
#[derive(Default)]
struct Recorder {
    chart: bool,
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
        (self.native_dashboard_integer_table_display_current(t, l) && self.0.borrow().chart).then(
            || datazen_ui_api::ChartConfig {
                x_axis: Some("label".into()),
                y_axes: vec!["amount".into()],
                ..Default::default()
            },
        )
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
