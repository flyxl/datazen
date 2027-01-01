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
    let succeeded_input = receipt(Outcome::Committed, false, 2, 0);
    let succeeded = verdict_panel_vm(&succeeded_input);
    assert_eq!(succeeded.verdict.severity.as_str(), "ok");
    assert!(succeeded.verdict.completed);
    assert_eq!(succeeded.verdict.verified_boundaries, 1);

    assert!(matches!(succeeded.commit_boundaries, Cow::Owned(_)));
    assert!(succeeded.commit_boundaries[0].batch_id.is_none());
    assert!(succeeded.commit_boundaries[0].committed_at.is_empty());

    let failed_receipt = receipt(Outcome::RolledBack, false, 0, 0);
    let failed = verdict_panel_vm(&failed_receipt);
    assert_eq!(failed.verdict.severity.as_str(), "failed");
    assert!(!failed.verdict.completed);
    assert!(failed.commit_boundaries.is_empty());
}

#[test]
fn cancel_and_unknown_receipts_keep_their_shared_semantics() {
    let cancelled_receipt = receipt(Outcome::RolledBack, true, 0, 0);
    let cancelled = verdict_panel_vm(&cancelled_receipt);
    assert_eq!(
        cancelled.verdict.cancel_disposition.as_str(),
        "settledRolledBack"
    );
    assert_eq!(cancelled.verdict.severity.as_str(), "failed");

    let unknown_receipt = receipt(Outcome::Unknown, false, 0, 1);
    let unknown = verdict_panel_vm(&unknown_receipt);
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

#[test]
fn durable_receipt_projection_borrows_authoritative_boundaries_and_report_fields() {
    let job = TransferJobDetails {
        job_id: "native-transfer-real-receipt".into(),
        state: TransferJobState::Succeeded,
        effect_outcome: "completed".into(),
        progress: TransferProgress { read: 3, converted: 3, attempted: 3, committed: 3, unknown: 0 },
        commit_boundaries: vec![
            TransferJobCommitBoundary { stage_id: "data".into(), batch_id: Some("batch-exact".into()), committed_at: "2027-01-01T00:00:00Z".into(), evidence: vec!["actual-commit-evidence".into()], operation_id: Some("write-exact".into()) },
            TransferJobCommitBoundary { stage_id: "other".into(), batch_id: None, committed_at: "2027-01-01T00:00:01Z".into(), evidence: Vec::new(), operation_id: None },
        ],
        artifact_ids: vec!["report-exact".into()],
        cancel_requested: false,
        replayed: true,
        error: Some("exact diagnostic".into()),
        recovery_verdict: Some("requireManualReview".into()),
        recovery_reason: Some("exact recovery reason".into()),
        recovery_resume_through: Some(0),
        plan_id: Some("plan-exact".into()),
        plan_digest: Some("digest-exact".into()),
        selection_revision: Some(9),
    };
    let vm = job_verdict_panel_vm(&job);
    assert!(matches!(vm.commit_boundaries, Cow::Borrowed(_)));
    assert!(std::ptr::eq(vm.commit_boundaries.as_ptr(), job.commit_boundaries.as_ptr()));
    assert_eq!(vm.commit_boundaries[0].batch_id.as_deref(), Some("batch-exact"));
    assert_eq!(vm.verdict.verified_boundaries, 1);
    assert_eq!(vm.verdict.unverified_boundaries, 1);
    assert!(vm.verdict.requires_reconcile);
    assert!(matches!(vm.artifact_ids, Cow::Borrowed(_)));
    assert!(std::ptr::eq(vm.artifact_ids.as_ptr(), job.artifact_ids.as_ptr()));
    for (borrowed, source) in [
        (vm.error.as_deref(), job.error.as_deref()),
        (vm.recovery_verdict.as_deref(), job.recovery_verdict.as_deref()),
        (vm.recovery_reason.as_deref(), job.recovery_reason.as_deref()),
        (vm.plan.as_ref().unwrap().plan_id.as_deref(), job.plan_id.as_deref()),
        (vm.plan.as_ref().unwrap().plan_digest.as_deref(), job.plan_digest.as_deref()),
    ] {
        assert!(std::ptr::eq(borrowed.unwrap().as_ptr(), source.unwrap().as_ptr()));
    }
    assert_eq!(vm.recovery_resume_through, Some(0));
    assert_eq!(vm.plan.as_ref().unwrap().selection_revision, Some(9));
    assert!(vm.replayed);
    assert_eq!(vm.progress.unwrap().committed, Some(3));
}
