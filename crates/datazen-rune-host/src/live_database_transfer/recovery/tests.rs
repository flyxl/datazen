use super::*;
use TransactionReceiptStatus::{Aborted, Committed, InProgress};

#[test]
fn remaining_tables_require_a_verdict_for_every_ordinal() {
    let plan = TransferInsertRecoveryPlan {
        fingerprint: "plan".into(),
        source_scope_digest: "source".into(),
        target_tables: vec!["first".into(), "second".into(), "third".into()],
    };
    let receipts = [(1, Committed), (2, Aborted)];
    assert_eq!(
        verified_remaining_tables(&plan, &receipts, &[3]),
        Some(vec![2, 3])
    );
    assert_eq!(verified_remaining_tables(&plan, &receipts, &[]), None);
    assert_eq!(verified_remaining_tables(&plan, &receipts, &[2]), None);
    assert_eq!(
        verified_remaining_tables(&plan, &[(1, Committed), (2, InProgress)], &[3]),
        None
    );
}
