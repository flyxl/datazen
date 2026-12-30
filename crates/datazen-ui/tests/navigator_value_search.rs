//! The mounted navigator-to-search flow, with a controllable adapter so a late
//! answer and a reconnect to the same ID can be delivered deterministically.
use std::{
    cell::RefCell,
    rc::Rc,
    sync::mpsc::{self, Sender},
};

use datazen_ui::test_support::*;
use datazen_ui_api::native_navigator_objects::{
    Attachment, Operation, Pending, Reply, Request, ValueMatch,
};
use rune::{Ime, Key, KeyEvent, Mods};

const ENTRY: &str = "navigator-search-values";
const DIALOG: &str = "database-value-search-dialog";

type Search = (
    NativeStructureTarget,
    ValueMatch,
    String,
    Sender<Result<Reply, String>>,
);

struct SearchAdapter {
    scope: Rc<RefCell<Option<NativeValueSearchScope>>>,
    jobs: Rc<RefCell<Vec<Search>>>,
}

datazen_ui_api::default_desktop_ports!(SearchAdapter);

impl datazen_ui_api::ports::ConnectionPort for SearchAdapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(vec![ConnectionProfile {
            id: "profile-a".into(),
            name: "Local SQLite A".into(),
            engine: "sqlite".into(),
            host: None,
        }])
    }

    fn native_navigator_objects_attachment(&self) -> Option<Attachment> {
        let scope = self.scope.borrow();
        let scope = scope.as_ref()?;
        Some(Attachment {
            connection: scope.connection_id.clone(),
            generation: scope.session_generation,
            attachment_token: format!("fixture-{}", scope.session_generation),
            default_database: Some(scope.database.clone()),
            engine: "sqlite".into(),
            quote_char: '"',
            object_kinds: Vec::new(),
            object_databases: Vec::new(),
            relation_reads: true,
            batch_export: true,
            file_csv_import: false,
            database_counts: false,
            server_status: false,
            process_list: false,
            terminate_process: false,
            privileges: false,
            grant_options: Vec::new(),
            revoke_table_privilege: false,
            drop_privilege_role: false,
            document_reads: false,
            document_writes: false,
        })
    }

    fn begin_native_navigator_objects(&mut self, request: Request) -> Result<Pending, String> {
        assert_eq!(
            self.native_navigator_objects_attachment().as_ref(),
            Some(&request.attachment)
        );
        let Operation::SearchValues {
            target,
            mode,
            value,
            cell_types,
        } = request.operation
        else {
            panic!("expected a scoped table search")
        };
        assert!(cell_types.contains("text"));
        let (reply, pending) = mpsc::channel();
        self.jobs.borrow_mut().push((target, mode, value, reply));
        Ok(pending)
    }
}

