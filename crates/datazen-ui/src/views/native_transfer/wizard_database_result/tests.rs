use datazen_ui_api::native_database_transfer::{
    TableResult, TransferJobCommitBoundary, TransferJobDetails, TransferJobState,
    TransferProgress,
};

use super::*;

fn receipt(outcome: Outcome, cancelled: bool, committed: u64, unknown: u64) -> Applied {
    Applied {
        tables: vec![TableResult {
            source: "source_table".to_owned(),
            target: "target_table".to_owned(),
            rows_inserted: Some(committed),
            outcome,
            confirmed_data_rows: (outcome == Outcome::Committed).then_some(committed),
        }],
        rows_inserted: committed,
        cancelled,
        history_run_id: Some("test-run".to_owned()),
        progress: TransferProgress {
            read: committed + unknown,
            converted: committed + unknown,
            attempted: committed + unknown,
            committed,
            unknown,
        },
        job: None,
    }
}

#[test]
fn terminal_receipt_maps_to_shared_verdict_without_inventing_commits() {
    let succeeded = verdict_panel_vm(&receipt(Outcome::Committed, false, 2, 0));
    assert_eq!(succeeded.verdict.severity.as_str(), "ok");
    assert!(succeeded.verdict.completed);
    assert_eq!(succeeded.verdict.verified_boundaries, 1);

    let failed = verdict_panel_vm(&receipt(Outcome::RolledBack, false, 0, 0));
    assert_eq!(failed.verdict.severity.as_str(), "failed");
    assert!(!failed.verdict.completed);
    assert!(failed.commit_boundaries.is_empty());
}

#[test]
fn cancel_and_unknown_receipts_keep_their_shared_semantics() {
    let cancelled = verdict_panel_vm(&receipt(Outcome::RolledBack, true, 0, 0));
    assert_eq!(
        cancelled.verdict.cancel_disposition.as_str(),
        "settledRolledBack"
    );
    assert_eq!(cancelled.verdict.severity.as_str(), "failed");

    let unknown = verdict_panel_vm(&receipt(Outcome::Unknown, false, 0, 1));
    assert_eq!(unknown.verdict.severity.as_str(), "uncertain");
    assert!(unknown.verdict.requires_reconcile);
    assert_eq!(unknown.verdict.unverified_boundaries, 1);
}

#[test]
fn persisted_job_details_drive_the_shared_verdict_without_reconstruction() {
    let applied = Applied {
        tables: Vec::new(),
        rows_inserted: 0,
        cancelled: true,
        history_run_id: Some("history-run".into()),
        progress: TransferProgress {
            read: 1,
            converted: 1,
            attempted: 1,
            committed: 0,
            unknown: 0,
        },
        job: Some(TransferJobDetails {
            job_id: "native-transfer-1".into(),
            state: TransferJobState::Cancelled,
            effect_outcome: "notStarted".into(),
            progress: TransferProgress {
                read: 1,
                converted: 1,
                attempted: 1,
                committed: 0,
                unknown: 0,
            },
            commit_boundaries: Vec::<TransferJobCommitBoundary>::new(),
            artifact_ids: Vec::new(),
            cancel_requested: true,
            replayed: false,
            error: None,
            recovery_verdict: Some("notExecuted".into()),
            recovery_reason: Some("noCommittedWrites".into()),
            recovery_resume_through: None,
            plan_id: Some("plan-1".into()),
            plan_digest: Some("sha256:plan".into()),
            selection_revision: Some(1),
        }),
    };

    let vm = verdict_panel_vm(&applied);
    assert_eq!(vm.verdict.severity.as_str(), "failed");
    assert_eq!(vm.verdict.cancel_disposition.as_str(), "notStarted");
    assert!(vm.cancel_acknowledged);
    assert_eq!(vm.recovery_verdict.as_deref(), Some("notExecuted"));
    assert_eq!(vm.recovery_reason.as_deref(), Some("noCommittedWrites"));
    assert_eq!(
        vm.plan.as_ref().and_then(|plan| plan.plan_id.as_deref()),
        Some("plan-1")
    );
}
