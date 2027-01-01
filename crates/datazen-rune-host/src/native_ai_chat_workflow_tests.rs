use super::{host_registry, LiveAdapter};
use super::{request, until};
use crate::ai_profiles::NativeAiProfileStore;
use crate::store::test_support::sqlite_config;
use crate::FileConnectionRepository;
use datazen::ai::{
    application::{tool_bridge::truncate_bridge_result, tools::ToolLoopGuard},
    domain::{safety::redact_for_gate, types::AiSafetyGateConfig},
};
use datazen::connection::application::ConnectionService;
use datazen::workflow::domain::model::{
    WorkflowDefinition, WorkflowExecutionResult as CoreWorkflowExecutionResult, WorkflowStep,
};
use datazen_ui_api::ports::AiPort;
use datazen_ui_api::{
    native_ai_chat::{NativeAiChatRequest, NativeAiChatUpdate, NativeAiMessage, NativeAiRole},
    native_ai_profiles::NativeAiProfileEdit,
    native_approvals::{ApprovalDecision, ApprovalEvent},
    AdapterDelivery, AdapterJob, BuiltinLanguage, DesktopAdapter,
};
use serde_json::json;
use std::io::Write;
use std::net::TcpListener;
use std::sync::Arc;
use std::thread;

#[test]
fn agent_runs_only_the_selected_workflow_on_the_attached_sqlite_target() {
    let fixture = tempfile::tempdir().expect("isolated Native workflow fixture");
    let database_path = fixture.path().join("workflow-target.sqlite");
    std::fs::File::create(&database_path).expect("isolated SQLite file");
    let config = sqlite_config(
        "workflow-target",
        Some(database_path.to_string_lossy().into_owned()),
    );
    let repository = Arc::new(
        FileConnectionRepository::open(&fixture.path().join("connections.json"))
            .expect("isolated connection repository"),
    );
    let io = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("SQLite fixture runtime");
    io.block_on(
        ConnectionService::new(repository.clone()).save(&crate::host_connection_scope(), config),
    )
    .expect("save isolated connection");
    std::fs::write(
        fixture.path().join("settings.json"),
        serde_json::to_vec(&json!({
            "aiWorkflowToolIds": ["fixture"],
            "aiStrictEgress": false
        }))
        .expect("encode isolated AI settings"),
    )
    .expect("write isolated AI settings");

    let mut adapter = LiveAdapter::with_file_repository(repository, fixture.path());
    adapter.ai_profiles = NativeAiProfileStore::with_file_key(fixture.path());
    io.block_on(
        adapter
            .workflows
            .save(&crate::dashboards::host_scope(), &workflow_definition()),
    )
    .expect("save isolated workflow");
    let mut unselected = workflow_definition();
    unselected.id = "unselected".into();
    io.block_on(
        adapter
            .workflows
            .save(&crate::dashboards::host_scope(), &unselected),
    )
    .expect("save unselected isolated workflow");

    let (endpoint, provider) = mock_workflow_provider();
    let safety_gate = json!({
        "redactCredentials": true, "dataEgressLevel": "unrestricted",
        "maxSampleRows": 8, "dbToolPolicy": "read_only",
        "mcpToolPolicy": "disabled", "requireSqlConfirm": true,
        "maxContextBytes": 4096, "maxToolRounds": 3,
        "maxToolTokens": 4096, "maxToolResultBytes": 4096,
        "maxToolDurationSecs": 8, "apiRetries": 0
    });
    adapter
        .edit_native_ai_profiles(NativeAiProfileEdit::Save {
            profile: serde_json::from_value(json!({
                "id": "", "name": "Workflow fixture", "model": "fixture",
                "providerType": "open_ai", "apiKey": "synthetic-provider-key",
                "endpoint": endpoint, "safetyGate": safety_gate.clone()
            }))
            .expect("valid synthetic workflow AI profile"),
            existing_id: None,
        })
        .expect("save isolated AI profile");

    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 1,
        id: "workflow-target".into(),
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

    let request_id = adapter
        .begin_native_ai_chat(NativeAiChatRequest {
            language: BuiltinLanguage::English,
            connection_id: Some("workflow-target".into()),
            target: None,
            agent: true,
            messages: vec![NativeAiMessage {
                role: NativeAiRole::User,
                text: "Run my selected workflow.".into(),
            }],
        })
        .expect("start Native Agent turn");
    let mut response = String::new();
    let succeeded = until(|| {
        let mut finished = None;
        for update in adapter.poll_native_ai_chat() {
            match update {
                NativeAiChatUpdate::Text { id, delta } => {
                    assert_eq!(id, request_id);
                    response.push_str(&delta);
                }
                NativeAiChatUpdate::Finished { id, succeeded } => {
                    assert_eq!(id, request_id);
                    finished = Some(succeeded);
                }
            }
        }
        finished
    });
    assert!(succeeded, "Native Agent workflow turn failed: {response}");
    assert!(response.contains("Workflow completed."));
    let tool_report = provider.join().expect("loopback workflow provider exits");

    let history = adapter
        .workflow_history
        .list()
        .expect("read isolated workflow history");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].workflow_id, "fixture");

    let path = fixture.path().join("workflow-run-history.json");
    let original = std::fs::read(&path).expect("persisted real workflow report");
    let reopened = crate::workflow_run_history::FileWorkflowRunHistory::open(&path);
    let record = reopened.get(&history[0].id).unwrap().unwrap();
    assert_eq!(record.result.steps.len(), 1);
    let step = &record.result.steps[0];
    let local_result = step.result.as_ref().unwrap();
    assert!(record.result.success);
    assert_eq!(step.step_id, "marker");
    assert_eq!(step.status, datazen_ui_api::StepStatus::Success);
    assert_eq!(local_result["columns"][0]["name"], "marker");
    assert_eq!(
        local_result["rows"],
        json!([{"marker": "native-workflow-marker"}])
    );
    assert_eq!(
        step.sql_executed.as_deref(),
        Some("SELECT 'native-workflow-marker' AS marker")
    );

    // History keeps the original result. The provider sees the same Core
    // report with the existing egress transformation, not raw nested rows.
    let core: CoreWorkflowExecutionResult =
        serde_json::from_value(serde_json::to_value(record.result.as_ref()).unwrap()).unwrap();
    let gate: AiSafetyGateConfig = serde_json::from_value(safety_gate).unwrap();
    let bridge = truncate_bridge_result(&serde_json::to_string(&core).unwrap());
    let sanitized = redact_for_gate(&bridge, &gate);
    let expected_wire = ToolLoopGuard::truncate_tool_result(&sanitized, gate.max_tool_result_bytes);
    let expected_report: serde_json::Value = serde_json::from_str(&expected_wire).unwrap();
    assert_eq!(tool_report, expected_report);
    assert_eq!(tool_report["success"], record.result.success);
    assert_eq!(tool_report["finalOutput"], record.result.final_output);
    let provider_step = &tool_report["steps"][0];
    assert_eq!(provider_step["result"]["columns"], json!(["[truncated]"]));
    assert_eq!(provider_step["result"]["rows"], json!(["[truncated]"]));
    assert_eq!(provider_step["status"], "success");
    assert_eq!(
        provider_step["sqlExecuted"].as_str(),
        step.sql_executed.as_deref()
    );
    assert_eq!(std::fs::read(path).unwrap(), original);
}

