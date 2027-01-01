//! Mounted callback witness for the legacy/default report vs guarded authoring.
//! The adapter records only requests; no SQL is executed by this UI test.
use datazen_ui::test_support::view;
use datazen_ui::AppState;
use datazen_ui_api::native_dashboard_sql_add as sql_add;
use datazen_ui_api::{
    native_dashboard_widget_edit::{Error, LeaseId, PendingTarget, PreparedPendingQuery},
    native_legacy_dashboard_report::{ReportNumber, ReportRow, RunError, RunRequest},
    AdapterDelivery, AdapterJob, ColumnFilter, ColumnSort, ConnectionProfile, DashboardWidget,
    DesktopAdapter, NativeDashboardBoard, NativeDashboardCatalogError, NativeDashboardReadback,
    NativeDashboardWidgetIdentity, NativeDashboardWidgetSource, TablePage,
};
use rune::{Env, Runtime, TextEdit};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

const LEGACY_QUERY: &str = "SELECT 'fixture' AS label, 1 AS value";
const GUARDED_QUERY: &str = "SELECT \"id\" FROM main.\"customers\" ORDER BY \"id\" ASC LIMIT 2";

#[derive(Debug, PartialEq, Eq)]
enum Event {
    Job(u64),
    SaveLegacy,
    Typed(bool),
    Preview,
    Released,
    SaveGuarded,
    Scoped(String, String, String, u64),
    UnexpectedIdleJob,
}

#[derive(Clone, Copy, Default)]
enum ReadbackMode {
    #[default]
    Typed,
    Unsupported,
    Invalid,
}

#[derive(Default)]
struct SnapshotProbe {
    mode: Cell<ReadbackMode>,
    mixed: Cell<bool>,
    readbacks: Cell<usize>,
    flat_reads: Cell<usize>,
}

impl SnapshotProbe {
    fn failure(&self) -> Option<NativeDashboardCatalogError> {
        match self.mode.get() {
            ReadbackMode::Typed => None,
            ReadbackMode::Unsupported => Some(NativeDashboardCatalogError::Unsupported),
            ReadbackMode::Invalid => Some(NativeDashboardCatalogError::InvalidCatalog),
        }
    }
}

struct Host {
    snapshots: Option<Rc<SnapshotProbe>>,
    guarded: bool,
    stock: Option<bool>,
    fail_prepare: bool,
    typed: bool,
    ids: Vec<u64>,
    events: Rc<RefCell<Vec<Event>>>,
}
impl Host {
    fn board() -> NativeDashboardBoard {
        NativeDashboardBoard {
            id: "default".into(),
            name: "Synthetic board".into(),
        }
    }
}
datazen_ui_api::default_desktop_ports!(Host, except DashboardPort, DashboardEditorPort);

impl datazen_ui_api::ports::ConnectionPort for Host {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(vec![])
    }
}

impl datazen_ui_api::ports::DashboardPort for Host {
    fn native_dashboard_board(&self) -> Result<Option<NativeDashboardBoard>, String> {
        Ok(Some(Self::board()))
    }

    fn list_native_dashboard_boards(
        &self,
    ) -> Result<Vec<NativeDashboardBoard>, NativeDashboardCatalogError> {
        if let Some(error) = self.snapshots.as_deref().and_then(SnapshotProbe::failure) {
            return Err(error);
        }
        Ok(vec![Self::board()])
    }