impl datazen_ui_api::ports::TablePort for SearchAdapter {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl DesktopAdapter for SearchAdapter {}

fn press(rt: &mut Runtime<AppState>, key: &str) {
    // A scripted click must target the user's settled control: find() also
    // reports entering boxes, while the old input is still taking its
    // former width as the search button arrives on connection.
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    if key == ENTRY {
        assert!(rt.state.navigator_value_search_is_current());
        assert!(
            rt.find(DIALOG).is_some(),
            "the real toolbar click opens the dialog"
        );
    }
}

fn open_fixture(rt: &mut Runtime<AppState>, scope: &NativeValueSearchScope) {
    rt.state
        .deliver_host_job(AdapterDelivery::ConnectionOpened {
            generation: scope.session_generation,
            id: scope.connection_id.clone(),
            catalog: Ok(Catalog {
                databases: vec![DatabaseNode {
                    name: scope.database.clone(),
                    schemas: vec![SchemaNode {
                        name: scope.database.clone(),
                        tables: vec!["users".into()],
                        views: Vec::new(),
                    }],
                }],
            }),
        });
    rt.invalidate();
    rt.frame(0.0);
}

fn answer() -> Result<Reply, String> {
    Ok(Reply::ValueMatches {
        count: 1,
        columns: vec!["name".into()],
    })
}

#[test]
fn connected_search_uses_the_navigator_scope_and_rejects_closed_or_replaced_results() {
    let mut rt = runtime();
    let jobs = Rc::new(RefCell::new(Vec::new()));
    let host_scope = Rc::new(RefCell::new(None));
    rt.state.desktop = Box::new(SearchAdapter {
        scope: host_scope.clone(),
        jobs: jobs.clone(),
    });
    rt.frame(0.0);
    assert!(rt.find(ENTRY).is_none(), "no session, no action");

    let mut scope = NativeValueSearchScope {
        connection_id: "profile-a".into(),
        database: "main".into(),
        session_generation: rt.state.next_read_generation(),
    };
    *host_scope.borrow_mut() = Some(scope.clone());
    open_fixture(&mut rt, &scope);
    // A different database stored on a SQL tab must not become navigator scope.
    let tab = rt
        .state
        .open_query_tab("Second database")
        .expect("query tab");
    rt.state.query_database_targets.insert(
        tab,
        NativeQueryDatabase {
            connection_id: scope.connection_id.clone(),
            database: "other-db".into(),
        },
    );
    rt.invalidate();
    rt.frame(0.0);

    press(&mut rt, ENTRY);
    assert!(jobs.borrow().is_empty());
    press(&mut rt, "value-search-input");
    rt.ime(Ime::Commit("user-42".into()));
    rt.frame(0.0);
    press(&mut rt, "value-search-start");
    let first = jobs.borrow()[0].clone();
    assert_eq!(
        (&first.0.connection, &first.0.database, &first.0.schema),
        (&scope.connection_id, &scope.database, &scope.database)
    );
    assert_eq!(first.0.session, scope.session_generation);
    assert_eq!((first.1, &*first.2), (ValueMatch::Contains, "user-42"));

    // Closing via Escape leaves the SQL tab as it was and drops late results.
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert!(rt.find(DIALOG).is_none());
    assert_eq!(rt.state.tabs.selected().map(|tab| tab.id), Some(tab));
    assert!(
        first.3.send(answer()).is_err(),
        "a closed scan drops its pending receiver"
    );

    press(&mut rt, ENTRY);
    press(&mut rt, "value-search-input");
    rt.ime(Ime::Commit("user-43".into()));
    rt.frame(0.0);
    press(&mut rt, "value-search-start");
    let second = jobs.borrow()[1].3.clone();

    // A reconnect to the same profile must discard the old worker session.
    scope.session_generation = rt.state.next_read_generation();
    *host_scope.borrow_mut() = Some(scope.clone());
    open_fixture(&mut rt, &scope);
    assert!(!rt.state.navigator_value_search_is_current());
    assert!(second.send(answer()).is_err());

    press(&mut rt, ENTRY);
    press(&mut rt, "value-search-input");
    rt.ime(Ime::Commit("user-44".into()));
    rt.frame(0.0);
    press(&mut rt, "value-search-start");
    let third = jobs.borrow()[2].clone();
    assert_eq!(&*third.2, "user-44");
    assert_eq!(third.0.session, scope.session_generation);
    third.3.send(answer()).unwrap();
    assert!(datazen_ui::app_poll(
        &mut rt.state,
        1.0,
        &mut rune::Tx::default()
    ));
    rt.invalidate();
    rt.frame(0.1);
    assert!(rt.find("value-search-locate-main.users").is_some());
    press(&mut rt, "value-search-locate-main.users");
    assert!(rt.find(DIALOG).is_none());
    assert_eq!(
        rt.state.tabs.selected().map(|tab| tab.title.as_str()),
        Some("users")
    );

    rt.state.disconnect();
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.find(ENTRY).is_none(), "disconnect hides search again");
}