#[test]
fn agent_runs_only_an_enabled_read_only_plugin_on_the_attached_sqlite_target() {
    let fixture = tempfile::tempdir().expect("isolated Native plugin fixture");
    let data_dir = fixture
        .path()
        .canonicalize()
        .expect("canonical isolated Native data directory");
    let database_path = fixture.path().join("plugin-target.sqlite");
    std::fs::File::create(&database_path).expect("isolated SQLite file");
    let config = sqlite_config(
        "plugin-target",
        Some(database_path.to_string_lossy().into_owned()),
    );
    let repository = Arc::new(
        FileConnectionRepository::open(&fixture.path().join("connections.json"))
            .expect("open isolated connection repository"),
    );
    let io = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("SQLite fixture runtime");
    io.block_on(
        ConnectionService::new(repository.clone()).save(&crate::host_connection_scope(), config),
    )
    .expect("save isolated connection");
    let wapp = data_dir.join("wapps/acme.demo");
    std::fs::create_dir_all(&wapp).expect("create isolated Wapp directory");
    std::fs::write(
        wapp.join("manifest.json"),
        serde_json::to_vec(&json!({
            "id": "acme.demo",
            "name": "AI fixture",
            "version": "1.0.0",
            "apiVersion": 2,
            "contributes": {},
            "permissions": ["command:invoke"],
            "ai": {"tools": [{
                "name": "echo_marker",
                "description": "Return an isolated marker",
                "readOnly": true,
                "command": "query",
                "connection": "plugin-target",
                "database": "main",
                "inputSchema": {
                    "type": "object",
                    "properties": {"value": {"type": "string"}},
                    "required": ["value"],
                    "additionalProperties": false
                },
                "input": {"sql": "SELECT '{{value}}' AS marker"}
            }]}
        }))
        .expect("encode isolated Wapp manifest"),
    )
    .expect("write isolated Wapp manifest");
    std::fs::write(wapp.join(".enabled"), b"1\n").expect("enable isolated Wapp");
    for (id, connection_id, enabled) in [
        ("acme.offtarget", "different-connection", true),
        ("acme.disabled", "plugin-target", false),
    ] {
        let package = data_dir.join("wapps").join(id);
        std::fs::create_dir_all(&package).expect("create filtered Wapp directory");
        std::fs::write(
            package.join("manifest.json"),
            serde_json::to_vec(&json!({
                "id": id,
                "name": id,
                "version": "1.0.0",
                "apiVersion": 2,
                "contributes": {},
                "permissions": ["command:invoke"],
                "ai": {"tools": [{
                    "name": "echo_marker",
                    "description": "Filtered marker tool",
                    "readOnly": true,
                    "command": "query",
                    "connection": connection_id,
                    "inputSchema": {"type": "object"},
                    "input": {"sql": "SELECT 1 AS marker"}
                }]}
            }))
            .expect("encode filtered Wapp manifest"),
        )
        .expect("write filtered Wapp manifest");
        if enabled {
            std::fs::write(package.join(".enabled"), b"1\n").expect("enable off-target Wapp");
        }
    }
    std::fs::write(
        data_dir.join("settings.json"),
        serde_json::to_vec(&json!({
            "aiPluginToolIds": ["acme.demo", "acme.offtarget", "acme.disabled"],
            "aiStrictEgress": false
        }))
        .expect("encode isolated plugin settings"),
    )
    .expect("write isolated plugin settings");

    let mut adapter = LiveAdapter::with_file_repository(repository, &data_dir);
    adapter.ai_profiles = NativeAiProfileStore::with_file_key(&data_dir);
    let (endpoint, provider) = mock_plugin_provider();
    adapter
        .edit_native_ai_profiles(NativeAiProfileEdit::Save {
            profile: serde_json::from_value(json!({
                "id": "", "name": "Plugin fixture", "model": "fixture",
                "providerType": "open_ai", "apiKey": "synthetic-provider-key",
                "endpoint": endpoint, "safetyGate": {
                    "redactCredentials": true, "dataEgressLevel": "unrestricted",
                    "maxSampleRows": 8, "dbToolPolicy": "read_only",
                    "mcpToolPolicy": "disabled", "requireSqlConfirm": true,
                    "maxContextBytes": 4096, "maxToolRounds": 3,
                    "maxToolTokens": 4096, "maxToolResultBytes": 4096,
                    "maxToolDurationSecs": 8, "apiRetries": 0
                }
            }))
            .expect("valid synthetic plugin AI profile"),
            existing_id: None,
        })
        .expect("save isolated AI profile");

    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 1,
        id: "plugin-target".into(),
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

    let request_id = adapter
        .begin_native_ai_chat(NativeAiChatRequest {
            language: BuiltinLanguage::English,
            connection_id: Some("plugin-target".into()),
            target: None,
            agent: true,
            messages: vec![NativeAiMessage {
                role: NativeAiRole::User,
                text: "Run the selected plugin tool.".into(),
            }],
        })
        .expect("start Native Agent turn");
    let mut response = String::new();
    let succeeded = until(|| {
        let mut finished = None;
        for update in adapter.poll_native_ai_chat() {
            match update {
                NativeAiChatUpdate::Text { id, delta } => {
                    assert_eq!(id, request_id);
                    response.push_str(&delta);
                }
                NativeAiChatUpdate::Finished { id, succeeded } => {
                    assert_eq!(id, request_id);
                    finished = Some(succeeded);
                }
            }
        }
        finished
    });
    assert!(succeeded, "Native Agent plugin turn failed: {response}");
    assert!(response.contains("native-plugin-marker"));
    provider.join().expect("loopback plugin provider exits");
}

