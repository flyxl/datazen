use super::*;
use datazen_ui_api::{AdapterDelivery, AdapterJob, ConnectionProfile, DesktopAdapter};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Debug, PartialEq, Eq)]
enum Call {
    Inventory(u64),
    Board(u64, String),
    Index(u64, String, String, String, String),
    Run(u64, String, String, String, String, String),
}

struct ReadOnly(Rc<RefCell<Vec<Call>>>);
datazen_ui_api::default_desktop_ports!(ReadOnly, except DashboardPort);
impl datazen_ui_api::ports::ConnectionPort for ReadOnly {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}
impl datazen_ui_api::ports::TablePort for ReadOnly {}
impl datazen_ui_api::ports::DashboardPort for ReadOnly {
    fn dashboard_read_only(&self) -> bool {
        true
    }
    fn begin_dashboard_inventory(&mut self, generation: u64) -> bool {
        self.0.borrow_mut().push(Call::Inventory(generation));
        true
    }
    fn begin_dashboard_snapshot(&mut self, generation: u64, id: &str) -> bool {
        self.0.borrow_mut().push(Call::Board(generation, id.into()));
        true
    }
    fn begin_dashboard_run_index(
        &mut self,
        generation: u64,
        board: &str,
        widget: &str,
        workflow: &str,
        revision: &str,
    ) -> bool {
        self.0.borrow_mut().push(Call::Index(
            generation,
            board.into(),
            widget.into(),
            workflow.into(),
            revision.into(),
        ));
        true
    }
    fn begin_dashboard_recorded_run(
        &mut self,
        generation: u64,
        board: &str,
        widget: &str,
        workflow: &str,
        revision: &str,
        id: &str,
    ) -> bool {
        self.0.borrow_mut().push(Call::Run(
            generation,
            board.into(),
            widget.into(),
            workflow.into(),
            revision.into(),
            id.into(),
        ));
        true
    }
}
impl DesktopAdapter for ReadOnly {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        panic!("Read-only board attempted a Native/SQL job: {job:?}")
    }
}

fn board(id: &str, workflow: &str) -> Dashboard {
    serde_json::from_value(serde_json::json!({
        "id":id, "name":"Same dashboard name", "createdAt":"2027-01-01T00:00:00Z","updatedAt":"2027-01-01T00:00:00Z",
        "layout":{"cols":12,"rowHeight":80},"enabled":true,"widgets":[{
            "id":"widget", "title":"Same card name", "workflowId":workflow,"viewMode":"table",
            "layout":{"x":0,"y":0,"w":12,"h":4},"refresh":{"mode":"manual","refreshSec":null},"enabled":true
        }]
    })).unwrap()
}

fn entry() -> RunIndexEntry {
    RunIndexEntry {
        id: "run".into(),
        started_at: "2027-01-01T00:00:00Z".into(),
        status: WidgetRunStatus::Ok,
        alert_fired: None,
    }
}

fn run(board: &str, workflow: &str) -> WidgetRun {
    WidgetRun {
        id: "run".into(),
        dashboard_id: board.into(),
        widget_id: "widget".into(),
        workflow_id: workflow.into(),
        started_at: entry().started_at,
        finished_at: "2027-01-01T00:00:01Z".into(),
        status: WidgetRunStatus::Ok,
        error: None,
        row_count: 1,
        columns: vec!["Exact".into()],
        rows: vec![vec![serde_json::json!(i64::MAX)]],
        alert_fired: None,
        alert_value: None,
    }
}

