use super::agent_instructions;
use datazen::ai::ToolDefinition;

#[test]
fn unbound_agent_explains_enabled_skills_without_claiming_database_access() {
    let tools = vec![ToolDefinition {
        name: "list_skills".into(),
        description: "List selected skills".into(),
        parameters: serde_json::json!({"type": "object"}),
    }];
    let instructions = agent_instructions(None, Some(&tools));
    assert!(instructions.contains("No query database is bound"));
    assert!(instructions.contains("List available selected skills first"));
    assert!(instructions.contains("cannot grant tools"));
}

#[test]
fn disabled_agent_tools_do_not_advertise_skills() {
    let instructions = agent_instructions(None, Some(&[]));
    assert!(instructions.contains("No database or Skills tools are enabled"));
    assert!(!instructions.contains("List available selected skills"));
}
