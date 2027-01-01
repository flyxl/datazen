use super::*;

#[test]
fn reads_unique_plugin_and_workflow_ids_without_inventing_rows() {
    let document = serde_json::json!({
        "aiPluginToolIds": ["acme.demo", "", "acme.demo", 7],
        "aiWorkflowToolIds": ["daily", "daily", "cleanup"]
    });
    let bridge_settings = settings(&document, Vec::new());
    assert_eq!(bridge_settings.plugin_ids, vec!["acme.demo"]);
    assert_eq!(bridge_settings.workflow_ids, vec!["daily", "cleanup"]);
    assert!(bridge_settings.plugins.is_empty());
    let empty = serde_json::json!({});
    assert!(settings(&empty, Vec::new()).plugin_ids.is_empty());
}
