use super::reviewed_proposal;
use datazen_ui_api::AiWriteProposal;
use serde_json::json;

fn proposal(protected: bool, allowed: bool) -> AiWriteProposal {
    serde_json::from_value(json!({
        "proposalId":"p",
        "token":"exact-token",
        "connectionId":"c",
        "database":"d",
        "sql":"UPDATE fixture SET value = '字' WHERE id = 1",
        "sqlHash":"original-hash",
        "createdAt":"2027-01-01T00:00:00Z",
        "expiresAt":"2027-01-01T00:05:00Z",
        "diff":"exact diff",
        "statements":[{
            "index":usize::MAX,
            "verb":"UPDATE",
            "table":"fixture",
            "hasWhere":true,
            "destructive":false,
            "sqlHash":"statement-hash"
        }],
        "impact":{
            "statementCount":usize::MAX,
            "tables":["fixture"],
            "hasWhere":true,
            "destructive":false,
            "writesData":true,
            "schemaChanges":false,
            "summary":"exact summary"
        },
        "productionProtected":protected,
        "applyAllowed":allowed
    }))
    .unwrap()
}

#[test]
fn app_review_intake_keeps_original_guard_maxima_and_owned_authority() {
    for protected in [false, true] {
        for allowed in [false, true] {
            let raw = proposal(protected, allowed);
            let mut expected = raw.clone();
            expected.statements[0].index = u32::MAX as usize;
            expected.impact.statement_count = u32::MAX as usize;
            expected.apply_allowed = allowed && !protected;

            let sql = raw.sql.as_ptr();
            let token = raw.token.as_ptr();
            let statements = raw.statements.as_ptr();
            let reviewed = reviewed_proposal(raw);
            assert_eq!(reviewed, expected);
            assert_eq!(reviewed.sql.as_ptr(), sql);
            assert_eq!(reviewed.token.as_ptr(), token);
            assert_eq!(reviewed.statements.as_ptr(), statements);
        }
    }
}

#[test]
fn app_review_intake_keeps_ordinary_values_and_readonly_refusal() {
    let mut raw = proposal(false, false);
    raw.statements[0].index = 0;
    raw.impact.statement_count = 1;
    raw.diff = None;
    assert_eq!(reviewed_proposal(raw.clone()), raw);
}
