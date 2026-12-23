//! Native single-tenant persistent references. Inspect one live snapshot per
//! repository; the caller must re-read evidence at the eventual save boundary.

use std::collections::{BTreeMap, BTreeSet};

use datazen::connection::impact::{
    workflow_reference_roles, ConnectionImpact, ReferenceCoverage, ReferenceKind, ReferencePoint,
};
use datazen::workflow::domain::repository::decode_definition;

use super::{FileDashboardStore, FileWorkflowStore, WorkflowVisibility};

pub(crate) fn persistent_workflow_and_dashboard_impact(
    workflows: &FileWorkflowStore,
    dashboards: &FileDashboardStore,
    favorites: &crate::favorites::FileFavorites,
    connection_id: &str,
) -> ConnectionImpact {
    let mut impact = ConnectionImpact::default();
    let mut definitions = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut workflows_complete = false;
    let mut dashboards_complete = false;
    // Claim neither category if the owner is invalid or its repository isn't
    // readable. Never return repository errors containing paths or YAML.
    if !connection_id.is_empty() {
        if let Ok(records) = workflows.state.lock() {
            workflows_complete = true;
            for record in records.iter() {
                match decode_definition(&record.definition_yaml) {
                    Ok(def)
                        if def.id == record.id
                            && def.visibility == record.visibility
                            && seen.insert(def.id.clone()) =>
                    {
                        let roles = workflow_reference_roles(&def, connection_id);
                        if def.visibility == WorkflowVisibility::User {
                            for role in &roles {
                                impact.references.push(ReferencePoint {
                                    kind: ReferenceKind::Workflow,
                                    id: def.id.clone(),
                                    parent_id: None,
                                    label: record.name.clone(),
                                    role: role.clone(),
                                });
                            }
                        }
                        definitions.insert(def.id, roles);
                    }
                    _ => workflows_complete = false,
                }
            }
        }
        if let Ok(document) = dashboards.state.lock() {
            if dashboards.known_board_shape && FileDashboardStore::catalog_is_valid(&document) {
                dashboards_complete = workflows_complete;
                for row in &document.widgets {
                    let pending = document.pending_query_reports.iter().find(|recipe| {
                        recipe.board_id == row.dashboard_id && recipe.widget_id == row.id
                    });
                    let mut roles = Vec::new();
                    if let Some(recipe) = pending {
                        if recipe.connection_id() == connection_id {
                            roles.push("queryRecipe".into());
                        }
                    } else if let Some(refs) = definitions.get(&row.workflow_id) {
                        roles.extend(refs.iter().cloned());
                    } else {
                        dashboards_complete = false;
                    }
                    for role in roles {
                        impact.references.push(ReferencePoint {
                            kind: ReferenceKind::Dashboard,
                            id: row.id.clone(),
                            parent_id: Some(row.dashboard_id.clone()),
                            label: row.title.clone(),
                            role,
                        });
                    }
                }
            }
        }
    }
    for (kind, available) in [
        (ReferenceKind::Workflow, workflows_complete),
        (ReferenceKind::Dashboard, dashboards_complete),
    ] {
        impact.coverage.insert(
            kind,
            if available {
                ReferenceCoverage::Inspected
            } else {
                ReferenceCoverage::Unavailable
            },
        );
    }
    #[cfg(target_os = "linux")]
    {
        let coverage = match favorites.toolbar_snapshot(connection_id) {
            Ok((_, rows)) => {
                impact
                    .references
                    .extend(rows.into_iter().map(|row| ReferencePoint {
                        kind: ReferenceKind::Favorite,
                        id: row.favorite.id,
                        parent_id: None,
                        label: row.favorite.title,
                        role: "owner".into(),
                    }));
                ReferenceCoverage::Inspected
            }
            Err(_) => ReferenceCoverage::Unavailable,
        };
        impact.coverage.insert(ReferenceKind::Favorite, coverage);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = favorites;
    impact.sort_and_dedup();
    impact
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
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
}
