use datazen_ui::components::migration::migration_job_verdict_panel::{
    CommitBoundary, UncertaintyReason, VerdictSeverity,
};
use datazen_ui::views::{derive_migration_job_verdict, JobState, MigrationJobVerdictInput};

#[test]
fn an_errored_restore_with_proof_of_no_writes_is_a_known_failure() {
    // The derived verdict on this fresh vector: rolledBack + notExecuted
    // + noCommittedWrites is a clean failed severity (no uncertainty).
    let verdict = derive_migration_job_verdict(&MigrationJobVerdictInput {
        state: JobState::Failed,
        effect_outcome: Some("rolledBack"),
        cancel_requested: false,
        commit_boundaries: Some(&[]),
        recovery_verdict: Some("notExecuted"),
        recovery_reason: Some("noCommittedWrites"),
        error: Some("driver: connection reset"),
        committed_rows: None,
        unknown_rows: None,
    });
    assert_eq!(verdict.severity, VerdictSeverity::Failed);
    assert_eq!(verdict.uncertainty, UncertaintyReason::None);
    assert!(!verdict.completed);
}

#[test]
fn a_boundaried_settlement_keeps_the_verified_and_unverified_counts() {
    let boundaries = vec![
        CommitBoundary {
            stage_id: "s1".to_owned(),
            batch_id: None,
            committed_at: "2026-11-19T00:00:00Z".to_owned(),
            evidence: vec!["EVIDENCE_ROWS".to_owned()],
            operation_id: None,
        },
        CommitBoundary {
            stage_id: "s2".to_owned(),
            batch_id: None,
            committed_at: "2026-11-19T00:01:00Z".to_owned(),
            evidence: Vec::new(),
            operation_id: None,
        },
    ];
    let out = derive_migration_job_verdict(&MigrationJobVerdictInput {
        state: JobState::Succeeded,
        effect_outcome: Some("completed"),
        cancel_requested: false,
        commit_boundaries: Some(&boundaries),
        recovery_verdict: None,
        recovery_reason: None,
        error: None,
        committed_rows: Some(5),
        unknown_rows: Some(0),
    });
    assert_eq!(out.verified_boundaries, 1);
    assert_eq!(out.unverified_boundaries, 1);
    assert_eq!(out.uncertainty, UncertaintyReason::MissingEvidence);
    assert!(!out.completed);
}