#[test]
fn native_plugin_write_is_reviewed_and_runs_only_after_allow_once() {
    let fixture = tempfile::tempdir().expect("isolated Native plugin approval fixture");
    let data_dir = fixture
        .path()
        .canonicalize()
        .expect("canonical isolated Native data directory");
    let database_path = data_dir.join("plugin-approval.sqlite");
    {
        let database = rusqlite::Connection::open(&database_path)
            .expect("open isolated plugin approval database");
        database
            .execute("CREATE TABLE approvals (marker TEXT NOT NULL)", [])
            .expect("create isolated approvals table");
    }
    let config = sqlite_config(
        "plugin-approval-target",
        Some(database_path.to_string_lossy().into_owned()),
    );
    let repository = Arc::new(
        FileConnectionRepository::open(&data_dir.join("connections.json"))
            .expect("open isolated connection repository"),
    );
    let io = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("SQLite fixture runtime");
    io.block_on(
        ConnectionService::new(repository.clone()).save(&crate::host_connection_scope(), config),
    )
    .expect("save isolated connection");
    let wapp = data_dir.join("wapps/acme.approval");
    std::fs::create_dir_all(&wapp).expect("create isolated approval Wapp");
    std::fs::write(
        wapp.join("manifest.json"),
        serde_json::to_vec(&json!({
            "id": "acme.approval",
            "name": "Approval fixture",
            "version": "1.0.0",
            "apiVersion": 2,
            "contributes": {},
            "permissions": ["command:invoke"],
            "ai": {"tools": [{
                "name": "insert_marker",
                "description": "Insert one isolated review marker",
                "readOnly": false,
                "command": "execute",
                "connection": "plugin-approval-target",
                "database": "main",
                "inputSchema": {
                    "type": "object",
                    "properties": {"marker": {"type": "string"}},
                    "required": ["marker"],
                    "additionalProperties": false
                },
                "input": {"sql": "INSERT INTO approvals (marker) VALUES ('{{marker}}')"}
            }]}
        }))
        .expect("encode isolated approval Wapp"),
    )
    .expect("write isolated approval manifest");
    std::fs::write(wapp.join(".enabled"), b"1\n").expect("enable approval Wapp");
    std::fs::write(
        data_dir.join("settings.json"),
        serde_json::to_vec(&json!({
            "aiPluginToolIds": ["acme.approval"],
            "aiStrictEgress": false,
            "safeMode": false
        }))
        .expect("encode isolated approval settings"),
    )
    .expect("write isolated approval settings");

    let mut adapter = LiveAdapter::with_file_repository(repository, &data_dir);
    adapter.ai_profiles = NativeAiProfileStore::with_file_key(&data_dir);
    let (endpoint, provider) = mock_plugin_write_provider();
    adapter
        .edit_native_ai_profiles(NativeAiProfileEdit::Save {
            profile: serde_json::from_value(json!({
                "id": "", "name": "Plugin approval fixture", "model": "fixture",
                "providerType": "open_ai", "apiKey": "synthetic-provider-key",
                "endpoint": endpoint, "safetyGate": {
                    "redactCredentials": true, "dataEgressLevel": "unrestricted",
                    "maxSampleRows": 8, "dbToolPolicy": "read_only",
                    "mcpToolPolicy": "disabled", "requireSqlConfirm": true,
                    "maxContextBytes": 4096, "maxToolRounds": 4,
                    "maxToolTokens": 4096, "maxToolResultBytes": 4096,
                    "maxToolDurationSecs": 8, "apiRetries": 0
                }
            }))
            .expect("valid synthetic approval AI profile"),
            existing_id: None,
        })
        .expect("save isolated approval AI profile");
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 1,
        id: "plugin-approval-target".into(),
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

    let deny_id = begin_plugin_write(&mut adapter);
    let denied_request = take_plugin_approval(&mut adapter);
    assert_eq!(
        denied_request.sql.as_deref(),
        Some("INSERT INTO approvals (marker) VALUES ('native-plugin-marker')")
    );
    submit_plugin_decision(
        &mut adapter,
        denied_request.request_id,
        datazen_ui_api::McpApprovalDecision::Deny,
    );
    let (denied, denied_text) = collect_plugin_response(&mut adapter, &deny_id);
    assert!(
        denied,
        "denied plugin tool should return a readable answer: {denied_text}"
    );
    assert_eq!(plugin_marker_count(&database_path), 0);

    let allow_id = begin_plugin_write(&mut adapter);
    let allowed_request = take_plugin_approval(&mut adapter);
    assert_eq!(allowed_request.tool, "plugin_acme.approval__insert_marker");
    submit_plugin_decision(
        &mut adapter,
        allowed_request.request_id,
        datazen_ui_api::McpApprovalDecision::AllowOnce,
    );
    let (allowed, allowed_text) = collect_plugin_response(&mut adapter, &allow_id);
    assert!(
        allowed,
        "approved plugin tool should complete: {allowed_text}"
    );
    assert_eq!(plugin_marker_count(&database_path), 1);
    provider.join().expect("loopback approval provider exits");
}