#[test]
fn mounted_read_only_dashboard_has_exact_recorded_results_and_rejects_a_changed_owner() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let mut state = AppState::default();
    state.desktop = Box::new(ReadOnly(calls.clone()));
    state.active = Section::Connections;
    state.select(Section::Dashboards);
    state.select(Section::Dashboards);
    assert_eq!(calls.borrow().as_slice(), &[Call::Inventory(1)]);
    state.deliver_host_job(AdapterDelivery::DashboardInventory {
        generation: 0,
        result: Ok(vec![board("retired", "old")]),
    });
    assert!(state
        .dashboard.native_dashboard_selection
        .recorded
        .inventory
        .is_none());
    state.deliver_host_job(AdapterDelivery::DashboardInventory {
        generation: 1,
        result: Ok(vec![board("a", "flow-a"), board("b", "flow-b")]),
    });
    let mut rt = rune::Runtime::new(
        state,
        crate::view,
        (960.0, 720.0),
        rune::Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    assert!(rt.find("dashboard-recorded-readonly").is_some());
    assert!(rt.find("dashboard-exact-board-a").is_some());
    assert!(rt.find("dashboard-exact-board-b").is_some());
    assert!(rt.find("dashboard-add-widget").is_none());
    assert!(rt.find("dashboard-exact-data-grid").is_none());
    assert_eq!(calls.borrow().as_slice(), &[Call::Inventory(1)]);
    rt.try_click("dashboard-recorded-view-widget")
        .expect("visible recorded result action");
    assert_eq!(
        calls.borrow().last(),
        Some(&Call::Index(
            2,
            "a".into(),
            "widget".into(),
            "flow-a".into(),
            "2027-01-01T00:00:00Z".into()
        ))
    );
    rt.state
        .deliver_host_job(AdapterDelivery::DashboardRunIndex {
            generation: 2,
            result: Ok(vec![entry()]),
        });
    assert_eq!(
        calls.borrow().last(),
        Some(&Call::Run(
            3,
            "a".into(),
            "widget".into(),
            "flow-a".into(),
            "2027-01-01T00:00:00Z".into(),
            "run".into()
        ))
    );
    rt.state
        .deliver_host_job(AdapterDelivery::DashboardRecordedRun {
            generation: 2,
            result: Ok(run("a", "flow-a")),
        });
    assert!(rt
        .state
        .dashboard.native_dashboard_selection
        .recorded
        .report
        .is_none());
    rt.state
        .deliver_host_job(AdapterDelivery::DashboardRecordedRun {
            generation: 3,
            result: Ok(run("a", "flow-a")),
        });
    rt.invalidate();
    rt.frame(0.0);
    let presented = rt
        .state
        .dashboard.native_dashboard_selection
        .recorded
        .report
        .as_ref()
        .unwrap()
        .run
        .as_ref()
        .unwrap();
    assert_eq!(presented.rows[0][0].as_i64(), Some(i64::MAX));
    assert!(rt.find("dashboard-exact-data-grid").is_some());

    rt.try_click("dashboard-exact-board-b")
        .expect("visible board tab");
    assert_eq!(calls.borrow().last(), Some(&Call::Board(4, "b".into())));
    rt.state
        .deliver_host_job(AdapterDelivery::DashboardRecordedRun {
            generation: 3,
            result: Ok(run("a", "flow-a")),
        });
    assert!(rt
        .state
        .dashboard.native_dashboard_selection
        .recorded
        .report
        .is_none());
    rt.state
        .deliver_host_job(AdapterDelivery::DashboardSnapshot {
            generation: 4,
            result: Ok(board("b", "flow-b")),
        });
    rt.invalidate();
    rt.frame(0.0);
    assert!(
        !rt.state.uses_exact_dashboard_route(),
        "read-only selection never grants Native edit authority"
    );
    assert!(rt.find("dashboard-exact-data-grid").is_none());
    rt.try_click("dashboard-recorded-view-widget")
        .expect("visible B result");
    rt.state
        .deliver_host_job(AdapterDelivery::DashboardRunIndex {
            generation: 5,
            result: Ok(vec![entry()]),
        });
    assert_eq!(
        calls.borrow().last(),
        Some(&Call::Run(
            6,
            "b".into(),
            "widget".into(),
            "flow-b".into(),
            "2027-01-01T00:00:00Z".into(),
            "run".into()
        ))
    );
    rt.state
        .deliver_host_job(AdapterDelivery::DashboardRecordedRun {
            generation: 6,
            result: Ok(run("b", "flow-a")),
        });
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.find("dashboard-recorded-unavailable").is_some());
    assert!(rt.find("dashboard-exact-board-b").is_none());
    assert!(rt.find("dashboard-exact-data-grid").is_none());
    assert!(rt
        .state
        .dashboard.native_dashboard_selection
        .recorded
        .report
        .is_none());
}

#[test]
fn inventory_retirement_duplicate_ids_and_empty_latest_never_fake_a_report() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let mut state = AppState::default();
    state.desktop = Box::new(ReadOnly(calls.clone()));
    state.active = Section::Connections;
    state.select(Section::Dashboards);
    state.select(Section::Connections);
    state.deliver_host_job(AdapterDelivery::DashboardInventory {
        generation: 1,
        result: Ok(vec![board("a", "flow-a")]),
    });
    assert!(state
        .dashboard.native_dashboard_selection
        .recorded
        .inventory
        .is_none());
    state.select(Section::Dashboards);
    state.deliver_host_job(AdapterDelivery::DashboardInventory {
        generation: 2,
        result: Ok(vec![board("a", "flow-a"), board("a", "other")]),
    });
    assert_eq!(
        state.dashboard.native_dashboard_selection.recorded.failed,
        Some(DashboardReadFailure::Unavailable)
    );
    state.load_recorded_dashboards();
    state.deliver_host_job(AdapterDelivery::DashboardInventory {
        generation: 3,
        result: Ok(vec![board("a", "flow-a")]),
    });
    let fixture = board("a", "flow-a");
    let owner = CardOwner::of(&fixture, &fixture.widgets[0]);
    state.show_recorded_dashboard_result(owner, 3);
    state.deliver_host_job(AdapterDelivery::DashboardRunIndex {
        generation: 4,
        result: Ok(Vec::new()),
    });
    assert_eq!(
        calls.borrow().last(),
        Some(&Call::Index(
            4,
            "a".into(),
            "widget".into(),
            "flow-a".into(),
            "2027-01-01T00:00:00Z".into()
        ))
    );
    assert!(state
        .dashboard.native_dashboard_selection
        .recorded
        .report
        .as_ref()
        .is_some_and(|shown| shown.run.is_none()));
    let owner = CardOwner::of(&fixture, &fixture.widgets[0]);
    state.show_recorded_dashboard_result(owner, 4);
    state.deliver_host_job(AdapterDelivery::DashboardRunIndex {
        generation: 5,
        result: Err(DashboardReadFailure::Changed),
    });
    let mut rt = rune::Runtime::new(
        state,
        crate::view,
        (960.0, 720.0),
        rune::Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    assert!(rt.find("dashboard-recorded-changed").is_some());
    assert!(rt.find("dashboard-exact-board-a").is_none());
    assert!(rt.find("dashboard-exact-data-grid").is_none());
    rt.try_click("dashboard-recorded-refresh")
        .expect("explicit refresh of changed scope");
    assert_eq!(calls.borrow().last(), Some(&Call::Inventory(6)));
    rt.state.select(Section::Connections);
    assert!(rt
        .state
        .dashboard.native_dashboard_selection
        .recorded
        .report
        .is_none());
}
