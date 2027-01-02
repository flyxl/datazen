use super::*;

use crate::ai_types::AiMessageRole;

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}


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


#[test]
fn memory_mode_rejects_the_widen_near_misses() {
    for near_miss in ["on", "always", "manual", "none", "off "] {
        let err = serde_json::from_value::<AiMemoryMode>(serde_json::json!(near_miss));
        assert!(err.is_err(), "AiMemoryMode decoded near-miss {near_miss:?}");
    }
    let err = serde_json::from_value::<AiMemoryMode>(serde_json::json!("organization"));
    assert!(err.is_err());
}

#[test]
fn memory_scope_rejects_the_widen_near_misses() {
    for near_miss in ["org", "db", "global", "workspace"] {
        let err = serde_json::from_value::<AiMemoryScope>(serde_json::json!(near_miss));
        assert!(
            err.is_err(),
            "AiMemoryScope decoded near-miss {near_miss:?}"
        );
    }
    let err = serde_json::from_value::<AiMemoryScope>(serde_json::json!("ask"));
    assert!(err.is_err());
}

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
        "timeout",
        "timedout",
        "succeeded",
        "running",
        "cancelled",
    ] {
        let err = serde_json::from_value::<StepStatus>(serde_json::json!(near_miss));
        assert!(err.is_err(), "StepStatus decoded near-miss {near_miss:?}");
    }
}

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

#[test]
fn mcp_server_env_is_the_btreemap_wire_choice() {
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
    let _: Option<crate::AiChatMessage> = None;
    let _: Option<crate::AiChatSession> = None;
}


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
