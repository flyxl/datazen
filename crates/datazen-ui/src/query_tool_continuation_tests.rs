use super::*;
use datazen_ui_api::native_query_tool_metadata::ReadReply;
use std::sync::mpsc::{sync_channel, SyncSender};

struct Transport {
    generation: u32,
    reject_columns: bool,
    requests: Vec<ReadRequest>,
    replies: Vec<Option<SyncSender<ReadReply>>>,
}

impl Default for Transport {
    fn default() -> Self {
        Self {
            generation: 42,
            reject_columns: false,
            requests: Vec::new(),
            replies: Vec::new(),
        }
    }
}

struct MetadataAdapter(Rc<RefCell<Transport>>);

datazen_ui_api::default_desktop_ports!(MetadataAdapter, except QueryPort);

impl datazen_ui_api::ports::ConnectionPort for MetadataAdapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::TablePort for MetadataAdapter {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        panic!("query tool continuation must not read or execute a table");
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("query tool continuation must not write a table");
    }
}

impl datazen_ui_api::ports::QueryPort for MetadataAdapter {
    fn native_query_tool_target(&self) -> Option<NativeQueryToolTarget> {
        Some(NativeQueryToolTarget {
            live_generation: self.0.borrow().generation,
            current: NativeQueryDatabase {
                connection_id: "fixture".into(),
                database: "db".into(),
            },
            engine: "postgresql".into(),
            connection_read_only: true,
        })
    }

    fn native_query_database_context(&self) -> Option<QueryDatabaseContext> {
        Some(QueryDatabaseContext {
            current: self.native_query_tool_target().unwrap().current,
            choices: vec!["db".into()],
        })
    }

    fn begin_native_query_tool_read(&mut self, request: ReadRequest) -> Option<ReadReceiver> {
        let mut transport = self.0.borrow_mut();
        let reject = transport.reject_columns && matches!(&request.kind, ReadKind::Columns(_));
        transport.requests.push(request);
        if reject {
            transport.replies.push(None);
            return None;
        }
        let (sender, receiver) = sync_channel(1);
        transport.replies.push(Some(sender));
        Some(receiver)
    }
}

impl DesktopAdapter for MetadataAdapter {}

#[derive(Default)]
struct Witness {
    pulls: usize,
    replies: Vec<(u32, u64, ReadKind, Result<ReadData, ReadError>)>,
}

struct PullingProvider {
    witness: Rc<RefCell<Witness>>,
    next: Option<QualifiedRelation>,
    wrong_database: bool,
}

fn relation(name: &str) -> QualifiedRelation {
    QualifiedRelation {
        database: "db".into(),
        schema: Some("probe.alpha".into()),
        name: name.into(),
        kind: RelationKind::Table,
    }
}

impl NativeQueryTool for PullingProvider {
    fn entry_label(&self, _: &QueryToolScope, _: BuiltinLanguage) -> Option<String> {
        Some("Test metadata continuation".into())
    }
    fn open(&mut self, _: &QueryToolContext<'_>) -> Option<QueryToolRead> {
        self.next = None;
        Some(QueryToolRead {
            nonce: 1,
            kind: ReadKind::Catalog,
        })
    }
    fn metadata_finished(
        &mut self,
        context: &QueryToolContext<'_>,
        nonce: u64,
        kind: ReadKind,
        result: Result<ReadData, ReadError>,
    ) {
        if let (ReadKind::Catalog, Ok(ReadData::Catalog(rows))) = (&kind, &result) {
            self.next = rows.first().cloned();
            if self.wrong_database {
                if let Some(next) = self.next.as_mut() {
                    next.database = "foreign".into();
                }
            }
        }
        self.witness.borrow_mut().replies.push((
            context.scope.live_generation,
            nonce,
            kind,
            result,
        ));
    }
    fn next_metadata_read(&mut self, _: &QueryToolContext<'_>) -> Option<QueryToolRead> {
        self.witness.borrow_mut().pulls += 1;
        self.next.take().map(|relation| QueryToolRead {
            nonce: 2,
            kind: ReadKind::Columns(relation),
        })
    }
    fn render(
        &self,
        _: &QueryToolContext<'_>,
        _: Theme,
        _: bool,
        _: &BindQueryToolAction<'_>,
        _: &BindQueryToolField<'_>,
    ) -> El {
        rune::col()
    }
    fn action(&mut self, _: &QueryToolContext<'_>, _: QueryToolAction) -> QueryToolEffect {
        QueryToolEffect::None
    }
}