    fn read_native_dashboard(
        &self,
        id: &str,
    ) -> Result<Option<NativeDashboardReadback>, NativeDashboardCatalogError> {
        assert_eq!(id, "default");
        if let Some(probe) = &self.snapshots {
            probe.readbacks.set(probe.readbacks.get() + 1);
            if let Some(error) = probe.failure() {
                return Err(error);
            }
        }
        let mut widgets = self
            .ids
            .iter()
            .map(|&native_id| NativeDashboardWidgetIdentity {
                id: native_id.to_string(),
                title: format!("Legacy {native_id}"),
                workflow_id: format!("workflow-{native_id}"),
                source: if native_id == 44 {
                    NativeDashboardWidgetSource::IdleSqlTable
                } else {
                    NativeDashboardWidgetSource::LegacyDefaultChart { native_id }
                },
                captured_run_id: None,
                layout: Default::default(),
            })
            .collect::<Vec<_>>();
        if self.guarded || self.snapshots.as_ref().is_some_and(|probe| probe.mixed.get()) {
            widgets.push(NativeDashboardWidgetIdentity {
                id: "guarded".into(),
                title: "Guarded".into(),
                workflow_id: "recipe".into(),
                source: NativeDashboardWidgetSource::PendingQueryReport,
                captured_run_id: None,
                layout: Default::default(),
            });
        }
        Ok(Some(NativeDashboardReadback {
            board: Self::board(),
            widgets,
        }))
    }

    fn native_dashboard_report_session_open(&self) -> bool {
        true
    }

    fn dashboard_widgets(&self) -> Result<Vec<DashboardWidget>, String> {
        if let Some(probe) = &self.snapshots {
            probe.flat_reads.set(probe.flat_reads.get() + 1);
        }
        Ok(self
            .ids
            .iter()
            .map(|&id| DashboardWidget {
                id,
                title: format!("Legacy {id}"),
                kind: "bar".into(),
            })
            .collect())
    }

    fn widget_bars(&self, _: u64) -> Result<Vec<(String, u32)>, String> {
        unreachable!("the spy always accepts the asynchronous bars job")
    }

    fn supports_native_legacy_dashboard_report(&self) -> bool {
        self.typed
    }

    fn native_legacy_dashboard_report_available(&self, request: &RunRequest) -> bool {
        self.typed && request.board_id == "default"
            && request.widget_id != "11" // definitive unavailability control
            && self.ids.iter().any(|id| request.widget_id==id.to_string()
                && request.workflow_id==format!("workflow-{id}"))
    }
}

impl datazen_ui_api::ports::DashboardEditorPort for Host {
    fn prepare_native_dashboard_sql_add(
        &mut self,
        board: &str,
    ) -> Result<sql_add::Prepared, sql_add::Error> {
        if self.fail_prepare {
            return Err(sql_add::Error::Unavailable);
        }
        if self.stock.is_none() {
            return Err(sql_add::Error::Unsupported);
        }
        assert_eq!(board, "default");
        Ok(sql_add::Prepared {
            lease: sql_add::LeaseId::from_host_id("current-lease".into()),
            board_id: board.into(),
            connection_id: "selected".into(),
            database_options: sql_add::DatabaseOptions {
                names: vec!["reporting".into(), "archive".into()],
                default: None,
            },
            preview_database: Some("reporting".into()),
        })
    }

    fn preview_native_dashboard_sql_add_columns(
        &self,
        lease: &sql_add::LeaseId,
        database: &str,
        sql: &str,
    ) -> Result<Vec<String>, sql_add::Error> {
        assert!(*lease == sql_add::LeaseId::from_host_id("current-lease".into()));
        assert_eq!(sql, "SELECT 1 AS v");
        assert_eq!(database, "reporting");
        self.events.borrow_mut().push(Event::Preview);
        Ok(vec!["v".into()])
    }

    fn save_native_dashboard_sql_add(
        &mut self,
        r: sql_add::Request,
    ) -> Result<String, sql_add::Error> {
        assert!(r.lease == sql_add::LeaseId::from_host_id("current-lease".into()));
        assert_eq!(
            (
                r.board_id.as_str(),
                r.connection_id.as_str(),
                r.sql.as_str()
            ),
            ("default", "selected", "SELECT 1 AS v")
        );
        assert_eq!(r.database, "reporting");
        assert!(!r.title.unwrap().is_empty());
        assert!(matches!(
            r.view_mode,
            datazen_ui_api::dashboard_types::ViewMode::Chart
        ));
        let config = r.chart_config.unwrap();
        assert_eq!(config.x_axis.as_deref(), Some("v"));
        assert_eq!(config.y_axes, vec!["v"]);
        let ok = self.stock.unwrap();
        self.events.borrow_mut().push(Event::Typed(ok));
        if ok {
            self.ids.push(33);
            Ok("33".into())
        } else {
            Err(sql_add::Error::Unsupported)
        }
    }

