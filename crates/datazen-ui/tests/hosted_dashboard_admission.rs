//! Exercise the former in-memory report fallback through the real Dashboard
//! navigation and form. The older-port fixture checks dispatch, not persistence.
use datazen_ui::{i18n::t, start_shared_app_state, view, AppState};
use datazen_ui_api::{
    ports::{ConnectionPort, DashboardEditorPort, DashboardPort, TablePort},
    AdapterJob, ConnectionProfile, DashboardWidget, DesktopAdapter, UnimplementedAdapter,
    WorkspaceApi, DESKTOP_NOT_IMPLEMENTED,
};
use rune::{ElementInfo, Env, Runtime};
use std::{cell::RefCell, rc::Rc};

const TITLE: &str = "未保存 · working draft";
const QUERY: &str = "SELECT 31 AS retain_exact_sql";
const STORED: u64 = 117;
const RAW_READ_DIAGNOSTIC: &str = "Raw fixture storage diagnosis";

#[derive(Default)]
struct Calls {
    allow_save: bool,
    refuse_reads: bool,
    widgets: Vec<DashboardWidget>,
    submitted: Vec<(String, String)>,
    bars: Vec<u64>,
    jobs: Vec<u64>,
}

struct EarlierPort(Rc<RefCell<Calls>>);

datazen_ui_api::default_desktop_ports!(EarlierPort, except DashboardPort, DashboardEditorPort);

impl ConnectionPort for EarlierPort {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl TablePort for EarlierPort {}

impl DashboardPort for EarlierPort {
    fn dashboard_widgets(&self) -> Result<Vec<DashboardWidget>, String> {
        let seen = self.0.borrow();
        if seen.refuse_reads {
            return Err(RAW_READ_DIAGNOSTIC.to_owned());
        }
        Ok(seen.widgets.clone())
    }

    fn widget_bars(&self, id: u64) -> Result<Vec<(String, u32)>, String> {
        let mut seen = self.0.borrow_mut();
        seen.bars.push(id);
        if seen.refuse_reads {
            return Err(RAW_READ_DIAGNOSTIC.to_owned());
        }
        if seen.widgets.iter().any(|widget| widget.id == id) && seen.allow_save {
            Ok(vec![("exact older backend".to_owned(), 19)])
        } else {
            Err(DESKTOP_NOT_IMPLEMENTED.into())
        }
    }
}

impl DashboardEditorPort for EarlierPort {
    fn save_dashboard_widget(&mut self, title: &str, query: &str) -> Result<u64, String> {
        let mut seen = self.0.borrow_mut();
        seen.submitted.push((title.to_owned(), query.to_owned()));
        if !seen.allow_save {
            return Err(DESKTOP_NOT_IMPLEMENTED.into());
        }
        seen.widgets.push(DashboardWidget {
            id: STORED,
            title: title.to_owned(),
            kind: "bar".into(),
        });
        Ok(STORED)
    }
}

impl DesktopAdapter for EarlierPort {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        if let AdapterJob::WidgetBars { id, .. } = job {
            self.0.borrow_mut().jobs.push(id);
        }
        false
    }
}

