//! Schema comparison models shared by native state, saved setups and the review panels.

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

/// React `DESTRUCTIVE_CONFIRM_TOKEN` ('DEPLOY').
pub const DESTRUCTIVE_CONFIRM_TOKEN: &str = "DEPLOY";

/// React `planHasDestructive`: any statement whose risk is `destructive` or
/// `rewrite`.
pub fn plan_has_destructive(plan: &SchemaDiffPlanVm) -> bool {
    plan.statements.iter().any(|s| {
        matches!(
            s.risk,
            StatementRiskVm::Destructive | StatementRiskVm::Rewrite
        )
    })
}

/// React `dialectSupportsTransactionalDdl`: postgresql / postgres / sqlite
/// (case-insensitive).
pub fn dialect_supports_transactional_ddl(dialect: &str) -> bool {
    let d = dialect.to_lowercase();
    d == "postgresql" || d == "postgres" || d == "sqlite"
}

/// React `exportPlanSql`: the header comment block, then every statement
/// semicolon-terminated, joined by newlines —
/// `[...header, ...statements].join('\n')` with the header's trailing
/// empty string producing one blank line between header and statements.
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

// ---- the clipboard export format (SchemaDiffConfigJson) ----------------------

/// The clipboard export format's version. v2 renamed the connection keys to
/// `connectionId` (the `dbSessionId` terminology); v1 configs (with
/// `configId` keys) are rejected by the consumer — `useSchemaDiffSavedSetups.ts`
/// (T409) — not by this shape.
pub const SCHEMA_DIFF_CONFIG_JSON_VERSION: u32 = 2;

/// React `SchemaDiffConfigJson`: the clipboard export/import format of a
/// saved schema-diff setup. Runtime session ids and generated plans are
/// never part of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaDiffConfigJson {
    pub version: u32,
    pub source_connection_id: String,
    pub target_connection_id: String,
    pub tables: Vec<String>,
    /// Optional to keep v2 configs exported before target-only selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_only_tables: Option<Vec<String>>,
    /// Optional to keep v2 configs exported before unified object selection.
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