    fn release_native_dashboard_sql_add(&mut self, _: &sql_add::LeaseId) {
        self.events.borrow_mut().push(Event::Released);
    }

    fn save_dashboard_widget(&mut self, title: &str, sql: &str) -> Result<u64, String> {
        assert!(!self.guarded);
        assert_eq!((title, sql), ("New Legacy", LEGACY_QUERY));
        self.events.borrow_mut().push(Event::SaveLegacy);
        self.ids.push(33);
        Ok(33)
    }

    fn supports_native_dashboard_pending_query(&self) -> bool {
        self.guarded
    }

    fn prepare_native_dashboard_pending_query(
        &mut self,
        target: PendingTarget,
    ) -> Result<PreparedPendingQuery, Error> {
        assert!(self.guarded);
        assert_eq!(target.board, "default");
        assert!(target.widget.is_none());
        Ok(PreparedPendingQuery {
            lease_id: LeaseId::from_host_id("test-current-draft".into()),
            title: "Guarded new".into(),
            sql: GUARDED_QUERY.into(),
        })
    }

    fn commit_native_dashboard_pending_query(
        &mut self,
        lease: LeaseId,
        title: &str,
        sql: &str,
    ) -> Result<String, Error> {
        assert!(lease == LeaseId::from_host_id("test-current-draft".into()));
        assert_eq!((title, sql), ("Guarded new", GUARDED_QUERY));
        self.events.borrow_mut().push(Event::SaveGuarded);
        Ok("guarded-new".into())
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
        unreachable!("no table work")
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        unreachable!("no database writes")
    }
}

impl DesktopAdapter for Host {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        if self.ids == [44] {
            self.events.borrow_mut().push(Event::UnexpectedIdleJob);
            return false;
        }
        match job {
            AdapterJob::WidgetBars { id, .. } => {
                self.events.borrow_mut().push(Event::Job(id));
                true
            }
            AdapterJob::RunNativeLegacyDashboardReport(request) if self.typed => {
                self.events.borrow_mut().push(Event::Scoped(
                    request.board_id,
                    request.widget_id,
                    request.workflow_id,
                    request.generation,
                ));
                true
            }
            _ => false,
        }
    }
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("missing mounted {key}"));
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..8 {
        rt.frame(1.0 / 60.0);
    }
}

fn application(guarded: bool) -> (Runtime<AppState>, Rc<RefCell<Vec<Event>>>) {
    app_with(guarded, false, (1440.0, 900.0))
}

