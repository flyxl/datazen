//! Chat memory, diagnostics, MCP and workflow contracts.
use super::*;

use crate::ai_types::AiMessageRole;

/// Test decode helper: fails the test with the serde error instead of
/// silently defaulting (the wire round-trips must be exact).
fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

// ── The inline string-literal unions ──

#[test]
fn memory_modes_keep_the_react_literals() {
    let table = [
        (AiMemoryMode::Off, "off"),
        (AiMemoryMode::Ask, "ask"),
        (AiMemoryMode::Auto, "auto"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: AiMemoryMode = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(
            serde_json::to_value(parsed).ok(),
            Some(serde_json::json!(literal))
        );
    }
}

#[test]
fn memory_scopes_keep_the_react_literals() {
    // The seven-literal run filter, in the React union's order — no
    // `org` (that one belongs to `ai_types::AiMemoryScopeKind`).
    let table = [
        (AiMemoryScope::Organization, "organization"),
        (AiMemoryScope::User, "user"),
        (AiMemoryScope::Connection, "connection"),
        (AiMemoryScope::Database, "database"),
        (AiMemoryScope::Schema, "schema"),
        (AiMemoryScope::Table, "table"),
        (AiMemoryScope::Column, "column"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: AiMemoryScope = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(
            serde_json::to_value(parsed).ok(),
            Some(serde_json::json!(literal))
        );
    }
}

// ── T126 audit round: near-miss rejection pins ──
//
// The accept tables above only prove the seven/three React literals
// decode. They stay green while the union is *widened* — an extra
// variant (the T234 lesson: a widened literal table decodes its new
// spellings all the same). The React unions are closed, so the
// near-miss spellings must be pinned to *fail*.

/// The literal unions of `generateSql`/`sendChatMessage`
/// (`types.ts` 112/174: `'off' | 'ask' | 'auto'`) are closed at
/// three values: the plausible widen spellings must not decode.
/// Verified blind before this round: adding a variant survived
/// every existing test.
#[test]
fn memory_mode_rejects_the_widen_near_misses() {
    for near_miss in ["on", "always", "manual", "none", "off "] {
        let err = serde_json::from_value::<AiMemoryMode>(serde_json::json!(near_miss));
        assert!(err.is_err(), "AiMemoryMode decoded near-miss {near_miss:?}");
    }
    // The scope union's own literals must not leak into the mode
    // union either (the two enums share a param object).
    let err = serde_json::from_value::<AiMemoryMode>(serde_json::json!("organization"));
    assert!(err.is_err());
}

/// `types.ts` 113-120/175-182: the run scope union is the
/// **seven-literal subset without `org`** — the module docs name the
/// near-miss (`ai_types::AiMemoryScopeKind`'s eighth literal). A
/// variant copy-paste from that enum must be caught: `"org"` is the
/// one spelling the widened table would decode. Verified blind
/// before this round (the `Org` variant survived every test).
#[test]
fn memory_scope_rejects_the_widen_near_misses() {
    for near_miss in ["org", "db", "global", "workspace"] {
        let err = serde_json::from_value::<AiMemoryScope>(serde_json::json!(near_miss));
        assert!(
            err.is_err(),
            "AiMemoryScope decoded near-miss {near_miss:?}"
        );
    }
    // The mode union's literals must not leak into the scope union.
    let err = serde_json::from_value::<AiMemoryScope>(serde_json::json!("ask"));
    assert!(err.is_err());
}

/// `types/index.ts` 164: `StepStatus = 'success' | 'failed' |
/// 'skipped' | 'timed_out'`. Only `timed_out`/`failed` had wire
/// coverage before this round — a `Success` → `Succeeded` rename
/// survived every test (verified by mutation). This table pins all
/// four literals both ways, plus the widened-rename near-misses.
#[test]
fn step_statuses_keep_the_react_literals() {
    let table = [
        (StepStatus::Success, "success"),
        (StepStatus::Failed, "failed"),
        (StepStatus::Skipped, "skipped"),
        (StepStatus::TimedOut, "timed_out"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: StepStatus = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(
            serde_json::to_value(parsed).ok(),
            Some(serde_json::json!(literal))
        );
    }
}

#[test]
fn step_status_rejects_the_widen_near_misses() {
    for near_miss in [
        "timeout",   // the un-snaked spelling
        "timedout",  // the joined spelling
        "succeeded", // the rename drift of `Success`
        "running",
        "cancelled",
    ] {
        let err = serde_json::from_value::<StepStatus>(serde_json::json!(near_miss));
        assert!(err.is_err(), "StepStatus decoded near-miss {near_miss:?}");
    }
}

/// `types/index.ts` 513: `transport: 'stdio'` — a single-literal
/// union. Widening it (the web host's `'http'`, the classic `'sse'`)
/// or a case drift must not decode: verified blind before this
/// round (adding an `Sse` variant survived every test).
#[test]
fn mcp_server_transport_rejects_the_widen_near_misses() {
    for near_miss in ["sse", "http", "Stdio", "STDIO"] {
        let err = serde_json::from_value::<McpServerTransport>(serde_json::json!(near_miss));
        assert!(
            err.is_err(),
            "McpServerTransport decoded near-miss {near_miss:?}"
        );
    }
}

// ── T126 audit round: Option serde semantics ──

/// `types/index.ts` 430-433 `ConnectionSolution.command?: string` —
/// the module ruling's "missing key = None vs explicit null"
/// distinction: both spellings fold to `None`, and the serializer
/// drops the key either way (round-trips to the missing-key wire).
/// Without this pin a `#[serde(default)]` removal only breaks the
/// missing-key half, leaving the explicit-null half unpinned.
#[test]
fn wire_optionals_fold_explicit_null_like_a_missing_key() {
    let with_key = serde_json::json!({
        "diagnosis": "refused",
        "possibleCauses": [],
        "solutions": [
            { "description": "Start it.", "command": null }
        ],
        "category": "connect_refused"
    });
    let solution: ConnectionDiagnosis = decode(with_key.clone());
    assert_eq!(solution.solutions[0].command, None);
    // Null folds to None, and None skips — the explicit-null wire
    // round-trips to the missing-key spelling.
    let round = serde_json::to_value(&solution).unwrap();
    assert_eq!(
        round,
        serde_json::json!({
            "diagnosis": "refused",
            "possibleCauses": [],
            "solutions": [ { "description": "Start it." } ],
            "category": "connect_refused"
        })
    );
    assert_ne!(round, with_key);

    // The same fold for `McpServerConfig.enabledForAi?`
    // (`types/index.ts` 519) and `WorkflowListItem.scheduled?`
    // (backend-client workflow.ts 161): explicit null ≡ missing.
    let config: McpServerConfig = decode(serde_json::json!({
        "id": "srv-1", "name": "n", "transport": "stdio",
        "command": null, "enabled": true, "enabledForAi": null
    }));
    assert_eq!(config.command, None);
    assert_eq!(config.enabled_for_ai, None);
    let item: WorkflowListItem = decode(serde_json::json!({
        "id": "wf-1", "name": "n", "description": "d",
        "variables": [], "scheduled": null
    }));
    assert_eq!(item.scheduled, None);
}

/// `McpToolInfo.inputSchema` (`types/index.ts` 554) is **required**
/// in React (`Record<string, unknown>`, no `?`), but this mirror
/// decodes a missing key leniently via its explicit
/// `#[serde(default)]`: the pin locks the committed behavior — the
/// key may be absent on decode (folding to `Value::Null`), and the
/// serializer always emits the key (no skip annotation, so `Null`
/// serializes as `"inputSchema": null`). Removing the `default`
/// silently (verified surviving every test by mutation) would
/// change this contract unannounced.
#[test]
fn mcp_tool_input_schema_is_leniently_defaulted_when_absent() {
    let without_key = serde_json::json!({
        "serverId": "srv-1",
        "serverName": "filesystem",
        "toolName": "read_file",
        "qualifiedName": "mcp/srv-1/read_file"
    });
    let tool: McpToolInfo = decode(without_key);
    assert_eq!(tool.input_schema, serde_json::Value::Null);
    // The two annotation strategies side by side, pinned: the
    // `Option` half (`description`) **skips** its key when `None`
    // (its `skip_serializing_if`), while the defaulted `Value` half
    // (`input_schema`, no skip) always emits the key — `null` when
    // the default fired.
    let round = serde_json::to_value(&tool).unwrap();
    assert_eq!(
        round,
        serde_json::json!({
            "serverId": "srv-1",
            "serverName": "filesystem",
            "toolName": "read_file",
            "qualifiedName": "mcp/srv-1/read_file",
            "inputSchema": null
        })
    );
    assert!(!round.as_object().unwrap().contains_key("description"));
}

// ── T126 audit round: number-fold and container-choice pins ──

/// React `number` folds to unsigned integers on the wire mirrors
/// (`McpClientStatus.toolsCount` — `types/index.ts` 530;
/// `StepExecutionResult.executionTimeMs` / `WorkflowExecutionResult
/// .totalTimeMs` — workflow.ts 171/181). The fold is a decision,
/// not an accident: negative and fractional counts/times must be
/// rejected (a `f64`/`i64` fold would accept them).
#[test]
fn unsigned_number_folds_reject_negative_and_fractional() {
    let base = serde_json::json!({
        "serverId": "srv-1", "serverName": "n", "toolsCount": 1
    });
    let mut negative = base.clone();
    negative["toolsCount"] = serde_json::json!(-1);
    assert!(serde_json::from_value::<McpClientStatus>(negative).is_err());
    let mut fractional = base;
    fractional["toolsCount"] = serde_json::json!(1.5);
    assert!(serde_json::from_value::<McpClientStatus>(fractional).is_err());

    let step = serde_json::json!({
        "stepId": "s", "stepType": "query", "status": "success",
        "executionTimeMs": -5
    });
    assert!(serde_json::from_value::<StepExecutionResult>(step).is_err());
    let run = serde_json::json!({
        "success": true, "finalOutput": "", "steps": [],
        "totalTimeMs": -1
    });
    assert!(serde_json::from_value::<WorkflowExecutionResult>(run).is_err());
}

/// `McpServerConfig.env?: Record<string, string>`
/// (`types/index.ts` 516) takes `BTreeMap` — the deterministic
/// serialization rule the module docs inherit from `ai_types`
/// (contrasted with the store-internal `mcpServerErrors` taking
/// `HashMap`). A `HashMap` swap survives every round-trip (verified
/// by mutation — single-key wires cannot observe key order), so the
/// container choice is pinned as a type identity here, next to the
/// `mcp_server_errors` `HashMap` pin above.
#[test]
fn mcp_server_env_is_the_btreemap_wire_choice() {
    // Type identity first: the field is the deterministic-serialization
    // container the ai_types rule prescribes for wire `Record`s (the
    // store-internal `mcpServerErrors` is the HashMap counterpart).
    let config = McpServerConfig {
        id: "srv-1".to_owned(),
        name: "n".to_owned(),
        transport: McpServerTransport::Stdio,
        command: None,
        args: None,
        env: Some(BTreeMap::from([("NO_COLOR".to_owned(), "1".to_owned())])),
        enabled: true,
        enabled_for_ai: None,
    };
    let env: std::collections::BTreeMap<String, String> = config.env.clone().unwrap();
    assert_eq!(env.get("NO_COLOR").map(String::as_str), Some("1"));
    // Deterministic order on the wire: a two-key env serializes its
    // keys sorted, whatever the insertion order was (a HashMap swap
    // here survives every round-trip — verified by mutation).
    let mut sorted_env = BTreeMap::new();
    sorted_env.insert("Z".to_owned(), "z".to_owned());
    sorted_env.insert("A".to_owned(), "a".to_owned());
    let config = McpServerConfig {
        env: Some(sorted_env),
        ..config
    };
    let wire = serde_json::to_value(&config).unwrap();
    let keys: Vec<&str> = wire["env"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys, vec!["A", "Z"]);
}

/// Shared contracts must remain available through the public API.
#[test]
fn the_crate_root_re_exports_every_module_name() {
    let _: crate::AiMemoryMode = crate::AiMemoryMode::Off;
    let _: crate::AiMemoryScope = crate::AiMemoryScope::Organization;
    let _: crate::ConnectionDiagnosis = crate::ConnectionDiagnosis {
        diagnosis: String::new(),
        possible_causes: Vec::new(),
        solutions: Vec::new(),
        category: String::new(),
    };
    let _: crate::ConnectionSolution = crate::ConnectionSolution {
        description: String::new(),
        command: None,
    };
    let _: crate::QueryAnalysis = crate::QueryAnalysis {
        summary: String::new(),
        categories: Vec::new(),
        insights: Vec::new(),
        frequent_tables: Vec::new(),
        recommendations: Vec::new(),
    };
    let _: crate::QueryCategory = crate::QueryCategory {
        name: String::new(),
        count: 0,
        examples: Vec::new(),
    };
    let _: crate::McpServerConfig = crate::McpServerConfig {
        id: String::new(),
        name: String::new(),
        transport: crate::McpServerTransport::Stdio,
        command: None,
        args: None,
        env: None,
        enabled: true,
        enabled_for_ai: None,
    };
    let _: crate::McpClientStatus = crate::McpClientStatus {
        server_id: String::new(),
        server_name: String::new(),
        tools_count: 0,
    };
    let _: crate::McpToolInfo = crate::McpToolInfo {
        server_id: String::new(),
        server_name: String::new(),
        tool_name: String::new(),
        qualified_name: String::new(),
        description: None,
        input_schema: serde_json::Value::Null,
    };
    let _: crate::WorkflowListItem = crate::WorkflowListItem {
        id: String::new(),
        name: String::new(),
        description: String::new(),
        variables: Vec::new(),
        scheduled: None,
    };
    let _: crate::WorkflowVariable = crate::WorkflowVariable {
        name: String::new(),
        r#type: String::new(),
        description: String::new(),
        required: None,
        default: None,
    };
    let _: crate::WorkflowExecutionResult = crate::WorkflowExecutionResult {
        success: true,
        final_output: String::new(),
        steps: Vec::new(),
        total_time_ms: 0,
        error: None,
    };
    let _: crate::StepExecutionResult = crate::StepExecutionResult {
        step_id: String::new(),
        step_type: String::new(),
        status: crate::StepStatus::Success,
        result: None,
        execution_time_ms: 0,
        error: None,
        connection_name: None,
        sql_executed: None,
    };
    // The action param structs + the teardown alias.
    // The React tail's two message re-exports ride the root through
    // `ai_types` (already re-exported there); the module-level `pub
    // use` this file adds is the direct counterpart.
    let _: Option<crate::AiChatMessage> = None;
    let _: Option<crate::AiChatSession> = None;
}

// ── Lean mirrors: wire round-trips (field names + camelCase pins) ──

#[test]
fn connection_diagnosis_round_trips_the_react_wire() {
    let wire = serde_json::json!({
        "diagnosis": "The connection was refused.",
        "possibleCauses": ["The server is not listening."],
        "solutions": [
            { "description": "Start the server.", "command": "systemctl start postgresql" },
            { "description": "Check the firewall." }
        ],
        "category": "connect_refused"
    });
    let diagnosis: ConnectionDiagnosis = decode(wire.clone());
    assert_eq!(diagnosis.category, "connect_refused");
    assert_eq!(diagnosis.solutions.len(), 2);
    assert_eq!(diagnosis.solutions[1].command, None);
    assert_eq!(serde_json::to_value(&diagnosis).ok(), Some(wire));
}

#[test]
fn query_analysis_round_trips_the_react_wire() {
    let wire = serde_json::json!({
        "summary": "Read-heavy workload.",
        "categories": [
            { "name": "point lookups", "count": 12, "examples": ["select * from t where id = ?"] }
        ],
        "insights": ["Missing index on t.id."],
        "frequentTables": ["t"],
        "recommendations": ["Add the index."]
    });
    let analysis: QueryAnalysis = decode(wire.clone());
    assert_eq!(analysis.categories[0].count, 12);
    assert_eq!(serde_json::to_value(&analysis).ok(), Some(wire));
}

#[test]
fn mcp_server_config_round_trips_the_react_wire() {
    let wire = serde_json::json!({
        "id": "srv-1",
        "name": "filesystem",
        "transport": "stdio",
        "command": "npx",
        "args": ["-y", "@modelcontextprotocol/server-filesystem", "/tmp"],
        "env": { "NO_COLOR": "1" },
        "enabled": true
    });
    let config: McpServerConfig = decode(wire.clone());
    assert_eq!(config.transport, McpServerTransport::Stdio);
    assert_eq!(config.transport.as_str(), "stdio");
    assert_eq!(config.enabled_for_ai, None);
    assert_eq!(
        config
            .env
            .as_ref()
            .and_then(|env| env.get("NO_COLOR"))
            .map(String::as_str),
        Some("1")
    );
    assert_eq!(serde_json::to_value(&config).ok(), Some(wire));
}

#[test]
fn mcp_client_status_and_tool_info_round_trip_the_react_wire() {
    let status: McpClientStatus = decode(serde_json::json!({
        "serverId": "srv-1",
        "serverName": "filesystem",
        "toolsCount": 2
    }));
    assert_eq!(status.tools_count, 2);
    assert_eq!(
        serde_json::to_value(&status).ok(),
        Some(serde_json::json!({
            "serverId": "srv-1",
            "serverName": "filesystem",
            "toolsCount": 2
        }))
    );

    let wire = serde_json::json!({
        "serverId": "srv-1",
        "serverName": "filesystem",
        "toolName": "read_file",
        "qualifiedName": "mcp/srv-1/read_file",
        "description": "Reads a file.",
        "inputSchema": { "type": "object", "properties": {} }
    });
    let tool: McpToolInfo = decode(wire.clone());
    assert_eq!(tool.qualified_name, "mcp/srv-1/read_file");
    assert_eq!(serde_json::to_value(&tool).ok(), Some(wire));
}

#[test]
fn workflow_list_item_round_trips_the_react_wire() {
    let wire = serde_json::json!({
        "id": "wf-1",
        "name": "Nightly cleanup",
        "description": "Deletes stale rows.",
        "variables": [
            {
                "name": "days",
                "type": "number",
                "description": "Retention window",
                "required": true,
                "default": 30
            }
        ],
        "scheduled": true
    });
    let item: WorkflowListItem = decode(wire.clone());
    assert_eq!(item.variables[0].r#type, "number");
    assert_eq!(item.variables[0].default, Some(serde_json::json!(30)));
    assert_eq!(serde_json::to_value(&item).ok(), Some(wire));
}

#[test]
fn workflow_execution_result_round_trips_the_react_wire() {
    let wire = serde_json::json!({
        "success": false,
        "finalOutput": "",
        "steps": [
            {
                "stepId": "step-1",
                "stepType": "query",
                "status": "timed_out",
                "executionTimeMs": 8000
            },
            {
                "stepId": "step-2",
                "stepType": "query",
                "status": "failed",
                "result": { "rows": 0 },
                "executionTimeMs": 12,
                "error": "syntax error",
                "connectionName": "prod",
                "sqlExecuted": "delete from t"
            }
        ],
        "totalTimeMs": 8012,
        "error": "step-1 timed out"
    });
    let result: WorkflowExecutionResult = decode(wire.clone());
    assert_eq!(result.steps[0].status, StepStatus::TimedOut);
    assert_eq!(result.steps[0].status.as_str(), "timed_out");
    assert_eq!(result.steps[1].status, StepStatus::Failed);
    assert_eq!(result.steps[1].connection_name.as_deref(), Some("prod"));
    assert_eq!(
        result.steps[1].sql_executed.as_deref(),
        Some("delete from t")
    );
    assert_eq!(serde_json::to_value(&result).ok(), Some(wire));
}

// ── The tail re-exports ──

/// The React tail re-export keeps the message types importable from
/// the aiStore path; the Rust spelling is this module's `pub use`
/// (both names resolve here, and the crate root carries them from
/// `ai_types`).
#[test]
fn the_tail_re_exports_resolve_from_this_module_path() {
    let message: AiChatMessage = AiChatMessage::new(AiMessageRole::User, "hi");
    assert_eq!(message.content, "hi");
    let session: AiChatSession = AiChatSession::default();
    assert!(session.messages.is_empty());
}

#[test]
fn chat_memory_scope_defaults_to_user() {
    assert_eq!(AiMemoryScope::default(), AiMemoryScope::User);
}
