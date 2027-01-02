use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::mpsc::{self, Sender};

use datazen_ui_api::{
    ColumnFilter, ColumnSort, ConnectionProfile, DatabaseNode, DesktopAdapter, NativeQueryDatabase,
    NativeQueryToolTarget, SchemaNode, TablePage,
};

use super::*;

struct Worker {
    attachment: Attachment,
    drops: Vec<(String, Sender<Result<(), String>>)>,
    pending: VecDeque<(Request, Sender<Result<Reply, String>>)>,
}

struct Adapter(Rc<RefCell<Worker>>);

datazen_ui_api::default_desktop_ports!(Adapter, except QueryPort, SchemaPort);

impl datazen_ui_api::ports::ConnectionPort for Adapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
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

impl datazen_ui_api::ports::QueryPort for Adapter {
    fn native_query_tool_target(&self) -> Option<NativeQueryToolTarget> {
        let worker = self.0.borrow();
        let a = &worker.attachment;
        Some(NativeQueryToolTarget {
            live_generation: a.generation,
            current: NativeQueryDatabase {
                connection_id: a.connection.clone(),
                database: a.default_database.clone()?,
            },
            engine: a.engine.clone(),
            connection_read_only: false,
        })
    }
}

impl datazen_ui_api::ports::SchemaPort for Adapter {
    fn supports_native_drop_database(&self, _: &NativeQueryToolTarget, db: &str) -> bool {
        db == "main"
    }

    fn submit_native_drop_database(
        &mut self,
        _: NativeQueryToolTarget,
        database: String,
    ) -> Result<mpsc::Receiver<Result<(), String>>, String> {
        let (sender, receiver) = mpsc::channel();
        self.0.borrow_mut().drops.push((database, sender));
        Ok(receiver)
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
        Err("unused by trigger browsing".into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err("unused by trigger browsing".into())
    }
}

impl DesktopAdapter for Adapter {}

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
    };
    let worker = Rc::new(RefCell::new(Worker {
        attachment,
        pending: VecDeque::new(),
        drops: Vec::new(),
    }));
    let mut state = AppState::default();
    state.desktop = Box::new(Adapter(worker.clone()));
    state.connection.desktop_connection = Some("local".into());
    state.connection.navigator_value_search_session_generation = Some(7);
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
    state.connection.desktop_catalog = Some(catalog.clone());
    attach(&mut state);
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
    let catalog = state.connection.desktop_catalog.clone().unwrap();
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
        state.connection.navigator_objects.tabs[&id].definition.ddl.as_str(),
        "CREATE TRIGGER customers_audit"
    );
    open(&mut state, &attachment, target);
    assert_eq!(state.tabs.selected().unwrap().id, id);
    assert!(worker.borrow().pending.is_empty());
}

#[test]
fn the_actual_object_tab_mounts_the_owned_definition_and_refreshes_its_target() {
    use rune::{Env, Runtime};
    let (mut state, worker, trigger) = fixture();
    let (_, sender) = worker.borrow_mut().pending.pop_front().unwrap();
    assert!(sender
        .send(Ok(Reply::Objects(vec![trigger.clone()])))
        .is_ok());
    assert!(poll(&mut state));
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
    let sql = String::from("CREATE TRIGGER exact_owned_definition");
    let ptr = sql.as_ptr();
    assert!(sender.send(Ok(Reply::Definition(sql))).is_ok());
    assert!(poll(&mut state));
    assert_eq!(
        state.connection.navigator_objects.tabs[&id].definition.ddl.as_ptr(),
        ptr
    );
    let mut rt = Runtime::new(state, crate::view, (1280.0, 800.0), Env::new(false, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    assert!(rt.find("db-object-host").is_some());
    assert!(rt.find("db-object-ddl-copy").is_some());
    assert!(rt
        .elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some("db-object-execute") && !e.focusable));
    let (x, y) = rt.find("db-object-refresh").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    let (request, sender) = worker.borrow_mut().pending.pop_front().unwrap();
    assert_eq!(request.attachment, attachment);
    assert!(matches!(request.operation, Operation::Definition(sent) if sent == target));
    assert!(sender
        .send(Ok(Reply::Definition("-- refreshed exact target".into())))
        .is_ok());
    rt.update(|state, _| {
        assert!(poll(state));
    });
    rt.frame(0.0);
    rt.settle_all();
    assert!(rt.elements().iter().any(|e| !e.exiting
        && e.key.as_deref() == Some("db-object-ddl-ddl")
        && e.text.as_deref() == Some("-- refreshed exact target")));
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
    assert!(state.connection.navigator_objects.objects.is_empty());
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

#[test]
fn drop_dialog_rechecks_the_session_and_waits_for_its_own_reply() {
    use crate::{navigator_commands::Action, views::navigator_object_structure::confirmation};
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    let (state, worker, _) = fixture();
    let mut rt = Runtime::new(state, crate::view, (1280.0, 800.0), Env::new(false, 1.0));
    let open = |rt: &mut Runtime<AppState>| {
        rt.update(|state, tx| {
            let target = state.desktop.native_query_tool_target().unwrap();
            confirmation::open(
                state,
                Action::DropDatabase(target, "main".into()),
                "current-pool".into(),
                "menu".into(),
                tx,
            );
        });
        rt.frame(0.0);
        rt.settle_all();
    };
    let press = |rt: &mut Runtime<AppState>, key: &str| {
        assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some(key)));
        rt.update(|_, tx| tx.focus(key, true));
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        rt.frame(0.0);
    };
    open(&mut rt);
    let first = confirmation::active(&rt.state).unwrap().id;
    press(&mut rt, "confirm-dialog-cancel");
    assert!(rt.state.connection.navigator_commands.pending.is_empty());
    assert!(worker.borrow().drops.is_empty());

    open(&mut rt);
    let second = confirmation::active(&rt.state).unwrap().id;
    assert_ne!(first, second);
    open(&mut rt);
    assert_eq!(confirmation::active(&rt.state).unwrap().id, second);
    worker.borrow_mut().attachment.generation += 1;
    assert!(confirmation::active(&rt.state).is_none());
    rt.update(|s, tx| assert!(confirmation::poll(s, tx)));
    assert!(worker.borrow().drops.is_empty());

    worker.borrow_mut().attachment.generation -= 1;
    open(&mut rt);
    press(&mut rt, "confirm-dialog-ok");
    assert_eq!(worker.borrow().drops.len(), 1);
    assert_eq!(worker.borrow().drops[0].0, "main");
    open(&mut rt);
    assert!(confirmation::active(&rt.state).is_none());
    rt.update(|s, tx| assert!(!confirmation::poll(s, tx)));
    worker.borrow_mut().drops.clear();
    rt.update(|s, tx| assert!(confirmation::poll(s, tx)));
    assert!(rt.state.connection.navigator_commands.pending.is_empty());
    assert_eq!(
        rt.state.connection.desktop_catalog.as_ref().unwrap().databases.len(),
        1
    );
}
