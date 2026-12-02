//! The release adapter, encrypted provider profile, real protocol and SQLite
//! execution gateway, with a loopback model and a disposable database.
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use datazen::connection::application::ConnectionService;
use datazen_driver_api::Value as Cell;
use datazen_ui_api::{
    native_ai_chat::{NativeAiChatRequest, NativeAiChatUpdate, NativeAiMessage, NativeAiRole},
    native_ai_profiles::NativeAiProfileEdit,
    native_approvals::{ApprovalDecision, ApprovalEvent, ApprovalOutcome},
    AdapterDelivery, AdapterJob, AiWriteProposal, BuiltinLanguage, DesktopAdapter,
    NativeQueryDatabase,
};
use serde_json::{json, Value};

use super::super::{host_registry, LiveAdapter};
use crate::{
    ai_profiles::NativeAiProfileStore, store::test_support::sqlite_config, FileConnectionRepository,
};

const SQL: &str = "INSERT INTO events(label) VALUES ('fixture-write-marker');";
const WAIT: Duration = Duration::from_secs(10);

#[test]
fn native_agent_proposes_denies_and_executes_an_exact_write_once() {
    let fixture = tempfile::tempdir().unwrap();
    let path = fixture.path().join("review.sqlite");
    let config = sqlite_config("review-fixture", Some(path.to_str().unwrap().into()));
    let io = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let (driver, handle) = io.block_on(async {
        let driver = host_registry().get(&"sqlite".into()).await.unwrap();
        let handle = driver.connect(&config).await.unwrap();
        driver
            .execute(&handle, "CREATE TABLE events(label TEXT)")
            .await
            .unwrap();
        (driver, handle)
    });
    let count = || {
        io.block_on(async {
            let result = driver
                .query(&handle, "SELECT COUNT(*) FROM events")
                .await
                .unwrap();
            result.rows[0][0].clone()
        })
    };

    let repository =
        Arc::new(FileConnectionRepository::open(&fixture.path().join("connections.json")).unwrap());
    io.block_on(
        ConnectionService::new(repository.clone()).save(&crate::host_connection_scope(), config),
    )
    .unwrap();
    let mut adapter = LiveAdapter::with_file_repository(repository, fixture.path());
    adapter.ai_profiles = NativeAiProfileStore::with_file_key(fixture.path());
    let (endpoint, provider) = mock_provider();
    let settings = adapter.edit_native_ai_profiles(NativeAiProfileEdit::Save {
        profile: serde_json::from_value(json!({
            "id": "", "name": "Loopback model", "model": "fixture", "providerType": "open_ai",
            "apiKey": "synthetic-provider-key", "endpoint": endpoint, "safetyGate": {
                "redactCredentials": true, "dataEgressLevel": "strict", "maxSampleRows": 0,
                "dbToolPolicy": "require_confirm", "mcpToolPolicy": "disabled", "requireSqlConfirm": true,
                "maxContextBytes": 4096, "maxToolRounds": 3, "maxToolTokens": 4096,
                "maxToolResultBytes": 1024, "maxToolDurationSecs": 8, "apiRetries": 0
            }
        })).unwrap(),
        existing_id: None,
    }).unwrap();
    assert!(settings.profiles[0].api_key.is_none());
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 1,
        id: "review-fixture".into()
    }));
    until(|| {
        adapter
            .poll_jobs()
            .into_iter()
            .find_map(|event| match event {
                AdapterDelivery::ConnectionOpened { catalog, .. } => Some(catalog.unwrap()),
                _ => None,
            })
    });

    let denied = propose(&mut adapter);
    assert_eq!(count(), Some(Cell::Integer(0)));
    let result = adapter
        .native_approval_port()
        .unwrap()
        .submit_decision(ApprovalDecision::DenyAiWrite {
            proposal_id: denied.proposal_id.clone(),
        })
        .ok()
        .unwrap()
        .recv_timeout(WAIT)
        .unwrap();
    assert!(matches!(result, Ok(ApprovalOutcome::Resolved)));
    assert!(apply(&mut adapter, &denied, SQL).is_err());
    assert_eq!(count(), Some(Cell::Integer(0)));

    let allowed = propose(&mut adapter);
    assert_ne!(allowed.proposal_id, denied.proposal_id);
    assert!(apply(&mut adapter, &allowed, &format!("{SQL} ")).is_err());
    assert_eq!(count(), Some(Cell::Integer(0)));
    assert!(matches!(
        apply(&mut adapter, &allowed, SQL),
        Ok(ApprovalOutcome::AiWriteApplied { row_count: Some(1) })
    ));
    assert_eq!(count(), Some(Cell::Integer(1)));
    assert!(apply(&mut adapter, &allowed, SQL).is_err());
    assert_eq!(count(), Some(Cell::Integer(1)));

    provider.join().unwrap();
    let audit = std::fs::read_to_string(fixture.path().join("ai/write-audit.jsonl")).unwrap();
    assert!(!audit.contains("fixture-write-marker"));
    assert!(!audit.contains("synthetic-provider-key"));
    let records: Vec<Value> = audit
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert!(records.iter().any(|entry| entry["decision"] == "denied"));
    assert!(records.iter().any(|entry| entry["decision"] == "rejected"));
    assert!(records.iter().any(|entry| entry["decision"] == "applied"
        && entry["rowCount"] == 1
        && entry["sqlHash"] == allowed.sql_hash));
    io.block_on(driver.disconnect(handle)).unwrap();
}

