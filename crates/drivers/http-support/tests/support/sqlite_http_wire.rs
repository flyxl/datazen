//! The actual driver and ResourceProvider send HTTP to isolated synthetic endpoints.
//! The servers do not implement SQLite, rqlite, or libSQL and execute no statements.
use datazen_driver_api::{
    capabilities::SessionContinuity,
    namespace::NamespaceTarget,
    resource::{
        AcquireResourceRequest, Baseline, BudgetPermit, BudgetPort, CommandCall,
        DescribeResourceRequest, IdentityScope, ResourceError, ResourcePurpose, ResourceScope,
        ResultChunk, ResultSink,
    },
    session::CloseDisposition,
    ColumnInfo, ColumnSchema, ConnectionConfig, DataSupport, DriverError, QueryExecutionId,
    QueryStreamCallback, QueryStreamEvent, SqlLiteralDialect, TableType, Value,
};
use serde_json::{json, Value as Json};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Notify,
    task::JoinHandle,
};

const QUERY: &str = "SELECT n,payload,maybe FROM fixture ORDER BY n";
const BLOCKED_QUERY: &str = "SELECT n,payload,maybe FROM fixture ORDER BY n /* held wire */";
const QUERY_LIMIT: &str = "SELECT n,payload,maybe FROM fixture ORDER BY n LIMIT 3";
const LIST_QUALIFIED: &str = "SELECT name FROM \"a\"\"x\".sqlite_master WHERE type IN ('table','view') AND name NOT LIKE 'sqlite_%' ORDER BY name";
const LIST_MAIN: &str = "SELECT name FROM \"main\".sqlite_master WHERE type IN ('table','view') AND name NOT LIKE 'sqlite_%' ORDER BY name";
const SCHEMA: &str = "PRAGMA \"a\"\"x\".table_info('it''s')";
const EXECUTE: &str = "INSERT INTO fixture(n,payload) VALUES (900,'wire-only')";
const BAD_JSON: &str = "SELECT 'bad-json'";
const BAD_STATUS: &str = "SELECT 'bad-status'";
const EXPLAIN: &str = "EXPLAIN QUERY PLAN SELECT 1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    Rqlite,
    Turso,
}

impl Protocol {
    pub fn id(self) -> &'static str {
        match self {
            Self::Rqlite => "rqlite",
            Self::Turso => "turso",
        }
    }

    fn path(self, execute: bool) -> &'static str {
        match (self, execute) {
            (Self::Rqlite, false) => "/db/query?level=strong",
            (Self::Rqlite, true) => "/db/execute?level=strong",
            (Self::Turso, _) => "/v2/pipeline",
        }
    }

    fn payload(self, sql: &str) -> Json {
        match self {
            Self::Rqlite => json!({"q":sql}),
            Self::Turso => json!({"requests":[{"type":"execute","stmt":{"sql":sql}}]}),
        }
    }

    fn result(self, columns: &[(&str, &str)], rows: Json) -> Json {
        match self {
            Self::Rqlite => json!({"results":[{
                "columns": columns.iter().map(|(name,_)| *name).collect::<Vec<_>>(),
                "types": columns.iter().map(|(_,ty)| *ty).collect::<Vec<_>>(),
                "values":rows
            }]}),
            Self::Turso => json!({"results":[{"response":{"result":{
                "cols":columns.iter().map(|(name,ty)| json!({"name":name,"decltype":ty})).collect::<Vec<_>>(),
                "rows":rows
            }}}]}),
        }
    }

    fn affected(self) -> Json {
        match self {
            Self::Rqlite => json!({"results":[{"rows_affected":1}]}),
            Self::Turso => json!({"results":[{"response":{"result":{"rows_written":1}}}]}),
        }
    }

    fn json_error_prefix(self) -> &'static str {
        match self {
            Self::Rqlite => "RQLite JSON parse failed:",
            Self::Turso => "Turso JSON parse failed:",
        }
    }

    fn status_error(self) -> String {
        let context = match self {
            Self::Rqlite => "RQLite query failed",
            Self::Turso => "Turso query failed",
        };
        format!("{context}: HTTP 503 {}", "é".repeat(300))
    }
}

