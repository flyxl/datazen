use super::*;
use datazen::migration::schema_diff::{PlanStatement, RollbackCompleteness};

fn plan_with(
    statement: bool,
    requirement: bool,
    risk: StatementRisk,
    requires_transaction: bool,
    complete_rollback: bool,
) -> SchemaDiffPlan {
    SchemaDiffPlan {
        plan_id: None,
        table: "reviewed".into(),
        tables: vec!["reviewed".into()],
        source_dialect: "fixture".into(),
        target_dialect: "fixture".into(),
        same_dialect: true,
        statements: statement
            .then(|| PlanStatement {
                sql: "ALTER TABLE reviewed ADD note TEXT".into(),
                risk,
                rollback_sql: Some("ALTER TABLE reviewed DROP note".into()),
                summary: "Add note".into(),
                requires_transaction,
            })
            .into_iter()
            .collect(),
        warnings: Vec::new(),
        requirements: requirement
            .then(|| PlanRequirement::Unsupported {
                operation: "fixture".into(),
                reason: "fixture unresolved requirement".into(),
            })
            .into_iter()
            .collect(),
        rollback_completeness: RollbackCompleteness {
            complete: complete_rollback,
            missing: Vec::new(),
        },
        type_suggestions: Vec::new(),
        expected_target_schemas: Vec::new(),
    }
}

#[test]
fn admission_matches_prior_public_review_for_every_gate_combination() {
    let mut cases = 0;
    for bits in 0..256_u16 {
        let flag = |index: u16| bits & (1 << index) != 0;
        let (some_statement, some_requirement, requires_transaction, complete_rollback) =
            (flag(0), flag(1), flag(2), flag(3));
        let (transactional, use_transaction, require_rollback, allow_destructive) =
            (flag(4), flag(5), flag(6), flag(7));
        for risk in [
            StatementRisk::Additive,
            StatementRisk::Rewrite,
            StatementRisk::Destructive,
        ] {
            let plan = plan_with(
                some_statement,
                some_requirement,
                risk,
                requires_transaction,
                complete_rollback,
            );
            let visible = public_plan(&plan, transactional);
            for confirmation in ["", "deploy", "DEPLOY"] {
                // Existing unified plan admission, with the file tool as the
                // subset having transactional=true. Use the actual public view.
                let expected = !visible.statements.is_empty()
                    && visible.requirements.is_empty()
                    && ((transactional && use_transaction)
                        || !visible.statements.iter().any(|s| s.requires_transaction))
                    && (!require_rollback || (use_transaction && visible.rollback_complete))
                    && (!plan_has_destructive(&plan)
                        || (allow_destructive && confirmation == DESTRUCTIVE_CONFIRM_TOKEN));
                assert_eq!(
                    admits_execution(
                        &plan,
                        transactional && use_transaction,
                        require_rollback,
                        allow_destructive,
                        confirmation,
                    ),
                    expected,
                    "bits={bits:08b}, risk={risk:?}, confirmation={confirmation:?}",
                );
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 2304);
}

#[test]
fn retained_review_needs_only_its_token_not_projected_sql_or_warnings() {
    let mut plan = plan_with(true, false, StatementRisk::Additive, false, true);
    plan.statements = (0..200)
        .map(|index| PlanStatement {
            sql: format!("ALTER TABLE fixture_{index} ADD COLUMN note TEXT DEFAULT 'retained';"),
            risk: StatementRisk::Additive,
            rollback_sql: Some(format!("ALTER TABLE fixture_{index} DROP COLUMN note;")),
            summary: format!("Add note to fixture_{index}"),
            requires_transaction: false,
        })
        .collect();
    plan.warnings = vec!["Example review warning".into()];
    let visible = public_plan(&plan, true);

    // Compare the former extra retained deep clone against the new token
    // allocation, excluding the unchanged authoritative plan and UI result.
    let former = visible.clone();
    let token = visible.token.clone();
    let strings: usize = former
        .statements
        .iter()
        .map(|s| {
            s.sql.capacity()
                + s.summary.capacity()
                + s.rollback_sql.as_ref().map_or(0, String::capacity)
        })
        .sum();
    let former_bytes = former.token.capacity()
        + former.statements.capacity() * std::mem::size_of::<Statement>()
        + strings
        + former.warnings.capacity() * std::mem::size_of::<String>()
        + former.warnings.iter().map(String::capacity).sum::<usize>()
        + former.requirements.capacity() * std::mem::size_of::<String>()
        + former
            .requirements
            .iter()
            .map(String::capacity)
            .sum::<usize>();
    assert_eq!(token, former.token);
    assert_eq!(visible.statements.len(), 200);
    assert!(former_bytes > token.capacity());
    assert!(admits_execution(&plan, true, false, false, ""));
    println!(
        "Extra retained review payload: {former_bytes} bytes -> {} token bytes (200 synthetic SQL statements)",
        token.capacity()
    );
}