fn app_with(
    guarded: bool,
    typed: bool,
    size: (f32, f32),
) -> (Runtime<AppState>, Rc<RefCell<Vec<Event>>>) {
    let mut rt = Runtime::new(
        AppState::default(),
        view,
        size,
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    let events = Rc::new(RefCell::new(Vec::new()));
    rt.state.desktop = Box::new(Host {
        snapshots: None,
        guarded,
        typed,
        stock: None,
        fail_prepare: false,
        ids: vec![11, 22],
        events: events.clone(),
    });
    (rt, events)
}

#[test]
fn default_board_sql_add_saves_without_running_new_or_sibling_cards() {
    let (mut rt, events) = application(false);
    click(&mut rt, "rail-dashboards");
    assert_eq!(*events.borrow(), [Event::Job(11), Event::Job(22)]);
    events.borrow_mut().clear();

    // Check the add card on the mounted dashboard before activating it.
    assert!(rt.find("dashboard-add-widget-icon").is_some());
    let elements = rt.elements();
    let element = |key: &str| {
        elements
            .iter()
            .find(|node| !node.exiting && node.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"))
    };
    let card = element("dashboard-add-widget");
    let [_, _, width, height] = card.rect;
    assert!(
        width > 0.0 && height >= 319.5,
        "add card: {width} × {height}"
    );
    assert_eq!(
        element("dashboard-add-widget-text").text.as_deref(),
        Some(datazen_ui::i18n::t("dashboard.addWidget"))
    );
    click(&mut rt, "dashboard-add-widget");
    assert!(
        events.borrow().is_empty(),
        "opening a draft does not dispatch"
    );
    rt.state.widget_title = TextEdit::new("New Legacy");
    rt.state.widget_query = TextEdit::new(LEGACY_QUERY);
    rt.invalidate();
    click(&mut rt, "widget-save");
    assert_eq!(*events.borrow(), [Event::SaveLegacy]);
    assert!(rt.find("widget-save").is_none(), "closed after saving");
    events.borrow_mut().clear();
    click(&mut rt, "widget-refresh");
    assert_eq!(
        *events.borrow(),
        [Event::Job(11), Event::Job(22), Event::Job(33)]
    );
}

#[test]
fn exact_dashboard_navigation_and_pending_save_dispatch_no_legacy_bars_jobs() {
    let (mut rt, events) = application(true);
    click(&mut rt, "rail-dashboards");
    assert!(events.borrow().is_empty());
    click(&mut rt, "dashboard-add-pending-query");
    assert!(events.borrow().is_empty());
    click(&mut rt, "dashboard-pending-query-save");
    assert_eq!(*events.borrow(), [Event::SaveGuarded]);
}

#[test]
fn supported_default_routes_only_approved_clicked_widget_and_ignores_wrong_source() {
    for logical_size in [(960.0, 640.0), (1440.0, 900.0)] {
        let (mut rt, events) = app_with(false, true, logical_size);
        click(&mut rt, "rail-dashboards");
        assert!(
            events.borrow().is_empty(),
            "entry must not execute any report"
        );
        assert!(rt.find("dashboard-legacy-run-11-unavailable").is_some());
        click(&mut rt, "dashboard-legacy-run-11");
        assert!(
            events.borrow().is_empty(),
            "unavailable action must not enqueue"
        );

        click(&mut rt, "dashboard-legacy-run-22");
        let mut request = {
            let events = events.borrow();
            let [Event::Scoped(board, widget, workflow, generation)] = events.as_slice() else {
                panic!("wrong dispatches: {events:?}");
            };
            assert_eq!(
                (board.as_str(), widget.as_str(), workflow.as_str()),
                ("default", "22", "workflow-22")
            );
            RunRequest {
                board_id: board.clone(),
                widget_id: widget.clone(),
                workflow_id: workflow.clone(),
                generation: *generation,
            }
        };
        let mut wrong = request.clone();
        wrong.workflow_id = "another-recipe".into();
        rt.state
            .deliver_host_job(AdapterDelivery::NativeLegacyDashboardReportRan {
                request: wrong,
                result: Ok(vec![]),
            });
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("dashboard-legacy-run-22-running").is_some());
        assert!(rt.find("dashboard-legacy-run-22-output-empty").is_none());

        rt.state
            .deliver_host_job(AdapterDelivery::NativeLegacyDashboardReportRan {
                request: request.clone(),
                result: Ok(vec![
                    ReportRow {
                        label: "Same".into(),
                        value: ReportNumber::Real(-3.25),
                    },
                    ReportRow {
                        label: "Same".into(),
                        value: ReportNumber::Integer(2),
                    },
                    ReportRow {
                        label: "零".into(),
                        value: ReportNumber::Integer(0),
                    },
                ]),
            });
        rt.invalidate();
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }
        let elements = rt.elements();
        let element = |key: &str| {
            elements
                .iter()
                .find(|el| !el.exiting && el.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"))
        };
        let sign = |key: &str| element(key).rect;
        let label = |key: &str| element(key).text.as_deref();
        assert_eq!(
            label("dashboard-legacy-run-22-output-row-0-label"),
            Some("Same")
        );
        assert_eq!(
            label("dashboard-legacy-run-22-output-row-1-label"),
            Some("Same")
        );
        assert_eq!(
            label("dashboard-legacy-run-22-output-row-0-value"),
            Some("-3.25")
        );
        assert_eq!(
            label("dashboard-legacy-run-22-output-row-1-value"),
            Some("2")
        );
        assert_eq!(
            label("dashboard-legacy-run-22-output-row-2-value"),
            Some("0")
        );
        let neg = sign("dashboard-legacy-run-22-output-row-0-negative");
        let neg_axis = sign("dashboard-legacy-run-22-output-row-0-zero-axis");
        let pos = sign("dashboard-legacy-run-22-output-row-1-positive");
        let pos_axis = sign("dashboard-legacy-run-22-output-row-1-zero-axis");
        assert!(neg[2] > 0.0 && neg[0] + neg[2] <= neg_axis[0] + 0.5);
        assert!(pos[2] > 0.0 && pos[0] >= pos_axis[0] + pos_axis[2] - 0.5);
        assert!(rt.find("dashboard-legacy-run-11-output").is_none());

        click(&mut rt, "dashboard-legacy-run-22");
        rt.state
            .deliver_host_job(AdapterDelivery::NativeLegacyDashboardReportRan {
                request: request.clone(),
                result: Ok(vec![]),
            });
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("dashboard-legacy-run-22-running").is_some());
        request.generation += 1;
        rt.state
            .deliver_host_job(AdapterDelivery::NativeLegacyDashboardReportRan {
                request: request.clone(),
                result: Err(RunError::SourceNeedsInitialization),
            });
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("dashboard-legacy-run-22-error").is_some());
        assert!(rt.find("dashboard-legacy-run-22-output-rows").is_none());

        click(&mut rt, "dashboard-legacy-run-22");
        request.generation += 1;
        rt.state
            .deliver_host_job(AdapterDelivery::NativeLegacyDashboardReportRan {
                request,
                result: Ok(vec![]),
            });
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("dashboard-legacy-run-22-output-empty").is_some());
    }
}