#[derive(Clone, Copy)]
struct Peer {
    name: &'static str,
    number: i64,
    auth: &'static str,
}
const LEFT: Peer = Peer {
    name: "fixture-left",
    number: 10,
    auth: "Basic Zml4dHVyZS1sZWZ0OndpcmUtb25seQ==",
};
const RIGHT: Peer = Peer {
    name: "fixture-right",
    number: 20,
    auth: "Basic Zml4dHVyZS1yaWdodDp3aXJlLW9ubHk=",
};

fn row_json(peer: Peer) -> Json {
    json!([
        [peer.number,peer.name,null],
        [peer.number+1,"",1.25],
        [peer.number+2,"third",true],
        [peer.number+3,"fourth",{"type":"integer","value":"9007199254740993"}]
    ])
}

fn columns() -> Vec<ColumnInfo> {
    [("n", "integer"), ("payload", "text"), ("maybe", "blob")]
        .into_iter()
        .map(|(name, ty)| ColumnInfo {
            name: name.into(),
            data_type: ty.into(),
            nullable: true,
        })
        .collect()
}

fn rows(peer: Peer) -> Vec<Vec<Option<Value>>> {
    use Value::*;
    vec![
        vec![
            Some(Integer(peer.number)),
            Some(String(peer.name.into())),
            Some(Null),
        ],
        vec![
            Some(Integer(peer.number + 1)),
            Some(String("".into())),
            Some(Float(1.25)),
        ],
        vec![
            Some(Integer(peer.number + 2)),
            Some(String("third".into())),
            Some(Bool(true)),
        ],
        vec![
            Some(Integer(peer.number + 3)),
            Some(String("fourth".into())),
            Some(Json(json!({"type":"integer","value":"9007199254740993"}))),
        ],
    ]
}

#[derive(Debug, PartialEq, Eq)]
struct Request {
    method: String,
    target: String,
    auth: String,
    body: Json,
}

async fn read_request(socket: &mut TcpStream) -> Request {
    let mut buf = Vec::new();
    let end = loop {
        if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        let mut chunk = [0u8; 1024];
        let n = socket.read(&mut chunk).await.unwrap();
        assert!(
            n > 0 && buf.len() + n < 64 * 1024,
            "bounded local request header"
        );
        buf.extend_from_slice(&chunk[..n]);
    };
    let header = std::str::from_utf8(&buf[..end]).unwrap();
    let mut lines = header.lines();
    let mut first = lines.next().unwrap().split_whitespace();
    let method = first.next().unwrap().to_owned();
    let target = first.next().unwrap().to_owned();
    assert_eq!(first.next(), Some("HTTP/1.1"));
    let mut length = None;
    let mut auth = None;
    for line in lines {
        if let Some((key, value)) = line.split_once(':') {
            if key.eq_ignore_ascii_case("content-length") {
                length = Some(value.trim().parse::<usize>().unwrap());
            }
            if key.eq_ignore_ascii_case("authorization") {
                auth = Some(value.trim().to_owned());
            }
        }
    }
    let length = length.expect("JSON POST has a length");
    assert!(length < 64 * 1024);
    let start = end + 4;
    while buf.len() < start + length {
        let mut chunk = [0u8; 1024];
        let n = socket.read(&mut chunk).await.unwrap();
        assert!(n > 0, "complete request body");
        buf.extend_from_slice(&chunk[..n]);
    }
    Request {
        method,
        target,
        auth: auth.expect("synthetic fixture Basic header"),
        body: serde_json::from_slice(&buf[start..start + length]).unwrap(),
    }
}

