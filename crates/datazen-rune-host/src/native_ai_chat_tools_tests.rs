use super::{confirm_native_mcp_tool, execute_native_skill_tool, native_agent_tool_definitions};
use crate::native_approval_bridge::ApprovalBridge;
use datazen::ai::{AiSafetyGateConfig, AiToolPermissionPolicy, ToolCall, ToolDefinition};
use std::collections::BTreeSet;

fn names(gate: &AiSafetyGateConfig, has_target: bool) -> BTreeSet<String> {
    native_agent_tool_definitions(gate, has_target, Vec::new(), false, Vec::new(), Vec::new())
        .into_iter()
        .map(|tool| tool.name)
        .collect()
}

#[test]
fn agent_tool_surface_obeys_policy_target_and_sql_confirmation() {
    let mut gate = AiSafetyGateConfig::default();
    gate.db_tool_policy = AiToolPermissionPolicy::Disabled;
    assert!(names(&gate, true).is_empty());

    gate.db_tool_policy = AiToolPermissionPolicy::ReadOnly;
    gate.require_sql_confirm = false;
    let bound = names(&gate, true);
    assert!(bound.contains("query_readonly"));
    assert!(bound.contains("sample_rows"));
    assert!(bound.contains("list_connections"));
    assert!(!bound.contains("propose_write"));
    assert_eq!(
        names(&gate, false),
        BTreeSet::from(["list_connections".into()])
    );

    gate.db_tool_policy = AiToolPermissionPolicy::RequireConfirm;
    let confirmed = names(&gate, true);
    assert_eq!(confirmed, BTreeSet::from(["propose_write".into()]));
    assert_eq!(names(&gate, false), BTreeSet::new());

    gate.db_tool_policy = AiToolPermissionPolicy::Unrestricted;
    gate.require_sql_confirm = true;
    let unrestricted = names(&gate, true);
    assert!(!unrestricted.contains("query_readonly"));
    assert!(unrestricted.contains("sample_rows"));
    assert!(unrestricted.contains("propose_write"));
}

#[test]
fn mcp_tools_obey_the_separate_mcp_policy() {
    let mcp = || {
        vec![
            ToolDefinition {
                name: "mcp/fixture/list_items".into(),
                description: "List fixture items".into(),
                parameters: serde_json::json!({ "type": "object" }),
            },
            ToolDefinition {
                name: "mcp/fixture/write_item".into(),
                description: "Write one fixture item".into(),
                parameters: serde_json::json!({ "type": "object" }),
            },
        ]
    };
    let mut gate = AiSafetyGateConfig::default();
    gate.db_tool_policy = AiToolPermissionPolicy::Disabled;
    gate.mcp_tool_policy = AiToolPermissionPolicy::Disabled;
    assert!(
        native_agent_tool_definitions(&gate, false, mcp(), false, Vec::new(), Vec::new())
            .is_empty()
    );

    gate.mcp_tool_policy = AiToolPermissionPolicy::ReadOnly;
    let readonly =
        native_agent_tool_definitions(&gate, false, mcp(), false, Vec::new(), Vec::new());
    assert_eq!(readonly.len(), 1);
    assert_eq!(readonly[0].name, "mcp/fixture/list_items");

    gate.mcp_tool_policy = AiToolPermissionPolicy::RequireConfirm;
    assert_eq!(
        native_agent_tool_definitions(&gate, false, mcp(), false, Vec::new(), Vec::new()).len(),
        2
    );

    gate.mcp_tool_policy = AiToolPermissionPolicy::Unrestricted;
    assert_eq!(
        native_agent_tool_definitions(&gate, false, mcp(), false, Vec::new(), Vec::new()).len(),
        2
    );
}

#[test]
fn native_skills_tools_require_enabled_catalog_and_enforce_selection() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join(".agents/skills");
    for (folder, name, body) in [
        ("selected", "SelectedSkill", "selected skill body"),
        ("unselected", "UnselectedSkill", "unselected skill body"),
    ] {
        let skill = root.join(folder);
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(
            skill.join("SKILL.md"),
            format!("---\nname: {name}\n---\n{body}\n"),
        )
        .unwrap();
    }
    let settings = datazen::ai::AiSkillsSettings {
        enabled: true,
        custom_dir: None,
        auto_use: false,
        selected: vec!["user:selected".into()],
    };
    let catalog = datazen::ai::skills::SkillCatalog::from_settings_and_home(
        &settings,
        Some(temp.path().to_path_buf()),
    );
    let mut gate = AiSafetyGateConfig::default();
    gate.db_tool_policy = AiToolPermissionPolicy::Disabled;
    let tools =
        native_agent_tool_definitions(&gate, false, Vec::new(), true, Vec::new(), Vec::new());
    let names: BTreeSet<_> = tools.iter().map(|tool| tool.name.as_str()).collect();
    assert_eq!(
        names,
        BTreeSet::from(["list_skills", "read_skill_file", "use_skill"])
    );
    assert_eq!(catalog.list().len(), 1);
    let listing = execute_native_skill_tool(
        Some(&catalog),
        &ToolCall {
            id: "list".into(),
            name: "list_skills".into(),
            arguments: "{}".into(),
        },
    );
    assert!(listing.contains("user:selected"));
    assert!(!listing.contains("user:unselected"));
    let loaded = execute_native_skill_tool(
        Some(&catalog),
        &ToolCall {
            id: "use-selected".into(),
            name: "use_skill".into(),
            arguments: r#"{"id":"user:selected"}"#.into(),
        },
    );
    assert!(loaded.contains("selected skill body"));
    assert!(!loaded.contains(temp.path().to_string_lossy().as_ref()));
    let refused = execute_native_skill_tool(
        Some(&catalog),
        &ToolCall {
            id: "use-unselected".into(),
            name: "use_skill".into(),
            arguments: r#"{"id":"user:unselected"}"#.into(),
        },
    );
    assert!(refused.starts_with("Error:"));
    assert!(!refused.contains("unselected skill body"));
    assert!(execute_native_skill_tool(
        None,
        &ToolCall {
            id: "disabled".into(),
            name: "list_skills".into(),
            arguments: "{}".into(),
        },
    )
    .starts_with("Error:"));
}

#[tokio::test]
async fn mcp_require_confirm_reuses_native_approval_and_redacts_arguments() {
    use datazen_ui_api::native_approvals::{ApprovalDecision, ApprovalEvent, NativeApprovalPort};
    use datazen_ui_api::McpApprovalDecision;
    use tokio_util::sync::CancellationToken;

    let approvals = ApprovalBridge::default();
    let mut presenter = approvals.clone();
    let caller = approvals.clone();
    let cancel = CancellationToken::new();
    let confirmation = tokio::spawn(async move {
        confirm_native_mcp_tool(
            &caller,
            &cancel,
            "mcp/fixture/write_item",
            r#"{"apiToken":"must-not-reach-ui","value":"approved"}"#,
        )
        .await
    });

    let request = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            let events = presenter.poll_approvals();
            if let Some(ApprovalEvent::McpRequested(request)) = events.into_iter().next() {
                break request;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("MCP approval event arrives");
    assert_eq!(request.tool, "mcp/fixture/write_item");
    assert_eq!(request.arguments["apiToken"], "[REDACTED]");
    assert_eq!(request.arguments["value"], "approved");
    let decision = presenter.submit_decision(ApprovalDecision::Mcp {
        request_id: request.request_id,
        decision: McpApprovalDecision::AllowOnce,
    });
    assert!(decision.is_ok(), "one-time allow decision is accepted");
    assert!(confirmation.await.expect("confirmation worker finishes"));
}
