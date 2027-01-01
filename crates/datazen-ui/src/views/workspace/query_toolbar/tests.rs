use super::*;
use datazen_ui_api::{
    AdapterDelivery, AdapterJob, Catalog, ColumnFilter, ColumnSort, ConnectionProfile,
    DatabaseNode, NativeQueryDatabase, QueryDatabaseContext, SchemaNode, TablePage,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

struct Probe {
    picker_reads: Rc<Cell<usize>>,
    requests: Rc<RefCell<Vec<(u64, String)>>>,
}

datazen_ui_api::default_desktop_ports!(Probe, except QueryPort);

impl datazen_ui_api::ports::ConnectionPort for Probe {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::QueryPort for Probe {
    fn native_query_database_context(&self) -> Option<QueryDatabaseContext> {
        self.picker_reads.set(self.picker_reads.get() + 1);
        Some(QueryDatabaseContext {
            current: NativeQueryDatabase {
                connection_id: "fixture".into(),
                database: "app".into(),
            },
            choices: vec!["app".into(), "other".into()],
        })
    }
}

impl datazen_ui_api::ports::TablePort for Probe {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        panic!("a toolbar paint or completion refresh must not read a table page")
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("a toolbar paint or completion refresh must not write")
    }
}

impl datazen_ui_api::DesktopAdapter for Probe {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        let AdapterJob::RefreshQueryCompletion {
            serial,
            connection_id,
        } = job
        else {
            panic!("completion refresh requested an unrelated operation")
        };
        self.requests.borrow_mut().push((serial, connection_id));
        true
    }
}

fn catalog() -> Catalog {
    Catalog {
        databases: ["app", "other"]
            .into_iter()
            .map(|name| DatabaseNode {
                name: name.into(),
                schemas: vec![SchemaNode {
                    name: "public".into(),
                    tables: vec!["present".into()],
                    views: Vec::new(),
                }],
            })
            .collect(),
    }
}

#[test]
fn actual_toolbar_reads_picker_once_and_refresh_keeps_its_existing_request_owner() {
    let reads = Rc::new(Cell::new(0));
    let requests = Rc::new(RefCell::new(Vec::new()));
    let mut state = AppState::default();
    state.desktop_connection = Some("fixture".into());
    state.desktop_catalog = Some(catalog());
    let tab = state.open_query_tab("Fixture").unwrap();
    state.sql = crate::sql_editor::SqlEditor::from_doc("SELECT * FROM present");
    state.desktop = Box::new(Probe {
        picker_reads: reads.clone(),
        requests: requests.clone(),
    });

    // One real toolbar tree build: the actual database picker needs its
    // choices, not the sibling completion-refresh button. Previously the
    // sibling asked this port again and discarded the selected database.
    let _toolbar = view(&state, tok::theme(false), false, &mut Vec::new());
    assert_eq!(
        reads.get(),
        1,
        "only the real picker reads its catalog choices"
    );
    assert!(
        requests.borrow().is_empty(),
        "paint must never request refresh"
    );

    state.request_query_completion_refresh();
    state.request_query_completion_refresh();
    assert_eq!(
        reads.get(),
        1,
        "starting a refresh does not reread picker metadata"
    );
    assert_eq!(requests.borrow().as_slice(), &[(1, "fixture".to_owned())]);
    assert!(state.query_completion_refresh.busy);
    state.deliver_host_job(AdapterDelivery::QueryCompletionRefreshed {
        serial: 1,
        connection_id: "stale".into(),
        result: Err("must not replace current owner".into()),
    });
    assert!(state.query_completion_refresh.busy);
    assert!(state.query_completion_refresh.error.is_empty());
    state.deliver_host_job(AdapterDelivery::QueryCompletionRefreshed {
        serial: 1,
        connection_id: "fixture".into(),
        result: Err("actual refresh failure".into()),
    });
    assert!(!state.query_completion_refresh.busy);
    assert_eq!(
        state.query_completion_refresh.title(),
        "actual refresh failure"
    );
    assert!(state.results.notice.is_none());
    state.request_query_completion_refresh();
    assert_eq!(requests.borrow().len(), 2);
    let mut refreshed = catalog();
    refreshed.databases[0].schemas[0]
        .tables
        .push("created_outside".into());
    state.deliver_host_job(AdapterDelivery::QueryCompletionRefreshed {
        serial: 2,
        connection_id: "fixture".into(),
        result: Ok(refreshed),
    });
    assert_eq!(
        state.results.notice.as_deref(),
        Some(t("query.refreshCompletionDone"))
    );
    assert!(!state.query_completion_refresh.busy);
    assert_eq!(state.tabs.selected().map(|selected| selected.id), Some(tab));
    assert_eq!(state.sql.doc(), "SELECT * FROM present");
    assert!(state.results.tabs.is_empty());
    assert_eq!(
        state.desktop_catalog.as_ref().unwrap().databases[0].schemas[0].tables,
        ["present", "created_outside"]
    );
}