fn expected(protocol: Protocol, peer: Peer, sql: &str, execute: bool) -> Request {
    Request {
        method: "POST".into(),
        target: protocol.path(execute).into(),
        auth: peer.auth.into(),
        body: protocol.payload(sql),
    }
}

fn response(protocol: Protocol, peer: Peer, request: &Request) -> (u16, String) {
    let sql = match protocol {
        Protocol::Rqlite => request.body["q"].as_str(),
        Protocol::Turso => request.body["requests"][0]["stmt"]["sql"].as_str(),
    }
    .expect("actual SQL in exact synthetic wire envelope");
    let execute =
        request.target == protocol.path(true) && (protocol == Protocol::Rqlite || sql == EXECUTE);
    assert_eq!(request, &expected(protocol, peer, sql, execute));
    let body = match sql {
        "SELECT 1" => protocol.result(&[("one", "integer")], json!([[1]])),
        QUERY | BLOCKED_QUERY => protocol.result(
            &[("n", "integer"), ("payload", "text"), ("maybe", "blob")],
            row_json(peer),
        ),
        QUERY_LIMIT => {
            let mut data = row_json(peer);
            data.as_array_mut().unwrap().truncate(3);
            protocol.result(
                &[("n", "integer"), ("payload", "text"), ("maybe", "blob")],
                data,
            )
        }
        LIST_QUALIFIED | LIST_MAIN => {
            protocol.result(&[("name", "text")], json!([["items"], [123], [null]]))
        }
        SCHEMA => protocol.result(
            &[],
            json!([
                [0, "id", "INTEGER", 1, null, 1],
                [1, 42, "TEXT", "0", "'old'", "0"],
                [2]
            ]),
        ),
        EXECUTE => protocol.affected(),
        EXPLAIN => protocol.result(
            &[("id", "integer"), ("detail", "text")],
            json!([[0, "SCAN fixture"]]),
        ),
        BAD_JSON | "SELECT 'bad-json' LIMIT 3" => return (200, "not-json".into()),
        BAD_STATUS => return (503, "é".repeat(305)),
        _ => panic!("unexpected synthetic SQL request: {sql}"),
    };
    (200, body.to_string())
}

struct Endpoint {
    port: u16,
    peer: Peer,
    requests: Arc<Mutex<Vec<Request>>>,
    task: JoinHandle<()>,
    blocked: Arc<Notify>,
    reply: Arc<Notify>,
}
impl Endpoint {
    async fn start(protocol: Protocol, peer: Peer) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        let blocked = Arc::new(Notify::new());
        let reply = Arc::new(Notify::new());
        let notify_blocked = Arc::clone(&blocked);
        let await_reply = Arc::clone(&reply);
        let task = tokio::spawn(async move {
            loop {
                let (mut socket, address) = listener.accept().await.unwrap();
                assert!(address.ip().is_loopback());
                tokio::time::timeout(Duration::from_secs(10),async {
                    let request=read_request(&mut socket).await;
                    let (status,body)=response(protocol,peer,&request);
                    let is_blocked = request.body == protocol.payload(BLOCKED_QUERY);
                    recorded.lock().unwrap().push(request);
                    if is_blocked {
                        notify_blocked.notify_one();
                        await_reply.notified().await;
                    }
                    let reason=if status==200 {"OK"} else {"Service Unavailable"};
                    let head=format!("HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len());
                    socket.write_all(head.as_bytes()).await.unwrap();
                    socket.write_all(body.as_bytes()).await.unwrap();
                    socket.shutdown().await.unwrap();
                }).await.expect("bounded loopback response");
            }
        });
        Self {
            port,
            peer,
            requests,
            task,
            blocked,
            reply,
        }
    }

    fn config(&self, protocol: Protocol) -> ConnectionConfig {
        serde_json::from_value(json!({
            "id":"same-synthetic-profile", "name":"SQLite HTTP wire fixture",
            "databaseType":protocol.id(), "host":"127.0.0.1", "port":self.port,
            "database":"main", "username":self.peer.name,"password":"wire-only",
            "sslMode":"disable","connectionTimeout":5,"maxPoolSize":1,
        }))
        .unwrap()
    }

