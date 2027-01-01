//! Exercise actual home surfaces and their typed history job/receipt owner.
//! The fake React props are not part of the production state.

use datazen_ui::{app_key, app_poll, view, AppState, Section};
use datazen_ui_api::{
    native_navigator_objects::Attachment, AdapterDelivery, AdapterJob, ColumnFilter, ColumnSort,
    ConnectionProfile, DesktopAdapter, GlobalQueryHistoryEntry, GlobalQueryHistoryEpoch,
    GlobalQueryHistoryPage, GlobalQueryHistoryRequest, QueryHistoryRecord, TablePage, WorkspaceApi,
};
use rune::{Env, Runtime};
use std::{cell::RefCell, rc::Rc};

pub(super) struct Probe {
    pub owner: Attachment,
    pub supported: bool,
    pub requests: Vec<(GlobalQueryHistoryEpoch, GlobalQueryHistoryRequest)>,
    pub replies: Vec<AdapterDelivery>,
}

struct Adapter(Rc<RefCell<Probe>>);

datazen_ui_api::default_desktop_ports!(Adapter, except SqlWorkspacePort, QueryPort);

fn profile() -> ConnectionProfile {
    ConnectionProfile {
        id: "local".into(),
        name: "Actual home fixture".into(),
        engine: "sqlite".into(),
        host: None,
    }
}

impl datazen_ui_api::ports::ConnectionPort for Adapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(vec![profile()])
    }

    fn native_navigator_objects_attachment(&self) -> Option<Attachment> {
        Some(self.0.borrow().owner.clone())
    }
}

impl datazen_ui_api::ports::SqlWorkspacePort for Adapter {
    fn supports_global_query_history(&self) -> bool {
        self.0.borrow().supported
    }
}

impl datazen_ui_api::ports::QueryPort for Adapter {
    fn begin_owned_native_query(
        &mut self,
        _: u32,
        _: u32,
        _: String,
        _: datazen_ui_api::NativeQueryDatabase,
        _: Option<Attachment>,
        _: bool,
    ) -> bool {
        panic!("history previews never dispatch SQL")
    }
}

impl datazen_ui_api::ports::TablePort for Adapter {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        panic!("a history preview or View All must not read a table")
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("a history preview or View All must not write SQL")
    }
}

impl DesktopAdapter for Adapter {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        match job {
            AdapterJob::ReadGlobalQueryHistory { epoch, request } => {
                self.0.borrow_mut().requests.push((epoch, request));
                true
            }
            AdapterJob::RunQuery { .. } => {
                panic!("a history preview or View All must not execute SQL")
            }
            _ => false,
        }
    }

    fn poll_jobs(&mut self) -> Vec<AdapterDelivery> {
        std::mem::take(&mut self.0.borrow_mut().replies)
    }
}

fn attachment() -> Attachment {
    Attachment {
        connection: "local".into(),
        generation: 7,
        attachment_token: "recent-fixture".into(),
        engine: "sqlite".into(),
        quote_char: '"',
        default_database: Some("main".into()),
        object_kinds: vec![],
        object_databases: vec![],
        database_counts: false,
        relation_reads: true,
        batch_export: false,
        file_csv_import: false,
        server_status: false,
        process_list: false,
        terminate_process: false,
        privileges: false,
        grant_options: Vec::new(),
        revoke_table_privilege: false,
        drop_privilege_role: false,
        document_reads: false,
        document_writes: false,
    }
}

pub(super) fn runtime(
    connected: bool,
    supported: bool,
    dark: bool,
    size: (f32, f32),
) -> (Runtime<AppState>, Rc<RefCell<Probe>>) {
    let probe = Rc::new(RefCell::new(Probe {
        owner: attachment(),
        supported,
        requests: Vec::new(),
        replies: Vec::new(),
    }));
    let mut state = AppState::default();
    state.desktop = Box::new(Adapter(probe.clone()));
    state.desktop_connections = Some(vec![profile()]);
    if connected {
        state.workspace.connect("local").unwrap();
        state.desktop_catalog = Some(state.workspace.catalog());
        state.desktop_connection = Some("local".into());
        state.navigator_value_search_session_generation = Some(7);
        state.active = Section::Workspace;
    }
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
    rt.window_focus(true);
    settle(&mut rt);
    (rt, probe)
}

pub(super) fn settle(rt: &mut Runtime<AppState>) {
    for _ in 0..10 {
        rt.frame(0.05);
    }
}

pub(super) fn click(rt: &mut Runtime<AppState>, key: &str) {
    settle(rt);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

pub(super) fn element(rt: &Runtime<AppState>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

pub(super) fn page(owner: &str, ids: &[&str]) -> GlobalQueryHistoryPage {
    GlobalQueryHistoryPage {
        total: ids.len() as u64,
        entries: ids
            .iter()
            .map(|id| GlobalQueryHistoryEntry {
                connection_id: owner.into(),
                record: QueryHistoryRecord {
                    id: (*id).into(),
                    executed_at: "2026-11-29T00:00:00Z".into(),
                    database: Some("main".into()),
                    sql: format!("SELECT '{id}';"),
                    success: true,
                    error_message: None,
                },
                schema: None,
                execution_time_ms: 7,
                rows_affected: Some(1),
            })
            .collect(),
    }
}

pub(super) fn deliver(
    rt: &mut Runtime<AppState>,
    probe: &Rc<RefCell<Probe>>,
    epoch: GlobalQueryHistoryEpoch,
    page: Result<GlobalQueryHistoryPage, String>,
) {
    probe
        .borrow_mut()
        .replies
        .push(AdapterDelivery::GlobalQueryHistoryRead {
            epoch,
            result: page,
        });
    settle(rt);
}

pub(super) fn assert_no_query(rt: &Runtime<AppState>) {
    assert!(rt.state.results.tabs.is_empty());
    assert!(rt.find("result-workspace").is_none());
}
