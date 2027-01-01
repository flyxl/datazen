use super::{
    confirm_workflow_tool, selected_workflow_tools, workflow_approval_payload, workflow_supported,
    workflow_target_matches,
};
use crate::native_approval_bridge::ApprovalBridge;
use datazen::ai::application::tool_bridge::{parse_and_validate_arguments, BridgeToolDecision};
use datazen::workflow::domain::model::{
    WorkflowBlock, WorkflowDefinition, WorkflowStep, WorkflowVariable,
};
use datazen_ui_api::NativeQueryDatabase;
use serde_json::json;
use std::collections::HashSet;
use tokio_util::sync::CancellationToken;

fn target() -> NativeQueryDatabase {
    NativeQueryDatabase {
        connection_id: "isolated-connection".into(),
        database: "isolated-db".into(),
    }
}

fn workflow(id: &str, steps: Vec<WorkflowStep>) -> WorkflowDefinition {
    WorkflowDefinition {
        id: id.into(),
        name: format!("Workflow {id}"),
        description: String::new(),
        version: None,
        author: None,
        variables: Vec::new(),
        connection: None,
        database: None,
        steps,
        blocks: Vec::new(),
        output: None,
        timeout_secs: None,
        error_handling: None,
        schedule: None,
        visibility: Default::default(),
    }
}

fn query(connection: Option<&str>, database: Option<&str>) -> WorkflowStep {
    WorkflowStep::Query {
        id: "read".into(),
        sql: "SELECT 1".into(),
        connection: connection.map(str::to_owned),
        database: database.map(str::to_owned),
        timeout_secs: None,
        on_error: None,
    }
}

#[test]
fn only_selected_unique_workflows_for_the_active_database_are_exposed() {
    let visible = vec![
        workflow("selected", vec![query(None, None)]),
        workflow("unselected", vec![query(None, None)]),
        workflow("cross-target", vec![query(None, Some("other-db"))]),
        workflow("duplicate", vec![query(None, None)]),
        workflow("duplicate", vec![query(None, None)]),
    ];
    let selected = HashSet::from([
        "selected".to_owned(),
        "cross-target".to_owned(),
        "duplicate".to_owned(),
    ]);
    let tools = selected_workflow_tools(visible, &selected, &target());
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, "workflow_selected");
}

#[test]
fn nested_cross_target_steps_and_unsupported_steps_fail_closed() {
    let target = target();
    let cross_target = workflow(
        "nested-cross-target",
        vec![WorkflowStep::Condition {
            id: "branch".into(),
            expr: "true".into(),
            then_steps: vec![query(Some("other-connection"), None)],
            else_steps: None,
        }],
    );
    assert!(!workflow_target_matches(&cross_target, &target));

    let mut blocked = workflow("blocks", vec![query(None, None)]);
    blocked.blocks.push(WorkflowBlock {
        id: "not-supported".into(),
        kind: datazen::workflow::domain::model::BlockKind::SessionBlock,
        connection: None,
        database: None,
        parallel: false,
        steps: vec![query(None, None)],
        retry: None,
    });
    assert!(!workflow_supported(&blocked));

    let ai_step = workflow(
        "ai-step",
        vec![WorkflowStep::Ai {
            id: "summarize".into(),
            prompt: "summarize".into(),
            timeout_secs: None,
            on_error: None,
        }],
    );
    assert!(!workflow_supported(&ai_step));
}