fn setup(
    wrong_database: bool,
    reject_columns: bool,
) -> (AppState, Rc<RefCell<Transport>>, Rc<RefCell<Witness>>) {
    let (mut state, _) = fixture(false);
    let transport = Rc::new(RefCell::new(Transport {
        reject_columns,
        ..Transport::default()
    }));
    let witness = Rc::new(RefCell::new(Witness::default()));
    state.desktop = Box::new(MetadataAdapter(transport.clone()));
    state.query.query_tool.provider = Some(Box::new(PullingProvider {
        witness: witness.clone(),
        next: None,
        wrong_database,
    }));
    (state, transport, witness)
}

fn open(state: &mut AppState) {
    let scope = state.query_tool_entry().unwrap().0;
    state.toggle_query_tool(&scope);
    assert!(state.query_tool_mounted());
}

fn answer(transport: &Rc<RefCell<Transport>>, index: usize, result: ReadData) -> bool {
    let mut t = transport.borrow_mut();
    let request = t.requests[index].clone();
    t.replies[index]
        .take()
        .unwrap()
        .send(ReadReply {
            request,
            result: Ok(result),
        })
        .is_ok()
}

#[test]
fn pulls_one_normal_read_only_after_current_receipt_and_never_when_idle() {
    let (mut state, transport, witness) = setup(false, false);
    open(&mut state);
    assert_eq!(transport.borrow().requests.len(), 1);
    assert!(!state.poll_query_tool_metadata(&mut rune::Tx::default()));
    assert_eq!(witness.borrow().pulls, 0);
    let selected = relation("literal.dot");
    assert!(answer(
        &transport,
        0,
        ReadData::Catalog(vec![selected.clone()])
    ));
    assert!(state.poll_query_tool_metadata(&mut rune::Tx::default()));
    {
        let transport = transport.borrow();
        let catalog = &transport.requests[0];
        let columns = &transport.requests[1];
        assert_eq!(transport.requests.len(), 2);
        assert_eq!(columns.kind, ReadKind::Columns(selected.clone()));
        assert_eq!(columns.nonce, 2);
        assert_eq!(columns.live_generation, catalog.live_generation);
        assert_eq!(columns.mount_epoch, catalog.mount_epoch);
        assert_eq!(columns.target, catalog.target);
    }
    assert_eq!(state.query.query_tool.pending_reads.len(), 1);
    assert_eq!(witness.borrow().pulls, 1);
    assert!(!state.poll_query_tool_metadata(&mut rune::Tx::default()));
    assert_eq!(witness.borrow().pulls, 1);

    assert!(answer(
        &transport,
        1,
        ReadData::Columns {
            relation: selected,
            columns: vec![Column {
                name: "id".into(),
                data_type: "integer".into(),
                nullable: false,
            }],
            primary_key: vec!["id".into()],
        }
    ));
    assert!(state.poll_query_tool_metadata(&mut rune::Tx::default()));
    assert_eq!(witness.borrow().pulls, 2);
    assert_eq!(witness.borrow().replies.len(), 2);
    assert!(state.query.query_tool.pending_reads.is_empty());
    assert!(!state.poll_query_tool_metadata(&mut rune::Tx::default()));
    assert_eq!(witness.borrow().pulls, 2);
    assert_eq!(state.query.active_editor.sql.doc(), "SELECT 7;");
}