    fn count(&self) -> usize {
        self.requests.lock().unwrap().len()
    }

    async fn finish(self, protocol: Protocol, calls: &[(&str, bool)]) {
        let actual = self.requests.lock().unwrap();
        let desired = calls
            .iter()
            .map(|(sql, exec)| expected(protocol, self.peer, sql, *exec))
            .collect::<Vec<_>>();
        assert_eq!(
            *actual, desired,
            "independent endpoint transcript, including credentials and exact SQL"
        );
        drop(actual);
        self.task.abort();
        assert!(self.task.await.unwrap_err().is_cancelled());
    }
}

#[derive(Default)]
struct Ledger {
    held: Mutex<BTreeMap<String, u32>>,
    released: Mutex<Vec<String>>,
}
#[async_trait::async_trait]
impl BudgetPort for Ledger {
    async fn acquire_physical_connections(&self, n: u32) -> Result<BudgetPermit, ResourceError> {
        let id = uuid::Uuid::new_v4().to_string();
        assert!(self.held.lock().unwrap().insert(id.clone(), n).is_none());
        Ok(BudgetPermit {
            permit_id: id,
            physical_connections: n,
        })
    }
    async fn release_physical_connections(
        &self,
        permit: &BudgetPermit,
    ) -> Result<(), ResourceError> {
        assert_eq!(
            self.held.lock().unwrap().remove(&permit.permit_id),
            Some(permit.physical_connections)
        );
        self.released.lock().unwrap().push(permit.permit_id.clone());
        Ok(())
    }
}

#[derive(Default)]
struct Sink(Mutex<Vec<Json>>);
#[async_trait::async_trait]
impl ResultSink for Sink {
    async fn write(&self, chunk: ResultChunk) -> Result<(), ResourceError> {
        self.0.lock().unwrap().push(json!({"kind":"rows","statementIndex":chunk.statement_index,"sql":chunk.sql,"rows":chunk.rows,"rowsAffected":chunk.rows_affected}));
        Ok(())
    }
    async fn write_output(&self, value: Json) -> Result<(), ResourceError> {
        self.0.lock().unwrap().push(value);
        Ok(())
    }
    async fn complete(&self) -> Result<(), ResourceError> {
        self.0.lock().unwrap().push(json!({"kind":"complete"}));
        Ok(())
    }
    async fn fail(&self, reason: &str) -> Result<(), ResourceError> {
        self.0
            .lock()
            .unwrap()
            .push(json!({"kind":"failure","reason":reason}));
        Ok(())
    }
}