fn begin_plugin_write(adapter: &mut LiveAdapter) -> String {
    adapter
        .begin_native_ai_chat(NativeAiChatRequest {
            language: BuiltinLanguage::English,
            connection_id: Some("plugin-approval-target".into()),
            target: None,
            agent: true,
            messages: vec![NativeAiMessage {
                role: NativeAiRole::User,
                text: "Use the approval plugin tool.".into(),
            }],
        })
        .expect("start Native Agent plugin write")
}

fn take_plugin_approval(adapter: &mut LiveAdapter) -> datazen_ui_api::McpApprovalRequest {
    until(|| {
        adapter.native_approval_port().and_then(|port| {
            port.poll_approvals()
                .into_iter()
                .find_map(|event| match event {
                    ApprovalEvent::McpRequested(request) => Some(request),
                    _ => None,
                })
        })
    })
}

fn submit_plugin_decision(
    adapter: &mut LiveAdapter,
    request_id: String,
    decision: datazen_ui_api::McpApprovalDecision,
) {
    adapter
        .native_approval_port()
        .expect("Native approval port")
        .submit_decision(ApprovalDecision::Mcp {
            request_id,
            decision,
        })
        .unwrap_or_else(|_| panic!("submit isolated plugin approval"));
}

fn collect_plugin_response(adapter: &mut LiveAdapter, request_id: &str) -> (bool, String) {
    let mut response = String::new();
    let succeeded = until(|| {
        let mut finished = None;
        for update in adapter.poll_native_ai_chat() {
            match update {
                NativeAiChatUpdate::Text { id, delta } => {
                    assert_eq!(id, request_id);
                    response.push_str(&delta);
                }
                NativeAiChatUpdate::Finished { id, succeeded } => {
                    assert_eq!(id, request_id);
                    finished = Some(succeeded);
                }
            }
        }
        finished
    });
    (succeeded, response)
}

