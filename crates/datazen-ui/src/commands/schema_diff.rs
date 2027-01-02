pub mod identity;
pub mod selection;
pub mod wire;

pub use wire::{
    ColumnTypeOverrideVm, PlanRequirementKindVm, PlanRequirementVm, PlanStatementVm,
    RollbackCompletenessVm, SchemaDiffPlanVm, StatementRiskVm, TypeSuggestionVm,
};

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