pub async fn run(protocol: Protocol) {
    let left = Endpoint::start(protocol, LEFT).await;
    let right = Endpoint::start(protocol, RIGHT).await;
    let factory = datazen_driver_api::iter_driver_factories()
        .into_iter()
        .find(|factory| factory.driver_id() == protocol.id())
        .unwrap();
    let driver = factory.create();
    let provider = datazen_driver_api::require_resource_provider(*factory).unwrap();
    assert_eq!(
        provider.capabilities().capabilities,
        factory.resource_capabilities()
    );
    assert_eq!(
        provider.capabilities().capabilities.data,
        DataSupport::BufferedReadWrite
    );
    assert!(provider.capabilities().evidence_gaps().is_empty());
    assert_eq!(driver.driver_type(), protocol.id());
    assert_eq!(driver.sync_family(), "sqlite");
    assert_eq!(
        driver.sql_literal_dialect(),
        Some(SqlLiteralDialect::Sqlite)
    );
    assert_eq!(driver.max_bound_parameters(), 0);
    assert!(!driver.supports_query_execution_cancel());
    assert!(driver.supports_explain());
    for endpoint in [&left, &right] {
        let info = driver
            .test_connection(&endpoint.config(protocol))
            .await
            .unwrap();
        assert_eq!(info.server_type, protocol.id());
        assert_eq!(
            info.server_version,
            if protocol == Protocol::Rqlite {
                "[1]"
            } else {
                "libSQL"
            }
        );
    }

    let ledger = Arc::new(Ledger::default());
    let budget: Arc<dyn BudgetPort> = ledger.clone();
    let acquire = |endpoint: &Endpoint| AcquireResourceRequest {
        connection_config: endpoint.config(protocol),
        identity_scope: IdentityScope::default(),
        target: NamespaceTarget::empty().with_database("main"),
        baseline: Baseline::default(),
        scope: ResourceScope {
            purpose: ResourcePurpose::InteractiveQuery,
            max_physical_connections: 1,
            holds_open_transaction: false,
            pin_for_streaming: false,
        },
    };
    let first_request = acquire(&left);
    let second_request = acquire(&right);
    let descriptor = provider
        .describe_resource(&DescribeResourceRequest {
            connection_config: first_request.connection_config.clone(),
            identity_scope: IdentityScope::default(),
            target: first_request.target.clone(),
            purpose: ResourcePurpose::InteractiveQuery,
        })
        .await
        .unwrap();
    assert_eq!(descriptor.session_continuity, SessionContinuity::Unknown);
    let (a, b) = tokio::join!(
        provider.acquire_resource(&first_request, &budget),
        provider.acquire_resource(&second_request, &budget)
    );
    let a = a.unwrap();
    let b = b.unwrap();
    assert_ne!(a.resource_key(), b.resource_key());
    assert_eq!(left.count(), 1);
    assert_eq!(right.count(), 1);
    let a_conn = provider.connection_handle(&a).unwrap();
    let b_conn = provider.connection_handle(&b).unwrap();
    assert_eq!(a.resource_key(), a_conn.id);
    assert_eq!(b.resource_key(), b_conn.id);
    assert_eq!(a_conn.id, a_conn.pool_id);
    assert_eq!(b_conn.id, b_conn.pool_id);
    assert!(a_conn.id.starts_with(&format!("{}_", protocol.id())));
    assert!(b_conn.id.starts_with(&format!("{}_", protocol.id())));
    assert_eq!(ledger.held.lock().unwrap().len(), 2);
    assert_eq!(
        driver.get_databases(&a_conn).await.unwrap(),
        vec!["main".to_owned()]
    );

    for (handle, peer) in [(&a_conn, LEFT), (&b_conn, RIGHT)] {
        let result = driver.query(handle, QUERY).await.unwrap();
        assert_eq!(result.columns, columns());
        assert_eq!(result.rows, rows(peer));
        assert_eq!(result.rows_affected, None);
    }
    let multi = driver.query_multi(&a_conn, QUERY, Some(1)).await.unwrap();
    assert_eq!(multi.results.len(), 1);
    assert_eq!(multi.results[0].sql, QUERY);
    assert_eq!(multi.results[0].rows, rows(LEFT));
    assert!(
        !multi.results[0].truncated,
        "legacy query_multi limit remains distinct from stream cap"
    );

    let events = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&events);
    let callback: QueryStreamCallback = Arc::new(move |event| captured.lock().unwrap().push(event));
    driver
        .query_stream(&a_conn, QUERY, Some(2), Arc::clone(&callback))
        .await
        .unwrap();
    {
        let events = events.lock().unwrap();
        assert_eq!(events.len(), 4);
        assert_eq!(
            events[0],
            QueryStreamEvent::StatementStart {
                index: 0,
                sql: QUERY.into(),
                columns: columns()
            }
        );
        assert_eq!(
            events[1],
            QueryStreamEvent::Rows {
                index: 0,
                rows: rows(LEFT)[..2].to_vec()
            }
        );
        assert!(matches!(
            events[2],
            QueryStreamEvent::StatementEnd {
                index: 0,
                rows_affected: Some(2),
                truncated: true,
                ..
            }
        ));
        assert!(matches!(events[3], QueryStreamEvent::Done { .. }));
    }
    events.lock().unwrap().clear();
    let malformed = driver
        .query_stream(&a_conn, BAD_JSON, Some(2), callback)
        .await
        .unwrap_err();
    assert!(
        matches!(malformed,DriverError::QueryFailed(reason) if reason.starts_with(protocol.json_error_prefix()))
    );
    assert!(
        events.lock().unwrap().is_empty(),
        "transport/decode error has no fake Done"
    );

    let before = left.count();
    assert!(matches!(
        driver.get_tables(&a_conn, "main", Some("public")).await,
        Err(DriverError::InvalidConfig(_))
    ));
    assert!(matches!(
        driver
            .get_table_schema(&a_conn, "items", "main", Some("public"))
            .await,
        Err(DriverError::InvalidConfig(_))
    ));
    assert_eq!(
        left.count(),
        before,
        "namespace refusal precedes wire request"
    );
    let table_names = |table_infos: Vec<datazen_driver_api::TableInfo>| {
        table_infos
            .into_iter()
            .map(|table| {
                assert_eq!(table.schema, None);
                assert_eq!(table.row_count, None);
                assert!(matches!(table.table_type, TableType::Table));
                table.name
            })
            .collect::<Vec<_>>()
    };
    let expected_names = if protocol == Protocol::Rqlite {
        vec!["items"]
    } else {
        vec!["items", "123"]
    };
    assert_eq!(
        table_names(driver.get_tables(&a_conn, " a\"x ", None).await.unwrap()),
        expected_names
    );
    assert_eq!(
        table_names(driver.get_tables(&b_conn, "  ", None).await.unwrap()),
        expected_names
    );
    let schema = driver
        .get_table_schema(&a_conn, "it's", " a\"x ", None)
        .await
        .unwrap();
    assert_eq!(schema.table_name, "it's");
    let mut expected_cols = vec![ColumnSchema {
        name: "id".into(),
        data_type: "INTEGER".into(),
        nullable: false,
        default_value: None,
        comment: None,
        is_primary_key: true,
        is_auto_increment: false,
    }];
    if protocol == Protocol::Turso {
        expected_cols.push(ColumnSchema {
            name: "42".into(),
            data_type: "TEXT".into(),
            nullable: true,
            default_value: Some("'old'".into()),
            comment: None,
            is_primary_key: false,
            is_auto_increment: false,
        });
    }
    assert_eq!(schema.columns, expected_cols);
    assert!(
        schema.primary_keys.is_empty()
            && schema.indexes.is_empty()
            && schema.foreign_keys.is_empty()
            && schema.check_constraints.is_empty()
    );
    assert_eq!(schema.effective_primary_keys(), vec!["id".to_owned()]);
    let explain = driver.explain(&a_conn, "SELECT 1").await.unwrap();
    assert_eq!(explain.plan_text, "0 | SCAN fixture");
    assert!(explain.plan_json.is_none() && explain.plan_tree.is_none());

    let sink = Sink::default();
    let completion = provider
        .execute_on_resource(
            &a,
            &QueryExecutionId::new("actual-wire-query"),
            &CommandCall::new("query", json!({"sql":QUERY,"limit":1})),
            &sink,
        )
        .await
        .unwrap();
    assert!(completion.completion_status.is_success());
    assert!(completion.statement_results.is_empty() && completion.session_handles.is_empty());
    assert_eq!(
        *sink.0.lock().unwrap(),
        vec![
            json!({"kind":"statementColumns","statementIndex":0,"columns":columns(),"truncated":false}),
            json!({"kind":"rows","statementIndex":0,"sql":QUERY,"rows":rows(LEFT),"rowsAffected":null}),
            json!({"kind":"statementSummary","statementIndex":0,"sql":QUERY,"rowsAffected":null}),
        ],
        "legacy ResourceProvider exact chunk/summary, no invented completion sink event"
    );
    let affected = driver.execute(&b_conn, EXECUTE).await.unwrap();
    assert_eq!(affected, 1);
    let call = driver
        .execute_command(&b_conn, "execute", json!({"sql":EXECUTE}))
        .await
        .unwrap();
    assert_eq!(call.data, json!({"rowsAffected":1}));
    let bad = driver.query(&b_conn, BAD_STATUS).await.unwrap_err();
    assert!(matches!(bad,DriverError::QueryFailed(reason) if reason==protocol.status_error()));
    let result = driver.execute(&b_conn, BAD_JSON).await;
    if protocol == Protocol::Rqlite {
        assert_eq!(result.unwrap(), 0);
    } else {
        assert!(
            matches!(result,Err(DriverError::QueryFailed(reason)) if reason.starts_with(protocol.json_error_prefix()))
        );
    }
    assert!(matches!(
        driver.cancel_query(&b_conn).await,
        Err(DriverError::Unsupported(_))
    ));

    // The original driver holds the actual client map's read guard through
    // the wire await. A genuine close may enter its owner state but must not
    // finish/release the permit before that request returns.
    let running_driver = Arc::clone(&driver);
    let running_connection = a_conn.clone();
    let inflight = tokio::spawn(async move {
        running_driver
            .query(&running_connection, BLOCKED_QUERY)
            .await
    });
    left.blocked.notified().await;
    let clone = a.clone();
    let closing_provider = Arc::clone(&provider);
    let closing_handle = a.clone();
    let closing =
        tokio::spawn(async move { closing_provider.close_resource(&closing_handle).await });
    tokio::time::timeout(Duration::from_secs(5), async {
        while provider.connection_handle(&a).is_ok() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("actual owner entered closing state");
    assert!(
        !closing.is_finished(),
        "physical close must wait for held HTTP read"
    );
    assert!(!a.is_closed());
    assert_eq!(ledger.held.lock().unwrap().len(), 2);
    assert!(ledger.released.lock().unwrap().is_empty());
    left.reply.notify_one();
    assert_eq!(inflight.await.unwrap().unwrap().rows, rows(LEFT));
    assert_eq!(closing.await.unwrap().unwrap(), CloseDisposition::Closed);
    assert_eq!(
        provider.close_resource(&clone).await.unwrap(),
        CloseDisposition::Closed
    );
    assert_eq!(ledger.held.lock().unwrap().len(), 1);
    assert_eq!(ledger.released.lock().unwrap().len(), 1);
    assert!(provider.connection_handle(&a).is_err());
    assert!(
        matches!(driver.query(&a_conn,QUERY).await,Err(DriverError::ConnectionFailed(reason)) if reason=="Connection pool not found")
    );
    assert_eq!(
        driver.query(&b_conn, QUERY).await.unwrap().rows,
        rows(RIGHT)
    );
    assert_eq!(
        provider.close_resource(&b).await.unwrap(),
        CloseDisposition::Closed
    );
    assert!(ledger.held.lock().unwrap().is_empty());
    assert_eq!(ledger.released.lock().unwrap().len(), 2);
    left.finish(
        protocol,
        &[
            ("SELECT 1", false),
            (QUERY, false),
            (QUERY, false),
            (QUERY_LIMIT, false),
            ("SELECT 'bad-json' LIMIT 3", false),
            (LIST_QUALIFIED, false),
            (SCHEMA, false),
            (EXPLAIN, false),
            (QUERY, false),
            (BLOCKED_QUERY, false),
        ],
    )
    .await;
    right
        .finish(
            protocol,
            &[
                ("SELECT 1", false),
                (QUERY, false),
                (LIST_MAIN, false),
                (EXECUTE, true),
                (EXECUTE, true),
                (BAD_STATUS, false),
                (BAD_JSON, true),
                (QUERY, false),
            ],
        )
        .await;
}
