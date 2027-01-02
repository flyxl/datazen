use crate::commands::schema_diff::wire::{
    PlanRequirementVm, PlanStatementVm, SchemaDiffPlanVm, StatementRiskVm, TypeSuggestionVm,
};
use datazen_ui_api::native_schema_deploy::{ReviewedPlan, Risk, Statement};

pub(super) struct DisplayPlan<'a> {
    pub source: &'a str,
    pub target: &'a str,
    pub same_dialect: bool,
    pub warnings: &'a [String],
    pub additional_warnings: &'a [String],
    pub requirements: &'a [PlanRequirementVm],
    pub suggestions: &'a [TypeSuggestionVm],
    pub statements: Statements<'a>,
    pub missing_rollbacks: usize,
}

impl<'a> DisplayPlan<'a> {
    pub fn legacy(plan: &'a SchemaDiffPlanVm) -> Self {
        Self {
            source: &plan.source_dialect,
            target: &plan.target_dialect,
            same_dialect: plan.same_dialect,
            warnings: &plan.warnings,
            additional_warnings: &[],
            requirements: &plan.requirements,
            suggestions: plan.type_suggestions.as_deref().unwrap_or_default(),
            statements: Statements::Legacy(&plan.statements),
            missing_rollbacks: plan.rollback_completeness.missing.len(),
        }
    }

    pub fn reviewed(plan: &'a ReviewedPlan, source: &'a str, target: &'a str) -> Self {
        Self {
            source,
            target,
            same_dialect: source == target,
            warnings: &plan.warnings,
            additional_warnings: &plan.requirements,
            requirements: &[],
            suggestions: &[],
            statements: Statements::Reviewed(&plan.statements),
            missing_rollbacks: if plan.rollback_complete {
                0
            } else {
                plan.statements
                    .iter()
                    .filter(|statement| statement.rollback_sql.is_none())
                    .count()
                    .max(1)
            },
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Statements<'a> {
    Legacy(&'a [PlanStatementVm]),
    Reviewed(&'a [Statement]),
}

impl<'a> Statements<'a> {
    pub fn len(self) -> usize {
        match self {
            Self::Legacy(statements) => statements.len(),
            Self::Reviewed(statements) => statements.len(),
        }
    }

    pub fn at(self, index: usize) -> (&'a str, &'a str, StatementRiskVm) {
        match self {
            Self::Legacy(statements) => {
                let statement = &statements[index];
                (&statement.sql, &statement.summary, statement.risk)
            }
            Self::Reviewed(statements) => {
                let statement = &statements[index];
                let risk = match statement.risk {
                    Risk::Additive => StatementRiskVm::Additive,
                    Risk::Rewrite => StatementRiskVm::Rewrite,
                    Risk::Destructive => StatementRiskVm::Destructive,
                };
                (&statement.sql, &statement.summary, risk)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reviewed_plan_display_borrows_the_exact_owned_sql_warnings_and_summaries() {
        let reviewed = ReviewedPlan {
            token: "private-receipt".into(),
            statements: vec![Statement {
                sql: "CREATE TABLE sample (id int)".into(),
                risk: Risk::Additive,
                rollback_sql: Some("DROP TABLE sample".into()),
                summary: "sample".into(),
                requires_transaction: true,
            }],
            warnings: vec!["first warning".into(), "duplicate".into()],
            requirements: vec!["duplicate".into(), "final requirement".into()],
            rollback_complete: false,
            transactional: true,
        };
        let display = DisplayPlan::reviewed(&reviewed, "postgres", "mysql");
        assert_eq!(display.warnings.as_ptr(), reviewed.warnings.as_ptr());
        assert_eq!(
            display.additional_warnings.as_ptr(),
            reviewed.requirements.as_ptr()
        );
        let (sql, summary, risk) = display.statements.at(0);
        assert_eq!(sql.as_ptr(), reviewed.statements[0].sql.as_ptr());
        assert_eq!(summary.as_ptr(), reviewed.statements[0].summary.as_ptr());
        assert_eq!(risk, StatementRiskVm::Additive);
        assert_eq!(display.missing_rollbacks, 1);
        assert!(!display.same_dialect);
        assert!(display.requirements.is_empty());
        assert!(display.suggestions.is_empty());
        assert_eq!(
            display
                .warnings
                .iter()
                .chain(display.additional_warnings)
                .map(String::as_str)
                .collect::<Vec<_>>(),
            [
                "first warning",
                "duplicate",
                "duplicate",
                "final requirement"
            ]
        );
        assert_eq!(reviewed.token, "private-receipt");
        assert!(reviewed.statements[0].requires_transaction);
    }
}
