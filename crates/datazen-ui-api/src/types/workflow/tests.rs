use super::*;

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

fn encode<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or_else(|error| panic!("wire encode failed: {error}"))
}

#[test]
fn the_workflow_unions_keep_their_literals() {
    let step_types = [
        (WorkflowStepType::Query, "query"),
        (WorkflowStepType::Command, "command"),
        (WorkflowStepType::Ai, "ai"),
        (WorkflowStepType::Condition, "condition"),
        (WorkflowStepType::Foreach, "foreach"),
        (WorkflowStepType::Merge, "merge"),
        (WorkflowStepType::Transform, "transform"),
    ];
    for (value, literal) in step_types {
        assert_eq!(value.as_str(), literal);
        let parsed: WorkflowStepType = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
    let strategies = [
        (ErrorHandlingStrategy::Abort, "abort"),
        (ErrorHandlingStrategy::Skip, "skip"),
        (ErrorHandlingStrategy::Fallback, "fallback"),
    ];
    for (value, literal) in strategies {
        assert_eq!(value.as_str(), literal);
        let parsed: ErrorHandlingStrategy = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
    let block_types = [
        (WorkflowBlockType::SessionBlock, "sessionBlock"),
        (WorkflowBlockType::TransactionBlock, "transactionBlock"),
    ];
    for (value, literal) in block_types {
        assert_eq!(value.as_str(), literal);
        let parsed: WorkflowBlockType = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
    let visibilities = [
        (WorkflowVisibility::User, "user"),
        (WorkflowVisibility::DashboardHidden, "dashboardHidden"),
    ];
    for (value, literal) in visibilities {
        assert_eq!(value.as_str(), literal);
        let parsed: WorkflowVisibility = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn a_step_keeps_its_flat_keyword_wire() {
    let step = WorkflowStep {
        r#type: WorkflowStepType::Condition,
        id: "s1".into(),
        sql: None,
        connection: None,
        database: None,
        command: None,
        input: None,
        prompt: None,
        timeout_secs: Some(60),
        on_error: Some(ErrorHandlingConfig {
            strategy: ErrorHandlingStrategy::Skip,
            fallback_steps: None,
        }),
        r#if: Some("rows > 0".into()),
        then_steps: Some(vec![WorkflowStep {
            r#type: WorkflowStepType::Query,
            id: "s2".into(),
            sql: Some("SELECT 1".into()),
            connection: None,
            database: None,
            command: None,
            input: None,
            prompt: None,
            timeout_secs: None,
            on_error: None,
            r#if: None,
            then_steps: None,
            else_steps: None,
            items: None,
            as_var: None,
            steps: None,
            max_iterations: None,
            sources: None,
            columns: None,
            from: None,
            add_columns: None,
            filter: None,
            sort_by: None,
            offset: None,
            limit: Some(10),
        }]),
        else_steps: None,
        items: None,
        as_var: None,
        steps: None,
        max_iterations: None,
        sources: None,
        columns: None,
        from: None,
        add_columns: None,
        filter: None,
        sort_by: None,
        offset: None,
        limit: None,
    };
    let wire = encode(&step);
    // The TS/SQL keywords keep their exact wire keys.
    assert_eq!(wire["type"], "condition");
    assert_eq!(wire["if"], "rows > 0");
    assert_eq!(wire["thenSteps"][0]["limit"], 10);
    // Plain `?:` legs stay absent.
    assert!(wire.get("sql").is_none());
    assert!(wire.get("asVar").is_none());
    let back: WorkflowStep = decode(wire);
    assert_eq!(back, step);
}

#[test]
fn the_schedule_reads_both_wire_spellings_and_reemits_the_snake_key() {
    let schedule = WorkflowSchedule {
        enabled: true,
        interval_secs: Some(3600),
    };
    let wire = encode(&schedule);
    assert_eq!(wire["interval_secs"], 3600);
    assert!(wire.get("intervalSecs").is_none());
    let back: WorkflowSchedule = decode(wire);
    assert_eq!(back, schedule);
    // The legacy camel key decodes into the same field.
    let legacy: WorkflowSchedule =
        decode(serde_json::json!({ "enabled": false, "intervalSecs": 30 }));
    assert_eq!(legacy.interval_secs, Some(30));
}

#[test]
fn a_definition_round_trips_its_blocks_and_output() {
    let definition = WorkflowDefinition {
        id: "wf-1".into(),
        name: "Nightly rollup".into(),
        description: "Aggregates yesterday".into(),
        version: Some("2".into()),
        author: None,
        variables: vec![WorkflowVariable {
            name: "date".into(),
            r#type: "string".into(),
            description: "The run date".into(),
            required: Some(true),
            default: None,
        }],
        connection: Some("c1".into()),
        database: Some("app".into()),
        steps: vec![WorkflowStep {
            r#type: WorkflowStepType::Query,
            id: "q1".into(),
            sql: Some("SELECT now()".into()),
            connection: None,
            database: None,
            command: None,
            input: None,
            prompt: None,
            timeout_secs: None,
            on_error: None,
            r#if: None,
            then_steps: None,
            else_steps: None,
            items: None,
            as_var: None,
            steps: None,
            max_iterations: None,
            sources: None,
            columns: None,
            from: None,
            add_columns: None,
            filter: None,
            sort_by: None,
            offset: None,
            limit: None,
        }],
        blocks: Some(vec![WorkflowBlock {
            id: "b1".into(),
            r#type: WorkflowBlockType::TransactionBlock,
            connection: None,
            database: None,
            parallel: Some(true),
            steps: Vec::new(),
            retry: Some(WorkflowBlockRetry { block: 0 }),
        }]),
        output: Some(WorkflowOutput {
            format: "csv".into(),
            template: None,
        }),
        timeout_secs: Some(300),
        error_handling: None,
        schedule: Some(WorkflowSchedule {
            enabled: false,
            interval_secs: None,
        }),
        visibility: Some(WorkflowVisibility::DashboardHidden),
    };
    let wire = encode(&definition);
    assert_eq!(wire["blocks"][0]["type"], "transactionBlock");
    assert_eq!(wire["blocks"][0]["retry"]["block"], 0);
    assert_eq!(wire["visibility"], "dashboardHidden");
    let back: WorkflowDefinition = decode(wire);
    assert_eq!(back, definition);
}

#[test]
fn the_request_bags_keep_their_verbatim_field_names() {
    // `WorkflowSaveRequest` nests the definition under `workflow`.
    let save = WorkflowSaveRequest {
        workflow: WorkflowDefinition {
            id: "wf-2".into(),
            name: "Empty".into(),
            description: String::new(),
            version: None,
            author: None,
            variables: Vec::new(),
            connection: None,
            database: None,
            steps: Vec::new(),
            blocks: None,
            output: None,
            timeout_secs: None,
            error_handling: None,
            schedule: None,
            visibility: None,
        },
    };
    assert_eq!(encode(&save)["workflow"]["name"], "Empty");

    // `WorkflowRunGetRequest` keeps the desktop bag's `historyId`.
    let get = WorkflowRunGetRequest {
        history_id: "h-1".into(),
    };
    assert_eq!(encode(&get)["historyId"], "h-1");

    // `WorkflowRunsListRequest`'s null/omission equivalence.
    let null_filter: WorkflowRunsListRequest = decode(serde_json::json!({ "workflowId": null }));
    assert_eq!(null_filter.workflow_id, None);
    let absent: WorkflowRunsListRequest = decode(serde_json::json!({}));
    assert_eq!(absent.workflow_id, None);
    let present = WorkflowRunsListRequest {
        workflow_id: Some("wf-1".into()),
    };
    assert_eq!(encode(&present)["workflowId"], "wf-1");
}

#[test]
fn a_run_record_carries_the_store_result_shape() {
    let record = WorkflowRunRecord {
        id: "r-1".into(),
        workflow_id: "wf-1".into(),
        workflow_name: "Nightly rollup".into(),
        variables: {
            let mut map = BTreeMap::new();
            map.insert("date".into(), serde_json::json!("2026-11-20"));
            map
        },
        result: Arc::new(WorkflowExecutionResult {
            success: true,
            final_output: "ok".into(),
            steps: Vec::new(),
            total_time_ms: 42,
            error: None,
        }),
        created_at: "2026-11-20T04:00:00Z".into(),
    };
    // Read and write the pre-existing bytes without a wrapper or alias in JSON.
    let stored = concat!(
        r#"{"id":"r-1","workflowId":"wf-1","workflowName":"Nightly rollup","#,
        r#""variables":{"date":"2026-11-20"},"result":{"success":true,"finalOutput":"ok","#,
        r#""steps":[],"totalTimeMs":42},"createdAt":"2026-11-20T04:00:00Z"}"#,
    );
    let disk: WorkflowRunRecord = serde_json::from_str(stored).unwrap();
    assert_eq!(disk, record);
    assert_eq!(serde_json::to_string(&record).unwrap(), stored);
    assert!(Arc::ptr_eq(&record.result, &record.clone().result));

    let wire = encode(&record);
    assert_eq!(wire["workflowName"], "Nightly rollup");
    assert_eq!(wire["result"]["finalOutput"], "ok");
    assert_eq!(wire["variables"]["date"], "2026-11-20");
    let back: WorkflowRunRecord = decode(wire);
    assert_eq!(back, record);

    // The list projection stays payload-free.
    let item = WorkflowRunListItem {
        id: "r-1".into(),
        workflow_id: "wf-1".into(),
        workflow_name: "Nightly rollup".into(),
        success: true,
        total_time_ms: 42,
        created_at: "2026-11-20T04:00:00Z".into(),
    };
    assert_eq!(encode(&item).as_object().map(|o| o.len()), Some(6));
}
