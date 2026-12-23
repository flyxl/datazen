//! Loopback provider fixture for Native Agent database-tool regression.

use super::{request, until};
use serde_json::json;
use std::{io::Write, net::TcpListener, thread};

pub(super) fn mock_readonly_agent_provider() -> (String, thread::JoinHandle<()>) {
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
            let delta = match index {
                0 => {
                    let system = request["messages"][0]["content"]
                        .as_str()
                        .unwrap_or_default();
                    assert!(system.contains("Database tools are enabled per request."));
                    assert!(system.contains("If `query_readonly` is included"));
                    assert!(!system.contains("These tools cannot execute SQL"));
                    assert!(system.contains("query_readonly"));
                    assert!(system.contains("only call tools present in that list"));
                    let tools = request["tools"].as_array().unwrap();
                    let names: Vec<_> = tools
                        .iter()
                        .filter_map(|tool| tool["function"]["name"].as_str())
                        .collect();
                    assert!(names.contains(&"query_readonly"));
                    assert!(names.contains(&"sample_rows"));
                    assert!(!names.contains(&"propose_write"));
                    json!({"tool_calls": [{"index": 0, "id": "readonly-call", "type": "function",
                        "function": { "name": "query_readonly", "arguments": json!({
                            "connection_id": "other-connection", "sql": "SELECT label FROM events", "limit": 5
                        }).to_string() }
                    }]})
                }
                1 => {
                    assert!(request["messages"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|message| {
                            message["role"] == "tool"
                                && message["content"].as_str().is_some_and(|content| {
                                    content.contains("active query connection")
                                })
                        }));
                    json!({"tool_calls": [{"index": 0, "id": "readonly-call-bound", "type": "function",
                        "function": { "name": "query_readonly", "arguments": json!({
                            "connection_id": "agent-readonly", "sql": "SELECT label FROM events", "limit": 5
                        }).to_string() }
                    }]})
                }
                2 => {
                    assert!(
                        request["messages"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|message| {
                                message["role"] == "tool"
                                    && message["content"].as_str().is_some_and(|content| {
                                        content.contains("agent-read-marker")
                                    })
                            }),
                        "tool result did not reach the provider: {}",
                        serde_json::to_string(&request["messages"]).unwrap()
                    );
                    json!({"tool_calls": [{"index": 0, "id": "write-block-call", "type": "function",
                        "function": { "name": "query_readonly", "arguments": json!({
                            "connection_id": "agent-readonly",
                            "sql": "INSERT INTO events(label) VALUES ('agent-write-marker')"
                        }).to_string() }
                    }]})
                }
                _ => {
                    assert!(request["messages"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|message| {
                            message["role"] == "tool"
                                && message["content"].as_str().is_some_and(|content| {
                                    content.contains("read-only") && content.contains("not allowed")
                                })
                        }));
                    json!({"content": "Read-only inspection complete."})
                }
            };
            let finish = if index < 3 { "tool_calls" } else { "stop" };
            let body = format!(
                "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                json!({"choices": [{"delta": delta}]}),
                json!({"choices": [{"finish_reason": finish}]})
            );
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
        }
    });
    (endpoint, provider)
}