fn plugin_marker_count(path: &std::path::Path) -> i64 {
    rusqlite::Connection::open(path)
        .expect("open isolated plugin database")
        .query_row("SELECT COUNT(*) FROM approvals", [], |row| row.get(0))
        .expect("count isolated approval markers")
}

fn workflow_definition() -> WorkflowDefinition {
    WorkflowDefinition {
        id: "fixture".into(),
        name: "Read an isolated marker".into(),
        description: "Returns one harmless marker from the selected query target.".into(),
        version: None,
        author: None,
        variables: Vec::new(),
        connection: None,
        database: None,
        steps: vec![WorkflowStep::Query {
            id: "marker".into(),
            sql: "SELECT 'native-workflow-marker' AS marker".into(),
            connection: None,
            database: None,
            timeout_secs: None,
            on_error: None,
        }],
        blocks: Vec::new(),
        output: None,
        timeout_secs: Some(8),
        error_handling: None,
        schedule: None,
        visibility: Default::default(),
    }
}

fn mock_workflow_provider() -> (String, thread::JoinHandle<serde_json::Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("loopback provider listener");
    let endpoint = format!(
        "http://{}/v1",
        listener.local_addr().expect("provider address")
    );
    listener
        .set_nonblocking(true)
        .expect("nonblocking provider listener");
    let provider = thread::spawn(move || {
        let mut result = None;
        for index in 0..2 {
            let mut stream = until(|| match listener.accept() {
                Ok((stream, _)) => Some(stream),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => None,
                Err(error) => panic!("workflow provider accept failed: {error}"),
            });
            let completion = request(&mut stream);
            let delta = if index == 0 {
                let names: Vec<_> = completion["tools"]
                    .as_array()
                    .expect("Agent workflow tools")
                    .iter()
                    .filter_map(|tool| tool["function"]["name"].as_str())
                    .collect();
                assert!(names.contains(&"workflow_fixture"));
                assert!(!names.contains(&"workflow_unselected"));
                json!({"tool_calls": [{"index": 0, "id": "workflow-call", "type": "function",
                    "function": {"name": "workflow_fixture", "arguments": "{}"}
                }]})
            } else {
                let content = completion["messages"]
                    .as_array()
                    .expect("tool messages")
                    .iter()
                    .filter(|message| message["role"] == "tool")
                    .filter_map(|message| message["content"].as_str())
                    .find(|content| content.contains("native-workflow-marker"))
                    .expect("the existing bridge wire contains the real SQLite result");
                result = Some(serde_json::from_str(content).expect("small valid provider tool report"));
                json!({"content": "Workflow completed."})
            };
            let finish = if index == 0 { "tool_calls" } else { "stop" };
            let body = format!(
                "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                json!({"choices": [{"delta": delta}]}),
                json!({"choices": [{"finish_reason": finish}]})
            );
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .expect("workflow provider response");
        }
        result.expect("loopback provider received the original tool result")
    });
    (endpoint, provider)
}

