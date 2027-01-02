
pub mod identity;
pub mod selection;
pub mod wire;

pub use wire::{
    rollback_completeness_counts, ColumnTypeOverrideVm, DeployStatusVm, PlanRequirementKindVm,
    PlanRequirementVm, PlanStatementVm, RollbackCompletenessCountsVm, RollbackCompletenessVm,
    SchemaDiffDeployResultVm, SchemaDiffPlanVm, StatementExecResultVm, StatementRiskVm,
    TypeSuggestionVm,
};

use identity::SchemaDiffObjectIdentityVm;
use serde::{Deserialize, Serialize};

pub const DESTRUCTIVE_CONFIRM_TOKEN: &str = "DEPLOY";

pub fn plan_has_destructive(plan: &SchemaDiffPlanVm) -> bool {
    plan.statements.iter().any(|s| s.risk.is_risky())
}

pub fn dialect_supports_transactional_ddl(dialect: &str) -> bool {
    let d = dialect.to_lowercase();
    d == "postgresql" || d == "postgres" || d == "sqlite"
}

pub fn export_plan_sql(plan: &SchemaDiffPlanVm) -> String {
    let mut lines: Vec<String> = vec![
        "-- Schema Diff Deploy plan".to_owned(),
        format!("-- tables: {}", plan.tables.join(", ")),
        format!("-- {} → {}", plan.source_dialect, plan.target_dialect),
        String::new(),
    ];
    lines.extend(plan.statements.iter().map(|s| format!("{};", s.sql)));
    lines.join("\n")
}


pub const SCHEMA_DIFF_CONFIG_JSON_VERSION: u32 = 2;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaDiffConfigJson {
    pub version: u32,
    pub source_connection_id: String,
    pub target_connection_id: String,
    pub tables: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_only_tables: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_objects: Option<Vec<SchemaDiffObjectIdentityVm>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_objects: Option<Vec<SchemaDiffObjectIdentityVm>>,
    pub allow_destructive: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_indexes: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_rollback: Option<bool>,
}
