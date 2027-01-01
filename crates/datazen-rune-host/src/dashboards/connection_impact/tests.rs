use super::*;
use datazen::workflow::domain::repository::{
    WorkflowDefinitionRecord, WorkflowDefinitionRepository,
};

#[test]
fn native_inventory_keeps_known_rows_when_a_repository_is_incomplete() {
    let root = tempfile::tempdir().unwrap();
    let workflows = FileWorkflowStore::open(&root.path().join("workflows.json")).unwrap();
    let dashboards = FileDashboardStore::open(&root.path().join("dashboards.json")).unwrap();
    let favorites =
        crate::favorites::FileFavorites::open(&root.path().join("favorites")).unwrap();
    favorites
        .add("exact", "Report SQL", "SELECT 'do not expose this body'")
        .unwrap();
    favorites
        .add("exact-copy", "Other target", "SELECT 1")
        .unwrap();
    workflows
        .upsert_workflow(
            &super::super::host_scope(),
            &WorkflowDefinitionRecord {
                id: "broken".into(),
                name: "broken".into(),
                description: String::new(),
                visibility: WorkflowVisibility::User,
                definition_yaml: "[".into(),
                created_at: String::new(),
                updated_at: String::new(),
            },
        )
        .unwrap();

    let impact =
        persistent_workflow_and_dashboard_impact(&workflows, &dashboards, &favorites, "exact");
    assert!(!impact.is_complete());
    assert_eq!(
        impact.coverage[&ReferenceKind::Workflow],
        ReferenceCoverage::Unavailable
    );
    assert_eq!(
        impact.coverage[&ReferenceKind::Favorite],
        ReferenceCoverage::Inspected
    );
    assert_eq!(impact.references.len(), 1);
    assert_eq!(impact.references[0].label, "Report SQL");
    let json = serde_json::to_string(&impact).unwrap();
    assert!(!json.contains("do not expose this body"));
    assert!(!json.contains("Other target"));
}
