use super::*;

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

/// The full proposal round-trips: statements, impact, the optional
/// diff, and the review flags.
#[test]
fn a_write_proposal_round_trips() {
    let wire = serde_json::json!({
        "proposalId": "p-1",
        "token": "tok",
        "connectionId": "conn-1",
        "database": "shop",
        "sql": "update orders set status = 'x' where id = 1",
        "sqlHash": "sha-1",
        "createdAt": "2026-01-01T00:00:00Z",
        "expiresAt": "2026-01-01T00:05:00Z",
        "diff": "--- a\n+++ b\n",
        "statements": [{
            "index": 0,
            "verb": "UPDATE",
            "table": "orders",
            "hasWhere": true,
            "destructive": false,
            "sqlHash": "sha-1"
        }],
        "impact": {
            "statementCount": 1,
            "tables": ["orders"],
            "hasWhere": true,
            "destructive": false,
            "writesData": true,
            "schemaChanges": false,
            "summary": "updates rows in orders"
        },
        "productionProtected": true,
        "applyAllowed": false
    });
    let proposal: AiWriteProposal = decode(wire.clone());
    assert_eq!(proposal.statements[0].index, 0);
    assert_eq!(proposal.statements[0].table.as_deref(), Some("orders"));
    assert_eq!(proposal.impact.writes_data, true);
    assert_eq!(proposal.impact.schema_changes, false);
    assert_eq!(proposal.diff.as_deref(), Some("--- a\n+++ b\n"));
    assert_eq!(serde_json::to_value(&proposal).ok(), Some(wire));

    // The diff is optional: absent stays absent.
    let bare: AiWriteProposal = decode(serde_json::json!({
        "proposalId": "p-2", "token": "t", "connectionId": "c", "database": "d",
        "sql": "delete from t", "sqlHash": "h",
        "createdAt": "2026-01-01T00:00:00Z", "expiresAt": "2026-01-01T00:05:00Z",
        "statements": [], "impact": {
            "statementCount": 0, "tables": [], "hasWhere": false,
            "destructive": true, "writesData": true, "schemaChanges": false,
            "summary": ""
        },
        "productionProtected": false, "applyAllowed": true
    }));
    assert_eq!(bare.diff, None);
    assert!(bare.statements.is_empty());
}

/// The apply receipt keeps `rowCount` as an explicit null (a DELETE on
/// some drivers reports none) and `result` opaque.
#[test]
fn an_apply_receipt_round_trips_its_null_row_count() {
    let wire = serde_json::json!({
        "proposalId": "p-1",
        "connectionId": "conn-1",
        "database": "shop",
        "sqlHash": "sha-1",
        "rowCount": null,
        "result": { "rowsAffected": 3 }
    });
    let receipt: AiWriteApplyReceipt = decode(wire.clone());
    assert_eq!(receipt.row_count, None);
    assert_eq!(
        receipt.result.get("rowsAffected"),
        Some(&serde_json::json!(3))
    );
    assert_eq!(serde_json::to_value(&receipt).ok(), Some(wire));

    let counted: AiWriteApplyReceipt = decode(serde_json::json!({
        "proposalId": "p-1", "connectionId": "c", "database": "d",
        "sqlHash": "h", "rowCount": 3, "result": null
    }));
    assert_eq!(counted.row_count, Some(3));
    assert_eq!(counted.result, serde_json::Value::Null);
}

/// The audit decision: the three known spellings round-trip through
/// the closed enum, any other string through the catch-all — the wire
/// stays a bare string.
#[test]
fn audit_decisions_round_trip_the_open_union() {
    let known = [
        (AiWriteAuditDecisionKind::Proposal, "proposal"),
        (AiWriteAuditDecisionKind::Applied, "applied"),
        (AiWriteAuditDecisionKind::Denied, "denied"),
    ];
    for (kind, literal) in known {
        assert_eq!(kind.as_str(), literal);
        let parsed: AiWriteAuditDecisionKind = decode(serde_json::json!(literal));
        assert_eq!(parsed, kind);
        let decision = AiWriteAuditDecision::Known(kind);
        assert_eq!(decision.as_str(), literal);
        assert_eq!(
            serde_json::to_value(&decision).ok(),
            Some(serde_json::json!(literal))
        );
    }
    let other = decode::<AiWriteAuditDecision>(serde_json::json!("expired"));
    assert_eq!(other, AiWriteAuditDecision::Other("expired".to_string()));
    assert_eq!(other.as_str(), "expired");
    assert_eq!(
        serde_json::to_value(&other).ok(),
        Some(serde_json::json!("expired"))
    );
}

/// The audit row round-trips with its nullable keys kept present.
#[test]
fn an_audit_record_round_trips() {
    let wire = serde_json::json!({
        "id": "a-1",
        "organizationId": "org-1",
        "principalId": "user-1",
        "proposalId": "p-1",
        "connectionId": null,
        "databaseName": "shop",
        "sqlHash": "sha-1",
        "decision": "applied",
        "rowCount": 3,
        "reason": "operator approved",
        "createdAt": "2026-01-01T00:00:00Z"
    });
    let record: AiWriteAuditRecord = decode(wire.clone());
    assert_eq!(
        record.decision,
        AiWriteAuditDecision::Known(AiWriteAuditDecisionKind::Applied)
    );
    assert_eq!(record.connection_id, None);
    assert_eq!(record.row_count, Some(3));
    assert_eq!(serde_json::to_value(&record).ok(), Some(wire));

    // A denial without a reason omits the key entirely.
    let denied: AiWriteAuditRecord = decode(serde_json::json!({
        "id": "a-2", "organizationId": "org-1", "principalId": "user-1",
        "proposalId": null, "connectionId": null, "databaseName": null,
        "sqlHash": "sha-2", "decision": "denied", "rowCount": null,
        "createdAt": "2026-01-01T00:00:00Z"
    }));
    assert_eq!(denied.reason, None);
    assert_eq!(denied.row_count, None);
    let denied_wire = serde_json::to_value(&denied).ok();
    assert_eq!(
        denied_wire
            .as_ref()
            .and_then(|wire| wire.get("reason").cloned()),
        None
    );
    // The required-but-nullable keys stay present as nulls.
    assert_eq!(
        denied_wire
            .as_ref()
            .and_then(|wire| wire.get("proposalId").cloned()),
        Some(serde_json::Value::Null)
    );
}