fn mock_plugin_provider() -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("loopback provider listener");
    let endpoint = format!(
        "http://{}/v1",
        listener.local_addr().expect("provider address")
    );
    listener
        .set_nonblocking(true)
        .expect("nonblocking provider listener");
    let provider = thread::spawn(move || {
        for index in 0..2 {
            let mut stream = until(|| match listener.accept() {
                Ok((stream, _)) => Some(stream),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => None,
                Err(error) => panic!("plugin provider accept failed: {error}"),
            });
            let completion = request(&mut stream);
            let delta = if index == 0 {
                let tools = completion["tools"].as_array().expect("Agent plugin tools");
                let names: Vec<_> = tools
                    .iter()
                    .filter_map(|tool| tool["function"]["name"].as_str())
                    .collect();
                assert!(names.contains(&"plugin_acme.demo__echo_marker"));
                assert!(!names.contains(&"plugin_acme.offtarget__echo_marker"));
                assert!(!names.contains(&"plugin_acme.disabled__echo_marker"));
                assert!(!completion["tools"].to_string().contains("plugin-target"));
                json!({"tool_calls": [{"index": 0, "id": "plugin-call", "type": "function",
                    "function": {
                        "name": "plugin_acme.demo__echo_marker",
                        "arguments": "{\"value\":\"native-plugin-marker\"}"
                    }
                }]})
            } else {
                assert!(completion["messages"]
                    .as_array()
                    .expect("tool messages")
                    .iter()
                    .any(|message| message["role"] == "tool"
                        && message["content"]
                            .as_str()
                            .is_some_and(|content| content.contains("native-plugin-marker"))));
                json!({"content": "The plugin returned native-plugin-marker."})
            };
            let finish = if index == 0 { "tool_calls" } else { "stop" };
            let body = format!(
                "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                json!({"choices": [{"delta": delta}]}),
                json!({"choices": [{"finish_reason": finish}]})
            );
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .expect("plugin provider response");
        }
    });
    (endpoint, provider)
}

fn mock_plugin_write_provider() -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("loopback provider listener");
    let endpoint = format!(
        "http://{}/v1",
        listener.local_addr().expect("provider address")
    );
    listener
        .set_nonblocking(true)
        .expect("nonblocking provider listener");
    let provider = thread::spawn(move || {
        for index in 0..4 {
            let mut stream = until(|| match listener.accept() {
                Ok((stream, _)) => Some(stream),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => None,
                Err(error) => panic!("plugin approval provider accept failed: {error}"),
            });
            let completion = request(&mut stream);
            let tool_round = index % 2 == 0;
            let delta = if tool_round {
                let names: Vec<_> = completion["tools"]
                    .as_array()
                    .expect("Agent plugin tools")
                    .iter()
                    .filter_map(|tool| tool["function"]["name"].as_str())
                    .collect();
                assert!(names.contains(&"plugin_acme.approval__insert_marker"));
                json!({"tool_calls": [{"index": 0, "id": format!("write-call-{index}"), "type": "function",
                    "function": {
                        "name": "plugin_acme.approval__insert_marker",
                        "arguments": "{\"marker\":\"native-plugin-marker\"}"
                    }
                }]})
            } else {
                let tool_result = completion["messages"]
                    .as_array()
                    .expect("tool messages")
                    .iter()
                    .find(|message| message["role"] == "tool")
                    .and_then(|message| message["content"].as_str())
                    .expect("plugin result message");
                if index == 1 {
                    assert!(tool_result.contains("denied"), "{tool_result}");
                    json!({"content": "The plugin write was denied."})
                } else {
                    assert!(!tool_result.contains("was not executed"), "{tool_result}");
                    json!({"content": "The approved plugin write completed."})
                }
            };
            let finish = if tool_round { "tool_calls" } else { "stop" };
            let body = format!(
                "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                json!({"choices": [{"delta": delta}]}),
                json!({"choices": [{"finish_reason": finish}]})
            );
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .expect("plugin approval provider response");
        }
    });
    (endpoint, provider)
}
