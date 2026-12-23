use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::mpsc::{self, Sender};

use datazen_ui_api::{
    ColumnFilter, ColumnSort, ConnectionProfile, DatabaseNode, DesktopAdapter, SchemaNode,
    TablePage,
};

use super::*;

struct Worker {
    attachment: Attachment,
    pending: VecDeque<(Request, Sender<Result<Reply, String>>)>,
}

struct Adapter(Rc<RefCell<Worker>>);

impl DesktopAdapter for Adapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }

    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err("unused by trigger browsing".into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err("unused by trigger browsing".into())
    }

    fn native_navigator_objects_attachment(&self) -> Option<Attachment> {
        Some(self.0.borrow().attachment.clone())
    }

    fn begin_native_navigator_objects(&mut self, request: Request) -> Result<Pending, String> {
        let (sender, receiver) = mpsc::channel();
        self.0.borrow_mut().pending.push_back((request, sender));
        Ok(receiver)
    }
}

fn fixture() -> (AppState, Rc<RefCell<Worker>>, SchemaObject) {
    let attachment = Attachment {
        connection: "local".into(),
        generation: 7,
        attachment_token: "current-pool".into(),
        engine: "sqlite".into(),
        default_database: Some("main".into()),
        object_kinds: vec![SchemaKind::Trigger],
        object_databases: vec!["main".into()],
        database_counts: false,
        relation_reads: true,
        quote_char: '"',
        batch_export: true,
        sqlite_csv_import: false,
        server_status: false,
        process_list: false,
        terminate_process: false,
        privileges: false,
        grant_options: Vec::new(),
        revoke_table_privilege: false,
        drop_privilege_role: false,
        document_reads: false,
        document_writes: false,
    };
    let worker = Rc::new(RefCell::new(Worker {
        attachment,
        pending: VecDeque::new(),
    }));
    let mut state = AppState::default();
    state.desktop = Box::new(Adapter(worker.clone()));
    state.desktop_connection = Some("local".into());
    state.navigator_value_search_session_generation = Some(7);
    state.active = Section::Workspace;
    let catalog = Catalog {
        databases: vec![DatabaseNode {
            name: "main".into(),
            schemas: vec![SchemaNode {
                name: "main".into(),
                tables: vec!["customers".into()],
                views: Vec::new(),
            }],
        }],
    };
    state.desktop_catalog = Some(catalog.clone());
    attach(&mut state, &catalog);
    let trigger = SchemaObject {
        kind: SchemaKind::Trigger,
        signature: None,
        name: "customers_audit".into(),
        schema: None,
        target_schema: None,
        target_name: Some("customers".into()),
    };
    (state, worker, trigger)
}

#[test]
fn trigger_snapshot_keeps_the_branch_closed_and_definition_targets_the_catalog() {
    let (mut state, worker, trigger) = fixture();
    let (list, sender) = worker.borrow_mut().pending.pop_front().unwrap();
    assert!(
        matches!(list.operation, Operation::List { database, kind: SchemaKind::Trigger } if database == "main")
    );
    sender
        .send(Ok(Reply::Objects(vec![trigger.clone()])))
        .unwrap();
    assert!(poll(&mut state));

    let key = "local::main::main::trigger";
    let mut params = BuildFlatRowsParams::default();
    let catalog = state.desktop_catalog.clone().unwrap();
    assert_eq!(
        populate(&state, "local", &catalog, &mut params),
        ["trigger"]
    );
    assert_eq!(params.db_objects_map[key][0].name, "customers_audit");
    assert!(!params.expanded_cats.contains(key));
    toggle(&mut state, key, "main", SchemaKind::Trigger);
    populate(&state, "local", &catalog, &mut params);
    assert!(params.expanded_cats.contains(key));

    let attachment = worker.borrow().attachment.clone();
    let target = ObjectTarget {
        database: "main".into(),
        object: trigger,
    };
    open(&mut state, &attachment, target.clone());
    let id = state.tabs.selected().unwrap().id;
    let (request, sender) = worker.borrow_mut().pending.pop_front().unwrap();
    assert_eq!(request.attachment, attachment);
    assert!(matches!(request.operation, Operation::Definition(sent) if sent == target));
    sender
        .send(Ok(Reply::Definition(
            "CREATE TRIGGER customers_audit".into(),
        )))
        .unwrap();
    assert!(poll(&mut state));
    assert_eq!(
        state.navigator_objects.tabs[&id].vm.state.ddl,
        "CREATE TRIGGER customers_audit"
    );
    open(&mut state, &attachment, target);
    assert_eq!(state.tabs.selected().unwrap().id, id);
    assert!(worker.borrow().pending.is_empty());
}

#[test]
fn completed_work_and_rendered_rows_cannot_cross_attachment_boundaries() {
    let (mut state, worker, trigger) = fixture();
    let attachment = worker.borrow().attachment.clone();
    let (_, sender) = worker.borrow_mut().pending.pop_front().unwrap();
    sender
        .send(Ok(Reply::Objects(vec![trigger.clone()])))
        .unwrap();
    worker.borrow_mut().attachment.attachment_token = "replacement-pool".into();
    assert!(poll(&mut state));
    assert!(state.navigator_objects.objects.is_empty());
    open(
        &mut state,
        &attachment,
        ObjectTarget {
            database: "main".into(),
            object: trigger,
        },
    );
    assert!(state.tabs.selected().is_none());
    assert!(worker.borrow().pending.is_empty());
}
