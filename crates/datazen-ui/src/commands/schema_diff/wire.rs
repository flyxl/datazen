use serde::{Deserialize, Serialize};

pub use crate::structure_editor::StatementRisk as StatementRiskVm;

#[derive(Clone, Debug, PartialEq)]
pub struct PlanStatementVm {
    pub sql: String,
    pub risk: StatementRiskVm,
    pub rollback_sql: Option<String>,
    pub summary: String,
    pub requires_transaction: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanRequirementKindVm {
    Backfill,
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanRequirementVm {
    pub kind: PlanRequirementKindVm,
    pub table: String,
    pub column: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RollbackCompletenessVm {
    pub complete: bool,
    pub missing: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RollbackCompletenessCountsVm {
    pub complete: usize,
    pub missing: usize,
}

pub fn rollback_completeness_counts(plan: &SchemaDiffPlanVm) -> RollbackCompletenessCountsVm {
    let total = plan.statements.len();
    let missing = plan.rollback_completeness.missing.len();
    RollbackCompletenessCountsVm {
        complete: total - missing,
        missing,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TypeSuggestionVm {
    pub table: String,
    pub column: String,
    pub source_type: String,
    pub suggested_type: String,
    pub current_type: String,
    pub reason: String,
    pub is_key_or_indexed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnTypeOverrideVm {
    pub table: String,
    pub column: String,
    pub target_type: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SchemaDiffPlanVm {
    pub plan_id: Option<String>,
    pub table: String,
    pub tables: Vec<String>,
    pub source_dialect: String,
    pub target_dialect: String,
    pub same_dialect: bool,
    pub statements: Vec<PlanStatementVm>,
    pub warnings: Vec<String>,
    pub requirements: Vec<PlanRequirementVm>,
    pub rollback_completeness: RollbackCompletenessVm,
    pub type_suggestions: Option<Vec<TypeSuggestionVm>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatementExecResultVm {
    pub index: usize,
    pub sql: String,
    pub ok: bool,
    pub error: Option<String>,
}

crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum DeployStatusVm {
        Committed => "committed",
        Unknown => "unknown",
        RolledBack => "rolled_back",
        Mixed => "mixed",
        Failed => "failed",
        Cancelled => "cancelled",
    }
    pub fn wire_str;
    pub fn from_wire_str;
}

#[derive(Clone, Debug, PartialEq)]
pub struct SchemaDiffDeployResultVm {
    pub status: DeployStatusVm,
    pub executed_count: usize,
    pub statement_count: usize,
    pub errors: Vec<String>,
    pub statement_results: Vec<StatementExecResultVm>,
}
