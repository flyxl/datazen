use super::*;

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

fn encode<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or_else(|error| panic!("wire encode failed: {error}"))
}

#[test]
fn the_mcp_unions_keep_their_literals() {
    let transports = [
        (McpHttpTransport::Http, "http"),
        (McpHttpTransport::None, "none"),
    ];
    for (value, literal) in transports {
        assert_eq!(value.as_str(), literal);
        let parsed: McpHttpTransport = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
    let decisions = [
        (McpApprovalDecision::AllowOnce, "allow_once"),
        (McpApprovalDecision::Deny, "deny"),
        (McpApprovalDecision::Cancel, "cancel"),
        (McpApprovalDecision::Timeout, "timeout"),
    ];
    for (value, literal) in decisions {
        assert_eq!(value.as_str(), literal);
        let parsed: McpApprovalDecision = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
    let audit = [
        (McpAuditDecision::Allow, "allow"),
        (McpAuditDecision::Deny, "deny"),
        (McpAuditDecision::Timeout, "timeout"),
        (McpAuditDecision::Cancel, "cancel"),
        (McpAuditDecision::Read, "read"),
    ];
    for (value, literal) in audit {
        assert_eq!(value.as_str(), literal);
        let parsed: McpAuditDecision = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn the_http_status_keeps_the_null_and_absent_families_apart() {
    let status = McpHttpStatus {
        running: true,
        enabled: true,
        transport: McpHttpTransport::Http,
        url: None,
        port: None,
        configured_port: 0,
        token_last4: None,
        token_configured: true,
        token: None,
    };
    let wire = encode(&status);
    // `?: T | null` legs keep explicit nulls…
    assert_eq!(wire["url"], serde_json::Value::Null);
    assert_eq!(wire["port"], serde_json::Value::Null);
    assert_eq!(wire["tokenLast4"], serde_json::Value::Null);
    // …while the plain `?:` token leg stays absent (the token never
    // rides a status poll).
    assert!(wire.get("token").is_none());
    let back: McpHttpStatus = decode(wire);
    assert_eq!(back, status);

    // The minted-token response carries the token once, with the last-4.
    let minted = McpHttpStatus {
        url: Some("http://127.0.0.1:39187/mcp".into()),
        port: Some(39187),
        token_last4: Some("9f2c".into()),
        token: Some("dz_mcp_9f2c…".into()),
        ..status
    };
    let wire = encode(&minted);
    assert_eq!(wire["token"], "dz_mcp_9f2c…");
    assert_eq!(wire["tokenLast4"], "9f2c");
    // The stopped listener says `none`.
    let stopped: McpHttpStatus = decode(serde_json::json!({
        "running": false,
        "enabled": false,
        "transport": "none",
        "configuredPort": 0,
        "tokenConfigured": false
    }));
    assert_eq!(stopped.transport, McpHttpTransport::None);
}

#[test]
fn an_approval_request_round_trips_its_scope_and_expiry() {
    let request = McpApprovalRequest {
        request_id: "req-1".into(),
        tool: "sql_query".into(),
        connection_id: Some("c1".into()),
        database: Some("app".into()),
        namespace: None,
        sql: Some("SELECT * FROM users".into()),
        arguments: {
            let mut map = serde_json::Map::new();
            map.insert("limit".into(), serde_json::json!(10));
            map
        },
        created_at: "2026-11-20T04:00:00Z".into(),
        expires_at: "2026-11-20T04:01:00Z".into(),
        timeout_ms: 60_000,
    };
    let wire = encode(&request);
    assert_eq!(wire["tool"], "sql_query");
    assert_eq!(wire["arguments"]["limit"], 10);
    assert_eq!(wire["timeoutMs"], 60_000);
    // The absent namespace keeps its explicit null.
    assert_eq!(wire["namespace"], serde_json::Value::Null);
    let back: McpApprovalRequest = decode(wire);
    assert_eq!(back, request);
}

#[test]
fn an_audit_record_round_trips() {
    let record = McpAuditRecord {
        id: "audit-1".into(),
        organization_id: "org".into(),
        principal_id: "user".into(),
        connection_id: None,
        database_name: None,
        namespace: None,
        tool: "fs_read".into(),
        decision: McpAuditDecision::Read,
        row_count: None,
        reason: None,
        index: Some(7),
        request_id: None,
        created_at: "2026-11-20T04:00:00Z".into(),
    };
    let wire = encode(&record);
    assert_eq!(wire["decision"], "read");
    assert_eq!(wire["index"], 7);
    // The scope legs keep explicit nulls.
    assert_eq!(wire["connectionId"], serde_json::Value::Null);
    assert_eq!(wire["reason"], serde_json::Value::Null);
    let back: McpAuditRecord = decode(wire);
    assert_eq!(back, record);
}

#[test]
fn server_id_validation_mirrors_the_rust_kernel_rule() {
    // `^[a-zA-Z0-9_-]+$` — one or more of alphanumerics, `-`, `_`.
    for valid in ["fs", "Postgres_92", "tool-1", "A_b-C9"] {
        assert!(is_valid_mcp_server_id(valid), "{valid:?} must be valid");
    }
    // Empty, whitespace, other punctuation and non-ASCII all fail.
    for invalid in ["", " ", "a b", "a/b", "a.b", "中文", "a!"] {
        assert!(
            !is_valid_mcp_server_id(invalid),
            "{invalid:?} must be invalid"
        );
    }
}