#[test]
fn workflow_variables_are_checked_against_the_declared_schema() {
    let mut workflow = workflow("schema", vec![query(None, None)]);
    workflow.variables.push(WorkflowVariable {
        name: "limit".into(),
        var_type: "integer".into(),
        description: String::new(),
        required: Some(true),
        default: None,
    });
    let schema = datazen::ai::application::tool_bridge::workflow_input_schema(&workflow.variables);
    assert_eq!(
        parse_and_validate_arguments(r#"{"limit":5}"#, &schema),
        Ok(json!({ "limit": 5 }))
    );
    assert!(parse_and_validate_arguments(r#"{"limit":"5"}"#, &schema).is_err());
    assert!(parse_and_validate_arguments(r#"{"limit":5,"extra":1}"#, &schema).is_err());
}

#[tokio::test]
async fn approval_reuses_native_dialog_with_redacted_exact_workflow_plan() {
    use datazen_ui_api::native_approvals::{ApprovalDecision, ApprovalEvent, NativeApprovalPort};
    use datazen_ui_api::McpApprovalDecision;

    let variables = json!({"credential": "synthetic-secret", "limit": 1});
    let definition = workflow(
        "destructive-fixture",
        vec![WorkflowStep::Query {
            id: "delete-fixture".into(),
            sql: "DELETE FROM fixture WHERE id = 7".into(),
            connection: None,
            database: None,
            timeout_secs: None,
            on_error: None,
        }],
    );
    let payload = workflow_approval_payload(&definition, &variables)
        .expect("bounded Native workflow review payload");

    let approvals = ApprovalBridge::default();
    let mut presenter = approvals.clone();
    let cancel = CancellationToken::new();
    let caller = approvals.clone();
    let target = target();
    let arguments = payload.clone();
    let pending = tokio::spawn(async move {
        confirm_workflow_tool(
            &caller,
            &cancel,
            "turn-1",
            "workflow_destructive-fixture",
            &arguments,
            &target,
        )
        .await
    });

    let request = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            if let Some(ApprovalEvent::McpRequested(request)) =
                presenter.poll_approvals().into_iter().next()
            {
                break request;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("approval request is presented");
    assert_eq!(request.tool, "workflow_destructive-fixture");
    assert_eq!(
        request.connection_id.as_deref(),
        Some("isolated-connection")
    );
    assert_eq!(request.database.as_deref(), Some("isolated-db"));
    assert_eq!(
        request.arguments["workflow"]["steps"][0]["sql"],
        "DELETE FROM fixture WHERE id = 7"
    );
    assert_eq!(request.arguments["variables"]["credential"], "[REDACTED]");

    let decision = presenter.submit_decision(ApprovalDecision::Mcp {
        request_id: request.request_id,
        decision: McpApprovalDecision::AllowOnce,
    });
    assert!(decision.is_ok(), "one-time approval is accepted");
    assert_eq!(
        pending.await.expect("approval completes"),
        BridgeToolDecision::Allow
    );
}

#[test]
fn one_native_projection_moves_the_core_rows_after_encoding_the_original_wire() {
    use crate::live::share_native_workflow_report;
    use datazen::workflow::domain::model::{
        StepExecutionResult, StepStatus, WorkflowExecutionResult,
    };
    use datazen_ui_api::StepStatus as NativeStatus;

    let source = WorkflowExecutionResult {
        success: false,
        final_output: "fixture output".into(),
        steps: [
            StepStatus::Success,
            StepStatus::Failed,
            StepStatus::Skipped,
            StepStatus::TimedOut,
        ]
        .into_iter()
        .enumerate()
        .map(|(index, status)| StepExecutionResult {
            step_id: format!("step-{index}"),
            step_type: "query".into(),
            status,
            result: (index == 0)
                .then(|| json!({"rows": [[9007199254740993u64, "合成", "", null]]})),
            execution_time_ms: 4,
            error: (index == 1).then(|| "fixture failure".to_owned()),
            connection_name: (index == 0).then(|| "isolated SQLite".to_owned()),
            sql_executed: Some("SELECT n, label, empty, missing FROM fixture".into()),
        })
        .collect(),
        total_time_ms: 16,
        error: Some("fixture failure".into()),
    };
    let encoded = serde_json::to_string(&source).unwrap();
    let rows = source.steps[0].result.as_ref().unwrap()["rows"]
        .as_array()
        .unwrap()
        .as_ptr();
    let native = share_native_workflow_report(source);
    assert_eq!(
        native.steps[0].result.as_ref().unwrap()["rows"]
            .as_array()
            .unwrap()
            .as_ptr(),
        rows
    );
    assert_eq!(
        native
            .steps
            .iter()
            .map(|step| step.status)
            .collect::<Vec<_>>(),
        [
            NativeStatus::Success,
            NativeStatus::Failed,
            NativeStatus::Skipped,
            NativeStatus::TimedOut
        ],
    );
    let sent: serde_json::Value = serde_json::from_str(&encoded).unwrap();
    assert_eq!(sent["finalOutput"], native.final_output);
    assert_eq!(
        sent["steps"][0]["result"],
        *native.steps[0].result.as_ref().unwrap()
    );
    assert_eq!(
        sent["steps"][1]["error"].as_str(),
        native.steps[1].error.as_deref()
    );
}