#[test]
fn retired_generation_cannot_pull_for_successor_mount() {
    let (mut state, transport, witness) = setup(false, false);
    open(&mut state);
    let old = transport.borrow().requests[0].clone();
    transport.borrow_mut().generation = 43;
    assert!(state.poll_query_tool_metadata(&mut rune::Tx::default()));
    assert!(!state.query_tool_mounted());
    assert!(!answer(
        &transport,
        0,
        ReadData::Catalog(vec![relation("old")])
    ));
    assert!(witness.borrow().replies.is_empty());
    assert_eq!(witness.borrow().pulls, 0);

    open(&mut state);
    let current = transport.borrow().requests[1].clone();
    assert_eq!(current.live_generation, 43);
    assert_ne!(current.mount_epoch, old.mount_epoch);
    assert!(answer(
        &transport,
        1,
        ReadData::Catalog(vec![relation("current")])
    ));
    assert!(state.poll_query_tool_metadata(&mut rune::Tx::default()));
    let followup = transport.borrow().requests[2].clone();
    assert_eq!(followup.kind, ReadKind::Columns(relation("current")));
    assert_eq!(followup.live_generation, 43);
    assert_eq!(followup.mount_epoch, current.mount_epoch);
    assert_eq!(witness.borrow().pulls, 1);
    assert_eq!(witness.borrow().replies.len(), 1);
    assert_eq!(state.query.active_editor.sql.doc(), "SELECT 7;");
}

#[test]
fn immediate_unavailable_followup_does_not_recurse_or_schedule_idle_work() {
    let (mut state, transport, witness) = setup(false, true);
    open(&mut state);
    assert!(answer(
        &transport,
        0,
        ReadData::Catalog(vec![relation("inventory")])
    ));
    assert!(state.poll_query_tool_metadata(&mut rune::Tx::default()));
    assert_eq!(transport.borrow().requests.len(), 2);
    assert_eq!(witness.borrow().replies[1].3, Err(ReadError::Unavailable));
    assert_eq!(witness.borrow().pulls, 1);
    assert!(state.query.query_tool.pending_reads.is_empty());
    assert!(!state.poll_query_tool_metadata(&mut rune::Tx::default()));
    assert_eq!(witness.borrow().pulls, 1);
    assert_eq!(state.query.active_editor.sql.doc(), "SELECT 7;");
}

#[test]
fn wrong_database_followup_never_reaches_adapter_and_does_not_recurse() {
    let (mut state, transport, witness) = setup(true, false);
    open(&mut state);
    assert!(answer(
        &transport,
        0,
        ReadData::Catalog(vec![relation("inventory")])
    ));
    assert!(state.poll_query_tool_metadata(&mut rune::Tx::default()));
    assert_eq!(transport.borrow().requests.len(), 1);
    assert_eq!(
        witness.borrow().replies[1].3,
        Err(ReadError::UnknownRelation)
    );
    assert_eq!(witness.borrow().pulls, 1);
    assert!(state.query.query_tool.pending_reads.is_empty());
    assert!(!state.poll_query_tool_metadata(&mut rune::Tx::default()));
    assert_eq!(witness.borrow().pulls, 1);
    assert_eq!(state.query.active_editor.sql.doc(), "SELECT 7;");
}

#[test]
fn existing_pending_limit_applies_without_pull_on_immediate_busy() {
    let (mut state, transport, witness) = setup(false, false);
    open(&mut state);
    let mount = state.current_mount().unwrap().clone();
    for i in 0..15 {
        state.request_query_tool_metadata(
            &mount,
            QueryToolRead {
                nonce: 10 + i,
                kind: ReadKind::Columns(relation(&format!("table-{i}"))),
            },
        );
    }
    assert_eq!(transport.borrow().requests.len(), 16);
    state.request_query_tool_metadata(
        &mount,
        QueryToolRead {
            nonce: 100,
            kind: ReadKind::Columns(relation("over-limit")),
        },
    );
    assert_eq!(transport.borrow().requests.len(), 16);
    assert_eq!(witness.borrow().replies[0].3, Err(ReadError::Busy));
    assert_eq!(witness.borrow().pulls, 0);
    assert_eq!(state.query.query_tool.pending_reads.len(), 16);
}

#[test]
fn provider_implementing_only_previous_trait_has_no_continuation() {
    let (mut state, _) = fixture(true);
    let scope = state.query_tool_entry().unwrap().0;
    let mut provider = state.query.query_tool.provider.take().unwrap();
    assert!(provider
        .next_metadata_read(&state.query_tool_context(&scope))
        .is_none());
    state.query.query_tool.provider = Some(provider);
    assert_eq!(state.query.active_editor.sql.doc(), "SELECT 7;");
}
