//! Reviewed capability, not a stale optional preference, determines execution.
use super::*;
use datazen_ui_api::native_schema_deploy::Statement;

#[test]
fn reviewed_transaction_respects_capability_and_required_plan_after_optional_off() {
    let mut form = SchemaDeployForm::default();
    let mut review = ReviewedPlan {
        token: "actual-reviewed-plan".into(),
        statements: vec![Statement {
            sql: "DDL".into(),
            summary: "required operation".into(),
            risk: Risk::Rewrite,
            rollback_sql: None,
            requires_transaction: false,
        }],
        warnings: Vec::new(),
        requirements: Vec::new(),
        rollback_complete: false,
        transactional: true,
    };
    // Turning the optional setting off, then resetting/regenerating the
    // plan, keeps the preference but a required plan overrides it.
    assert_eq!(form.reviewed_transaction(&review), (false, true));
    form.without_transaction = true;
    assert_eq!(form.reviewed_transaction(&review), (false, false));
    form.reset();
    assert!(form.without_transaction);
    review.statements[0].requires_transaction = true;
    assert_eq!(form.reviewed_transaction(&review), (true, true));
    assert!(
        form.without_transaction,
        "the optional preference is not rewritten"
    );
    for capable in [false, true] {
        review.transactional = capable;
        for required in [false, true] {
            review.statements[0].requires_transaction = required;
            for without in [false, true] {
                form.without_transaction = without;
                assert_eq!(
                    form.reviewed_transaction(&review),
                    (required, capable && (required || !without))
                );
            }
        }
    }
}