#[test]
fn supported_default_add_and_save_dispatch_no_job() {
    let (mut rt, events) = app_with(false, true, (1440.0, 900.0));
    click(&mut rt, "rail-dashboards");
    click(&mut rt, "dashboard-add-widget");
    assert!(events.borrow().is_empty());
    rt.state.widget_title = TextEdit::new("New Legacy");
    rt.state.widget_query = TextEdit::new(LEGACY_QUERY);
    rt.invalidate();
    click(&mut rt, "widget-save");
    assert_eq!(*events.borrow(), [Event::SaveLegacy]);
}

fn choose_stock_editor_option(rt: &mut Runtime<AppState>, field: &str) {
    let trigger = format!("{field}-trigger");
    rt.update(|_, tx| tx.scroll_center_in_instant("widget-editor-drawer-body", &trigger));
    click(rt, &trigger);
    assert!(
        rt.find(&format!("{field}-content")).is_some(),
        "{field} listbox did not open"
    );
    assert!(rt.find("option0").is_some(), "{field} has no first option");
    click(rt, "option0");
}

#[test]
fn stock_drawer_save_uses_selected_owner_and_never_falls_back_after_typed_failure() {
    for ok in [true, false] {
        let (mut rt, events) = application(false);
        rt.state.desktop = Box::new(Host {
            snapshots: None,
            guarded: false,
            typed: false,
            stock: Some(ok),
            fail_prepare: false,
            ids: vec![11, 22],
            events: events.clone(),
        });
        click(&mut rt, "rail-dashboards");
        events.borrow_mut().clear();
        click(&mut rt, "dashboard-add-widget");
        assert!(rt.find("widget-editor-drawer").is_some());
        assert!(rt.find("dashboard-sql-editor").is_some());
        assert!(rt.find("widget-save").is_none());
        click(&mut rt, "widget-editor-save");
        assert!(
            events.borrow().is_empty(),
            "ambiguous database must be chosen"
        );
        choose_stock_editor_option(&mut rt, "widget-editor-database-select");
        assert!(rt.find("widget-editor-stock-x-trigger").is_none());
        click(&mut rt, "dashboard-stock-preview-columns");
        assert_eq!(*events.borrow(), [Event::Preview]);
        choose_stock_editor_option(&mut rt, "widget-editor-stock-x");
        choose_stock_editor_option(&mut rt, "widget-editor-stock-y");
        assert_eq!(
            *events.borrow(),
            [Event::Preview],
            "choosing axes neither writes nor executes"
        );
        click(&mut rt, "widget-editor-save");
        if ok {
            assert_eq!(
                *events.borrow(),
                [Event::Preview, Event::Typed(true), Event::Released]
            );
            assert!(rt.find("widget-editor-drawer").is_none());
        } else {
            assert_eq!(*events.borrow(), [Event::Preview, Event::Typed(false)]);
            assert!(rt.find("widget-editor-drawer").is_some());
            click(&mut rt, "widget-editor-cancel");
            assert_eq!(
                *events.borrow(),
                [Event::Preview, Event::Typed(false), Event::Released]
            );
        }
    }
}