fn propose(adapter: &mut LiveAdapter) -> AiWriteProposal {
    let target = adapter.native_query_database_context().unwrap().current;
    assert_eq!(
        target,
        NativeQueryDatabase {
            connection_id: "review-fixture".into(),
            database: "main".into()
        }
    );
    let id = adapter
        .begin_native_ai_chat(NativeAiChatRequest {
            language: BuiltinLanguage::English,
            target: Some(target),
            agent: true,
            messages: vec![NativeAiMessage {
                role: NativeAiRole::User,
                text: "Prepare the requested review.".into(),
            }],
        })
        .unwrap();
    let mut response = String::new();
    until(|| {
        let mut done = None;
        for update in adapter.poll_native_ai_chat() {
            match update {
                NativeAiChatUpdate::Text { id: owner, delta } => {
                    assert_eq!(id, owner);
                    response.push_str(&delta);
                }
                NativeAiChatUpdate::Finished {
                    id: owner,
                    succeeded,
                } => {
                    assert_eq!(id, owner);
                    assert!(succeeded);
                    done = Some(());
                }
            }
        }
        done
    });
    assert!(response.contains("Ready for review."));
    let proposal = adapter
        .native_approval_port()
        .unwrap()
        .poll_approvals()
        .into_iter()
        .find_map(|event| match event {
            ApprovalEvent::AiWriteProposed(proposal) => Some(proposal),
            _ => None,
        })
        .unwrap();
    assert_eq!(proposal.sql, SQL);
    assert!(proposal.apply_allowed);
    proposal
}

fn apply(
    adapter: &mut LiveAdapter,
    proposal: &AiWriteProposal,
    sql: &str,
) -> Result<ApprovalOutcome, ()> {
    adapter
        .native_approval_port()
        .unwrap()
        .submit_decision(ApprovalDecision::ApplyAiWrite {
            proposal_id: proposal.proposal_id.clone(),
            connection_id: proposal.connection_id.clone(),
            database: proposal.database.clone(),
            sql: sql.into(),
        })
        .map_err(|_| ())?
        .recv_timeout(WAIT)
        .unwrap()
        .map_err(|_| ())
}

fn until<T>(mut poll: impl FnMut() -> Option<T>) -> T {
    let limit = Instant::now() + WAIT;
    loop {
        if let Some(value) = poll() {
            return value;
        }
        assert!(
            Instant::now() < limit,
            "the native host did not deliver a result"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

fn mock_provider() -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let provider = thread::spawn(move || {
        for index in 0..4 {
            let mut stream = until(|| match listener.accept() {
                Ok((stream, _)) => Some(stream),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => None,
                Err(error) => panic!("loopback provider accept: {error}"),
            });
            let request = request(&mut stream);
            let delta = if index % 2 == 0 {
                assert_eq!(request["tools"][0]["function"]["name"], "propose_write");
                assert_eq!(request["tools"].as_array().unwrap().len(), 1);
                assert!(request["messages"][0]["content"]
                    .as_str()
                    .unwrap()
                    .contains("review-fixture"));
                json!({"tool_calls": [{"index": 0, "id": "fixture-call", "type": "function",
                    "function": { "name": "propose_write", "arguments": json!({
                        "connection_id": "review-fixture", "database": "main", "sql": SQL
                    }).to_string() }
                }]})
            } else {
                assert!(request["messages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|message| message["role"] == "tool"
                        && message["content"]
                            .as_str()
                            .unwrap()
                            .contains("local review is available")));
                json!({"content": "Ready for review."})
            };
            let finish = if index % 2 == 0 { "tool_calls" } else { "stop" };
            let body = format!(
                "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                json!({"choices": [{"delta": delta}]}),
                json!({"choices": [{"finish_reason": finish}]})
            );
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(), body).unwrap();
        }
    });
    (endpoint, provider)
}

fn request(stream: &mut TcpStream) -> Value {
    stream.set_read_timeout(Some(WAIT)).unwrap();
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert_eq!(line.trim_end(), "POST /v1/chat/completions HTTP/1.1");
    let mut length = None;
    let mut authorization = false;
    loop {
        line.clear();
        assert!(reader.read_line(&mut line).unwrap() > 0);
        if line == "\r\n" {
            break;
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = Some(value.trim().parse::<usize>().unwrap());
        }
        if line.eq_ignore_ascii_case("authorization: Bearer synthetic-provider-key\r\n") {
            authorization = true;
        }
    }
    assert!(authorization);
    let mut body = vec![0; length.unwrap()];
    reader.read_exact(&mut body).unwrap();
    let body = String::from_utf8(body).unwrap();
    assert!(!body.contains("synthetic-provider-key"));
    assert!(!body.contains("review.sqlite"));
    serde_json::from_str(&body).unwrap()
}