fn mount(adapter: Option<Box<dyn DesktopAdapter>>) -> Runtime<AppState> {
    let mut rt = Runtime::new(
        start_shared_app_state(adapter),
        view,
        (1150.0, 790.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.settle_all();
    rt.frame(0.0);
}

fn element(rt: &Runtime<AppState>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|el| !el.exiting && el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn draft(rt: &mut Runtime<AppState>) {
    click(rt, "widget-title-input");
    rt.paste(TITLE);
    rt.frame(0.0);
    click(rt, "widget-query-input");
    rt.paste(QUERY);
    rt.frame(0.0);
    assert_draft(rt);
}

fn assert_draft(rt: &Runtime<AppState>) {
    assert_eq!(rt.state.widget_title.text, TITLE);
    assert_eq!(rt.state.widget_query.text, QUERY);
}

#[test]
fn hosted_without_reports_never_shows_memory_rows_or_loses_existing_draft() {
    let mut rt = mount(Some(Box::new(UnimplementedAdapter)));
    // Even if something populated the demo-only store earlier, no hosted
    // widget may be read from it or created there.
    let decoy = rt
        .state
        .workspace
        .save_dashboard_widget("stale", "SELECT 2")
        .unwrap();
    click(&mut rt, "rail-dashboards");
    let notice = element(&rt, "dashboard-report-read-error");
    assert_eq!(notice.role, "alert");
    assert_eq!(
        notice.text.as_deref(),
        Some(t("dashboard.backendUnavailable"))
    );
    for key in [
        "widget-form",
        "widget-save",
        "widget-refresh",
        "dashboard-widget-list",
        "dashboard-empty",
    ] {
        assert!(rt.find(key).is_none(), "{key} is not a hosted affordance");
    }
    assert!(rt.find(&format!("widget-{decoy}")).is_none());
    assert!(rt.state.widget_bars.is_empty());

    // Cover a draft saved by a previously mounted form before the port
    // was lost, as well as a queued Save click from that form.
    rt.state.widget_title = rune::TextEdit::new(TITLE);
    rt.state.widget_query = rune::TextEdit::new(QUERY);
    let before = rt.state.workspace.dashboard_widgets();
    rt.state.save_widget_form();
    rt.invalidate();
    rt.settle_all();
    rt.frame(0.0);
    assert_draft(&rt);
    assert_eq!(
        rt.state.widget_error.as_deref(),
        Some(DESKTOP_NOT_IMPLEMENTED),
    );
    assert_eq!(rt.state.workspace.dashboard_widgets(), before);
    assert!(!element(&rt, "widget-save").focusable);
    assert!(rt.find("widget-title-input").is_some());
    assert!(rt.find("widget-query-input").is_some());
    assert!(rt.find("widget-refresh").is_none());
    assert!(rt.state.widget_bars.is_empty());

    rt.state.begin_widget_bars_read(decoy);
    let read = &rt.state.widget_bars[&decoy];
    assert_eq!(read.error.as_deref(), Some(DESKTOP_NOT_IMPLEMENTED));
    assert!(read.bars.is_none() && !read.loading);
}

#[test]
fn earlier_readable_adapter_that_refuses_save_preserves_draft_without_starting_any_reads() {
    let calls = Rc::new(RefCell::new(Calls::default()));
    let mut rt = mount(Some(Box::new(EarlierPort(calls.clone()))));
    click(&mut rt, "rail-dashboards");
    assert!(rt.find("dashboard-report-read-error").is_none());
    draft(&mut rt);
    assert!(element(&rt, "widget-save").focusable);
    click(&mut rt, "widget-save");

    assert_draft(&rt);
    let notice = element(&rt, "widget-form-error");
    assert_eq!(
        notice.text.as_deref(),
        Some(t("dashboard.backendUnavailable"))
    );
    assert!(rt.state.workspace.dashboard_widgets().is_empty());
    let calls = calls.borrow();
    assert_eq!(calls.submitted, [(TITLE.to_owned(), QUERY.to_owned())]);
    assert!(calls.widgets.is_empty() && calls.jobs.is_empty() && calls.bars.is_empty());
    assert!(rt.state.widget_bars.is_empty());
}

#[test]
fn hosted_read_failures_never_display_an_unclassified_adapter_diagnosis() {
    let calls = Rc::new(RefCell::new(Calls {
        refuse_reads: true,
        ..Default::default()
    }));
    let mut rt = mount(Some(Box::new(EarlierPort(calls.clone()))));
    click(&mut rt, "rail-dashboards");
    let notice = element(&rt, "dashboard-report-read-error");
    assert_eq!(
        notice.text.as_deref(),
        Some(t("dashboard.legacyDashboardReadFailed"))
    );
    assert!(!rt
        .accessibility_json()
        .to_string()
        .contains(RAW_READ_DIAGNOSTIC));
    assert!(rt.find("widget-form").is_none());

    rt.state.begin_widget_bars_read(STORED);
    let read = &rt.state.widget_bars[&STORED];
    assert_eq!(
        read.error.as_deref(),
        Some("dashboard.legacyDashboardReadFailed")
    );
    assert!(read.bars.is_none());
    assert_eq!(calls.borrow().bars, [STORED]);
}

#[test]
fn earlier_adapter_success_keeps_its_real_port_read_and_save_callbacks() {
    let calls = Rc::new(RefCell::new(Calls {
        allow_save: true,
        ..Default::default()
    }));
    let mut rt = mount(Some(Box::new(EarlierPort(calls.clone()))));
    click(&mut rt, "rail-dashboards");
    draft(&mut rt);
    click(&mut rt, "widget-save");

    assert!(rt.state.widget_title.text.is_empty() && rt.state.widget_query.text.is_empty());
    assert!(rt.find(&format!("widget-{STORED}")).is_some());
    assert!(rt.find("widget-form-error").is_none());
    assert!(rt.state.workspace.dashboard_widgets().is_empty());
    let calls = calls.borrow();
    assert_eq!(calls.submitted, [(TITLE.to_owned(), QUERY.to_owned())]);
    assert_eq!(calls.widgets[0].id, STORED);
    assert_eq!(calls.jobs, [STORED]);
    assert_eq!(calls.bars, [STORED]);
    let read = &rt.state.widget_bars[&STORED];
    assert_eq!(
        read.bars.as_deref().unwrap()[0],
        ("exact older backend".to_owned(), 19)
    );
    assert!(read.error.is_none());
}

#[test]
fn explicitly_started_demo_retains_its_local_save_and_sample_chart() {
    let mut rt = mount(None);
    click(&mut rt, "rail-dashboards");
    draft(&mut rt);
    let before = rt.state.workspace.dashboard_widgets().len();
    click(&mut rt, "widget-save");
    let stored = rt.state.workspace.dashboard_widgets();
    assert_eq!(stored.len(), before + 1);
    assert_eq!(stored[before].title, TITLE);
    let read = &rt.state.widget_bars[&stored[before].id];
    assert_eq!(read.bars.as_deref().unwrap()[0], ("mon".to_owned(), 0));
    assert!(read.error.is_none());
}