#[test]
fn leaving_a_board_releases_its_stock_editor_before_return() {
    use datazen_ui::Section;

    for destination in [Section::Workflows, Section::Settings] {
        let (mut rt, events) = application(false);
        rt.state.desktop = Box::new(Host {
            snapshots: None,
            guarded: false,
            typed: true,
            stock: Some(true),
            fail_prepare: false,
            ids: vec![11, 22],
            events: events.clone(),
        });
        click(&mut rt, "rail-dashboards");
        click(&mut rt, "dashboard-add-widget");
        assert!(rt.find("widget-editor-drawer").is_some());
        events.borrow_mut().clear();

        rt.state.select(destination);
        assert_eq!(*events.borrow(), [Event::Released]);
        if destination == Section::Settings {
            rt.state.leave_settings();
        } else {
            rt.state.select(Section::Dashboards);
        }
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("widget-editor-drawer").is_none());
        click(&mut rt, "dashboard-add-widget");
        click(&mut rt, "widget-editor-cancel");
        assert_eq!(*events.borrow(), [Event::Released, Event::Released]);
    }
}

#[test]
fn leaving_a_failed_drawer_prepare_allows_a_fresh_add_on_return() {
    use datazen_ui::Section;

    for destination in [Section::Workflows, Section::Settings] {
        let (mut rt, events) = application(false);
        rt.state.desktop = Box::new(Host {
            snapshots: None,
            guarded: false,
            typed: true,
            stock: Some(true),
            fail_prepare: true,
            ids: Vec::new(),
            events: events.clone(),
        });
        click(&mut rt, "rail-dashboards");
        click(&mut rt, "dashboard-add-widget");
        assert!(rt.find("widget-form-error").is_some());
        assert!(rt.find("widget-form").is_none());
        rt.state.select(destination);
        if destination == Section::Settings {
            rt.state.leave_settings();
        } else {
            rt.state.select(Section::Dashboards);
        }
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("widget-form-error").is_none());
        click(&mut rt, "dashboard-add-widget");
        assert!(rt.find("widget-form-error").is_some());
        assert!(
            events.borrow().is_empty(),
            "failed prepare did not acquire a lease or save"
        );
    }
}

