//! Presentation types for reviewing a plan and its deployment result.
use serde::{Deserialize, Serialize};

pub use crate::structure_editor::StatementRisk as StatementRiskVm;

/// React `PlanStatement`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanStatementVm {
    pub sql: String,
    pub risk: StatementRiskVm,
    /// `rollbackSql: string | null`.
    pub rollback_sql: Option<String>,
    pub summary: String,
    /// `requiresTransaction?: boolean` — `undefined` is falsy in React's
    /// `.any(s => s.requiresTransaction)`, so `None` reads as false.
    pub requires_transaction: Option<bool>,
}

/// React `PlanRequirement.kind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanRequirementKindVm {
    Backfill,
    Unsupported,
}

/// React `PlanRequirement` (the client-folded union).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanRequirementVm {
    pub kind: PlanRequirementKindVm,
    pub table: String,
    pub column: String,
    pub reason: String,
}

/// React `RollbackCompleteness`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RollbackCompletenessVm {
    pub complete: bool,
    pub missing: Vec<String>,
}

/// React `RollbackCompletenessCounts` — `{ complete, missing }`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RollbackCompletenessCountsVm {
    pub complete: usize,
    pub missing: usize,
}

/// `rollbackCompletenessCounts` (`schemaDiffClient.ts`): complete is the
/// statement total minus the missing rollbacks.
pub fn rollback_completeness_counts(plan: &SchemaDiffPlanVm) -> RollbackCompletenessCountsVm {
    let total = plan.statements.len();
    let missing = plan.rollback_completeness.missing.len();
    RollbackCompletenessCountsVm {
        complete: total - missing,
        missing,
    }
}

/// React `TypeSuggestion`.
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

/// React `ColumnTypeOverride`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnTypeOverrideVm {
    pub table: String,
    pub column: String,
    pub target_type: String,
}

/// React `SchemaDiffPlan`, the fields the schema-diff UI reads.
/// `expectedTargetSchemas` (stale-review rejection snapshots) is not
/// modelled — no UI consumer reads it (documented in the module root).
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
    /// `requirements?: PlanRequirement[]` — absent reads as empty.
    pub requirements: Vec<PlanRequirementVm>,
    pub rollback_completeness: RollbackCompletenessVm,
    pub type_suggestions: Option<Vec<TypeSuggestionVm>>,
}

/// React `StatementExecResult`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatementExecResultVm {
    pub index: usize,
    pub sql: String,
    pub ok: bool,
    pub error: Option<String>,
}

crate::state_macros::named_enum! {
    /// React `DeployStatus` (rendered as its wire string).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum DeployStatusVm {
        Committed => "committed",
        Unknown => "unknown",
        RolledBack => "rolled_back",
        Mixed => "mixed",
        Failed => "failed",
        Cancelled => "cancelled",
    }
    /// The wire string React interpolates into the status line.
    pub fn wire_str;
    /// The wire spelling's parse twin.
    pub fn from_wire_str;
}

/// React `SchemaDiffDeployResult`.
#[derive(Clone, Debug, PartialEq)]
pub struct SchemaDiffDeployResultVm {
    pub status: DeployStatusVm,
    pub executed_count: usize,
    pub statement_count: usize,
    pub errors: Vec<String>,
    pub statement_results: Vec<StatementExecResultVm>,
}
