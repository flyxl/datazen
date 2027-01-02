use super::*;
use crate::types::Section;
use datazen_ui_api::{
    native_navigator_objects::{Reply, Request},
    ConnectionProfile,
};
use std::{cell::RefCell, sync::mpsc};

#[derive(Default)]
struct Probe {
    requests: Vec<Request>,
    pending: Vec<mpsc::Sender<Result<Reply, String>>>,
}
struct Adapter(Rc<RefCell<Probe>>);
datazen_ui_api::default_desktop_ports!(Adapter);
impl datazen_ui_api::ports::ConnectionPort for Adapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
    fn begin_native_navigator_objects(&mut self, request: Request) -> Result<Pending, String> {
        let (send, receive) = mpsc::channel();
        let mut probe = self.0.borrow_mut();
        probe.requests.push(request);
        probe.pending.push(send);
        Ok(receive)
    }
}
impl datazen_ui_api::ports::TablePort for Adapter {}
impl datazen_ui_api::DesktopAdapter for Adapter {}

fn attachment() -> Attachment {
    Attachment {
        connection: "fixture".into(),
        generation: 7,
        attachment_token: "opaque-fixture".into(),
        engine: "postgresql".into(),
        quote_char: '"',
        default_database: Some("app".into()),
        object_kinds: vec![SchemaKind::Function, SchemaKind::Trigger],
        object_databases: vec!["app".into(), "other".into()],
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
fn object(signature: &str) -> SchemaObject {
    SchemaObject {
        kind: SchemaKind::Function,
        name: "lookup".into(),
        schema: Some("public".into()),
        signature: Some(signature.into()),
        target_schema: None,
        target_name: None,
    }
}
fn fixture() -> (AppState, Rc<RefCell<Probe>>, Rc<Owner>, u32) {
    let mut state = AppState::default();
    state.active = Section::Workspace;
    state.connection.desktop_connection = Some("fixture".into());
    state.connection.navigator_value_search_session_generation = Some(7);
    state.connection.navigator_objects.attachment = Some(attachment());
    let tab = state
        .tabs
        .open(TabKind::Object, "Objects")
        .expect("open object tab");
    assert!(state.tabs.select(tab));
    let owner = Rc::new(Owner {
        attachment: attachment(),
        database: "app".into(),
    });
    let mut vm = ObjectBrowserVm::new(
        SchemaKind::Function,
        vec![SchemaKind::Function, SchemaKind::Trigger],
    );
    vm.apply_load(Ok(vec![object("integer"), object("text")]));
    state.connection.navigator_objects.browser = Some(Browser {
        tab,
        owner: Rc::clone(&owner),
        vm,
        list: None,
        definition: None,
        definition_ready: false,
    });
    let probe = Rc::new(RefCell::new(Probe::default()));
    state.desktop = Box::new(Adapter(Rc::clone(&probe)));
    assert!(owns(&state, tab, &owner));
    (state, probe, owner, tab)
}

#[test]
fn actual_row_dispatch_keeps_the_exact_snapshot_and_current_membership() {
    let (mut state, probe, owner, tab) = fixture();
    let old = Rc::clone(&state.connection.navigator_objects.browser.as_ref().unwrap().vm.objects);
    let open = || ObjectBrowserAction::OpenObject {
        objects: Rc::clone(&old),
        position: 1,
    };
    state
        .connection.navigator_objects
        .browser
        .as_mut()
        .unwrap()
        .vm
        .apply_load(Ok(vec![object("different")]));
    dispatch(&mut state, tab, &owner, open());
    assert!(
        probe.borrow().requests.is_empty(),
        "the old position cannot redirect to a different live row"
    );
    state
        .connection.navigator_objects
        .browser
        .as_mut()
        .unwrap()
        .vm
        .apply_load(Ok(vec![object("text"), object("different")]));
    dispatch(&mut state, tab, &owner, open());
    let p = probe.borrow();
    assert_eq!(p.requests.len(), 1);
    assert_eq!(p.requests[0].attachment, owner.attachment);
    match &p.requests[0].operation {
        Operation::Definition(target) => {
            assert_eq!(target.database, "app");
            assert_eq!(target.object, object("text"));
        }
        _ => panic!("only the exact typed definition may load"),
    }
    assert_eq!(
        state
            .connection.navigator_objects
            .browser
            .as_ref()
            .unwrap()
            .vm
            .selected
            .as_ref(),
        Some(&object("text"))
    );
    assert!(
        !state
            .connection.navigator_objects
            .browser
            .as_ref()
            .unwrap()
            .definition_ready
    );
}

#[test]
fn actual_browser_rejects_stale_owner_generation_tab_and_unsupported_kind() {
    let (mut state, probe, owner, tab) = fixture();
    let stale = Rc::new(Owner {
        attachment: owner.attachment.clone(),
        database: owner.database.clone(),
    });
    dispatch(
        &mut state,
        tab,
        &stale,
        ObjectBrowserAction::Load(SchemaKind::Function),
    );
    state.connection.navigator_value_search_session_generation = Some(8);
    dispatch(
        &mut state,
        tab,
        &owner,
        ObjectBrowserAction::Load(SchemaKind::Function),
    );
    state.connection.navigator_value_search_session_generation = Some(7);
    let other = state.tabs.open(TabKind::Object, "Other").unwrap();
    assert!(state.tabs.select(other));
    dispatch(
        &mut state,
        tab,
        &owner,
        ObjectBrowserAction::Load(SchemaKind::Function),
    );
    assert!(state.tabs.select(tab));
    dispatch(
        &mut state,
        tab,
        &owner,
        ObjectBrowserAction::Load(SchemaKind::Procedure),
    );
    assert!(
        probe.borrow().requests.is_empty(),
        "no unauthorized metadata request"
    );
    dispatch(
        &mut state,
        tab,
        &owner,
        ObjectBrowserAction::Load(SchemaKind::Trigger),
    );
    let p = probe.borrow();
    assert_eq!(p.requests.len(), 1);
    match &p.requests[0].operation {
        Operation::List { database, kind } => {
            assert_eq!(database, "app");
            assert_eq!(*kind, SchemaKind::Trigger);
        }
        _ => panic!("expected exact supported kind with its owned database"),
    }
    let browser = state.connection.navigator_objects.browser.as_ref().unwrap();
    assert!(browser.vm.loading);
    assert!(browser.vm.selected.is_none());
    assert!(browser.vm.ddl.is_empty());
}

#[test]
fn actual_worker_lists_move_typed_values_and_reject_unexpected_kinds() {
    let (mut state, _probe, _owner, _tab) = fixture();
    let browser = state.connection.navigator_objects.browser.as_mut().unwrap();
    let rows = vec![object("integer"), object("text")];
    let allocation = rows.as_ptr();
    let (send, receive) = mpsc::channel();
    assert!(send.send(Ok(Reply::Objects(rows))).is_ok());
    browser.list = Some(receive);
    assert!(poll(browser));
    assert_eq!(browser.vm.objects.as_ptr(), allocation);
    assert_eq!(browser.vm.objects[1], object("text"));
    assert!(!browser.vm.loading);
    let mut wrong = object("integer");
    wrong.kind = SchemaKind::Trigger;
    let (send, receive) = mpsc::channel();
    assert!(send.send(Ok(Reply::Objects(vec![wrong]))).is_ok());
    browser.list = Some(receive);
    assert!(poll(browser));
    assert!(browser.vm.objects.is_empty());
    assert_eq!(browser.vm.error, super::super::WORKER_STOPPED);
    assert!(!browser.definition_ready);
}
