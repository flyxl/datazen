//! Read-only, typed projection for connection-edit previews. Unknown sources
//! are explicit; an empty references list alone never proves there is no impact.

use serde::{Deserialize, Serialize};

#[cfg(feature = "workflow")]
use crate::workflow::domain::model::{WorkflowDefinition, WorkflowStep};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReferenceKind {
    Workflow,
    Dashboard,
    MigrationPreset,
    MigrationCheckpoint,
    Favorite,
    NamedView,
    McpPermission,
    OAuthGrant,
    AiContext,
    History,
    UiPreference,
}

impl ReferenceKind {
    pub const ALL: [Self; 11] = [
        Self::Workflow, Self::Dashboard, Self::MigrationPreset,
        Self::MigrationCheckpoint, Self::Favorite, Self::NamedView, Self::McpPermission,
        Self::OAuthGrant, Self::AiContext, Self::History, Self::UiPreference,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReferenceCoverage {
    Inspected,
    Unavailable,
    Unsupported,
    NotApplicable,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferencePoint {
    pub kind: ReferenceKind,
    pub id: String,
    pub parent_id: Option<String>,
    pub label: String,
    pub role: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionImpact {
    pub references: Vec<ReferencePoint>,
    pub coverage: std::collections::BTreeMap<ReferenceKind, ReferenceCoverage>,
}

impl Default for ConnectionImpact {
    fn default() -> Self {
        Self {
            references: Vec::new(),
            coverage: ReferenceKind::ALL.into_iter()
                .map(|kind| (kind, ReferenceCoverage::Unsupported)).collect(),
        }
    }
}

impl ConnectionImpact {
    pub fn is_complete(&self) -> bool {
        ReferenceKind::ALL.into_iter().all(|kind|
            matches!(self.coverage.get(&kind), Some(ReferenceCoverage::Inspected | ReferenceCoverage::NotApplicable)))
    }

    pub fn sort_and_dedup(&mut self) {
        self.references.sort_unstable();
        self.references.dedup();
    }
}

/// Enumerates declared target references rather than scanning arbitrary SQL/YAML
/// text. Reports a default declaration even when every step currently overrides it.
#[cfg(feature = "workflow")]
pub fn workflow_reference_roles(def: &WorkflowDefinition, connection_id: &str) -> Vec<String> {
    if connection_id.is_empty() {
        return Vec::new();
    }
    let mut roles = Vec::new();
    if def.connection.as_deref() == Some(connection_id) {
        roles.push("default".into());
    }
    collect_steps(&def.steps, "steps", connection_id, &mut roles);
    for (index, block) in def.blocks.iter().enumerate() {
        let path = format!("blocks[{index}]");
        if block.connection.as_deref() == Some(connection_id) {
            roles.push(path.clone());
        }
        collect_steps(&block.steps, &format!("{path}.steps"), connection_id, &mut roles);
    }
    roles
}

#[cfg(feature = "workflow")]
fn collect_steps(steps: &[WorkflowStep], base: &str, id: &str, output: &mut Vec<String>) {
    for (index, step) in steps.iter().enumerate() {
        let path = format!("{base}[{index}]");
        match step {
            WorkflowStep::Query { connection, .. } | WorkflowStep::Command { connection, .. }
                if connection.as_deref() == Some(id) => output.push(path),
            WorkflowStep::Condition { then_steps, else_steps, .. } => {
                collect_steps(then_steps, &format!("{path}.then"), id, output);
                if let Some(steps) = else_steps {
                    collect_steps(steps, &format!("{path}.else"), id, output);
                }
            }
            WorkflowStep::ForEach { steps, .. } =>
                collect_steps(steps, &format!("{path}.steps"), id, output),
            _ => (),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_reference_coverage_remains_unknown_without_workflow() {
        let impact = ConnectionImpact::default();
        assert!(impact.references.is_empty());
        assert!(!impact.is_complete());
        assert!(ReferenceKind::ALL.into_iter().all(|kind|
            impact.coverage.get(&kind) == Some(&ReferenceCoverage::Unsupported)));
    }

    #[cfg(feature = "workflow")]
    #[test]
    fn typed_targets_only_and_unknown_coverage() {
        let def: WorkflowDefinition = serde_json::from_value(serde_json::json!({
            "id":"wf","name":"Report","description":"","connection":"exact",
            "steps":[
                {"type":"query","id":"irrelevant","sql":"SELECT 'exact'","connection":"exact-copy"},
                {"type":"condition","id":"cond","if":"true","then_steps":[
                    {"type":"foreach","id":"loop","items":"[]","as_var":"item","steps":[
                        {"type":"command","id":"nested","command":"test","connection":"exact"}
                    ]}
                ]}
            ],
            "blocks":[{"id":"tx","type":"transactionBlock","connection":"exact","steps":[]}]
        })).unwrap();
        assert_eq!(workflow_reference_roles(&def,"exact"),
            ["default","steps[1].then[0].steps[0]","blocks[0]"]);
        assert!(!ConnectionImpact::default().is_complete());
    }
}