#[test]
fn stock_sql_table_card_is_idle_without_a_capture_or_dispatch() {
    for size in [(960.0, 640.0), (1440.0, 900.0)] {
        let events = Rc::new(RefCell::new(Vec::new()));
        let mut rt = Runtime::new(
            AppState::default(),
            view,
            size,
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.state.desktop = Box::new(Host {
            snapshots: None,
            guarded: false,
            typed: true,
            stock: Some(true),
            fail_prepare: false,
            ids: vec![44],
            events: events.clone(),
        });
        click(&mut rt, "rail-dashboards");
        assert!(rt.find("dashboard-exact-widget-44").is_some());
        assert!(rt.find("dashboard-stock-table-not-run").is_some());
        assert!(rt.find("dashboard-exact-data-grid").is_none());
        assert!(rt.find("dashboard-exact-retained-expand-44").is_none());
        assert!(rt.find("dashboard-legacy-run-44").is_none());
        assert!(events.borrow().is_empty());
    }
}

thread_local! {
    static DASHBOARD_RENDERS: Cell<usize> = const { Cell::new(0) };
}

fn counted_dashboard(state: &AppState, cx: &mut rune::Cx<AppState>) -> rune::El {
    DASHBOARD_RENDERS.with(|count| count.set(count.get() + 1));
    view(state, cx)
}

fn readback_fixture(
    mode: ReadbackMode,
) -> (
    Runtime<AppState>,
    Rc<SnapshotProbe>,
    Rc<RefCell<Vec<Event>>>,
) {
    DASHBOARD_RENDERS.with(|count| count.set(0));
    let snapshots = Rc::new(SnapshotProbe::default());
    snapshots.mode.set(mode);
    let events = Rc::new(RefCell::new(Vec::new()));
    let mut state = AppState::default();
    state.active = datazen_ui::Section::Dashboards;
    state.desktop = Box::new(Host {
        snapshots: Some(Rc::clone(&snapshots)),
        guarded: false,
        stock: None,
        fail_prepare: false,
        typed: true,
        ids: vec![11, 22],
        events: Rc::clone(&events),
    });
    let mut rt = Runtime::new(
        state,
        counted_dashboard,
        (1440.0, 900.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    for _ in 0..8 {
        rt.frame(1.0 / 60.0);
    }
    (rt, snapshots, events)
}

#[test]
fn typed_legacy_grid_and_its_mixed_successor_use_one_dashboard_snapshot_per_render() {
    let (mut rt, snapshots, events) = readback_fixture(ReadbackMode::Typed);
    assert!(rt.find("dashboard-report-grid").is_some());
    assert!(rt.find("dashboard-exact-grid").is_none());
    assert!(rt.find("dashboard-add-widget").is_some());
    let grid = rt.elements();
    for key in ["widget-11", "widget-22", "dashboard-add-widget"] {
        let tile = grid
            .iter()
            .find(|node| !node.exiting && node.key.as_deref() == Some(key))
            .expect("confirmed legacy grid tile");
        assert!(tile.rect[3] >= 319.5, "{key} lost the default report floor");
    }
    let renders = DASHBOARD_RENDERS.with(Cell::get);
    assert!(renders > 0);
    assert_eq!(snapshots.readbacks.get(), renders);
    assert_eq!(snapshots.flat_reads.get(), 0);
    assert!(events.borrow().is_empty());

    snapshots.mixed.set(true);
    rt.invalidate();
    for _ in 0..8 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.find("dashboard-exact-grid").is_some());
    assert!(rt.find("dashboard-report-grid").is_none());
    let mixed_renders = DASHBOARD_RENDERS.with(Cell::get);
    assert!(mixed_renders > renders);
    assert_eq!(
        snapshots.readbacks.get(),
        mixed_renders,
        "routing's exact snapshot is not fetched again"
    );
    assert_eq!(snapshots.flat_reads.get(), 0);
    assert!(
        events.borrow().is_empty(),
        "neither route runs reports simply to render"
    );
}

#[test]
fn only_the_unsupported_old_provider_can_use_the_flat_widget_list() {
    let (old, snapshots, events) = readback_fixture(ReadbackMode::Unsupported);
    assert!(old.find("dashboard-report-grid").is_some());
    assert!(old.find("widget-11").is_some());
    assert!(snapshots.flat_reads.get() > 0);
    assert!(events.borrow().is_empty());

    let (failed, snapshots, events) = readback_fixture(ReadbackMode::Invalid);
    assert!(failed.find("dashboard-board-error").is_some());
    assert!(failed.find("widget-11").is_none());
    assert_eq!(
        snapshots.flat_reads.get(),
        0,
        "a failed typed read must not be relabelled as an old provider"
    );
    assert!(events.borrow().is_empty());
}
