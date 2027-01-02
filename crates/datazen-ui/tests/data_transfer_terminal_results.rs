use datazen_ui::components::migration::migration_job_verdict_panel::{
    CommitBoundary, UncertaintyReason, VerdictSeverity,
};
use datazen_ui::i18n::has;
use datazen_ui::views::is_migration_job_in_flight;
use datazen_ui::views::{derive_migration_job_verdict, JobState, MigrationJobVerdictInput};

fn boundary(stage: &str, evidence: Vec<&str>) -> CommitBoundary {
    CommitBoundary {
        stage_id: stage.to_owned(),
        batch_id: None,
        committed_at: "2026-11-19T00:00:00Z".to_owned(),
        evidence: evidence.into_iter().map(str::to_owned).collect(),
        operation_id: None,
    }
}


fn verdict_input<'a>(
    state: JobState,
    effect_outcome: Option<&'a str>,
    boundaries: &'a [CommitBoundary],
) -> MigrationJobVerdictInput<'a> {
    MigrationJobVerdictInput {
        state,
        effect_outcome,
        cancel_requested: false,
        commit_boundaries: Some(boundaries),
        recovery_verdict: None,
        recovery_reason: None,
        error: None,
        committed_rows: None,
        unknown_rows: None,
    }
}

#[test]
fn a_completed_outcome_alone_is_not_a_completed_verdict() {
    let verdict = derive_migration_job_verdict(&MigrationJobVerdictInput {
        state: JobState::Succeeded,
        effect_outcome: Some("completed"),
        cancel_requested: false,
        commit_boundaries: Some(&[]),
        recovery_verdict: None,
        recovery_reason: None,
        error: None,
        committed_rows: Some(1200),
        unknown_rows: Some(0),
    });
    assert_eq!(verdict.severity, VerdictSeverity::Uncertain);
    assert!(!verdict.completed, "uncertainty blocks the clean success");
    assert_eq!(verdict.uncertainty, UncertaintyReason::MissingEvidence);
    assert!(verdict.requires_reconcile);
    assert_eq!(verdict.verified_boundaries, 0);
    assert_eq!(verdict.unverified_boundaries, 0);
}

#[test]
fn an_unverified_boundary_fails_closed_even_on_a_completed_outcome() {
    let boundaries = vec![boundary("stage-1", vec![])];
    let verdict = derive_migration_job_verdict(&verdict_input(
        JobState::Succeeded,
        Some("completed"),
        &boundaries,
    ));
    assert_eq!(verdict.uncertainty, UncertaintyReason::MissingEvidence);
    assert!(!verdict.completed);
    assert_eq!(verdict.unverified_boundaries, 1);
    assert_eq!(verdict.verified_boundaries, 0);
    assert_eq!(verdict.severity, VerdictSeverity::Uncertain);
}

#[test]
fn unknown_rows_without_a_boundary_are_missing_evidence() {
    let verdict = derive_migration_job_verdict(&MigrationJobVerdictInput {
        state: JobState::Failed,
        effect_outcome: Some("rolledBack"),
        cancel_requested: false,
        commit_boundaries: Some(&[]),
        recovery_verdict: None,
        recovery_reason: None,
        error: None,
        committed_rows: Some(0),
        unknown_rows: Some(7),
    });
    assert_eq!(verdict.uncertainty, UncertaintyReason::MissingEvidence);
    assert!(verdict.requires_reconcile);
}

#[test]
fn effect_outcome_unknown_and_recovery_verdicts_fail_closed() {
    let out = derive_migration_job_verdict(&verdict_input(
        JobState::Failed,
        Some("unknown"),
        &[boundary("s", vec!["EVIDENCE_ROWS"])],
    ));
    assert_eq!(out.uncertainty, UncertaintyReason::EffectOutcomeUnknown);

    let mut input = verdict_input(JobState::Failed, Some("rolledBack"), &[]);
    input.recovery_verdict = Some("requireManualReview");
    let out = derive_migration_job_verdict(&input);
    assert_eq!(out.uncertainty, UncertaintyReason::ManualReviewRequired);
    assert_eq!(out.severity, VerdictSeverity::Uncertain);

    let mut input = verdict_input(JobState::Failed, Some("rolledBack"), &[]);
    input.recovery_verdict = Some("reject");
    let out = derive_migration_job_verdict(&input);
    assert_eq!(out.uncertainty, UncertaintyReason::RecoveryRejected);

    let mut input = verdict_input(JobState::Failed, Some("rolledBack"), &[]);
    input.recovery_verdict = Some("somethingNew");
    let out = derive_migration_job_verdict(&input);
    assert_eq!(out.uncertainty, UncertaintyReason::RecoveryRejected);
}

#[test]
fn no_checkpoint_is_matched_case_insensitively() {
    let mut input = verdict_input(JobState::Succeeded, Some("completed"), &[]);
    input.recovery_verdict = Some("resumeAfterVerify");
    input.recovery_reason = Some("NO CHECKPOINT was recorded for this job");
    let out = derive_migration_job_verdict(&input);
    assert_eq!(out.uncertainty, UncertaintyReason::NoCheckpoint);
    assert!(!out.completed);
}

#[test]
fn not_executed_clears_the_fence_only_for_the_two_proofless_cases() {
    let mut input = verdict_input(JobState::Cancelled, Some("notStarted"), &[]);
    input.recovery_verdict = Some("notExecuted");
    input.recovery_reason = Some("notDispatchedAfterRestart");
    let out = derive_migration_job_verdict(&input);
    assert_eq!(out.uncertainty, UncertaintyReason::None);
    assert!(!out.completed, "notStarted is not a completion");
    assert_eq!(
        out.severity,
        VerdictSeverity::Partial,
        "the pickSeverity quirk: none -> partial"
    );

    let mut input = verdict_input(JobState::Cancelled, Some("rolledBack"), &[]);
    input.recovery_verdict = Some("notExecuted");
    input.recovery_reason = Some("noCommittedWrites");
    let out = derive_migration_job_verdict(&input);
    assert_eq!(out.uncertainty, UncertaintyReason::None);

    let mut input = verdict_input(JobState::Cancelled, Some("partiallyApplied"), &[]);
    input.recovery_verdict = Some("notExecuted");
    input.recovery_reason = Some("anythingElse");
    let out = derive_migration_job_verdict(&input);
    assert_eq!(out.uncertainty, UncertaintyReason::RecoveryRejected);

    let mut input = verdict_input(JobState::Cancelled, Some("notStarted"), &[]);
    input.recovery_verdict = Some("notExecuted");
    input.recovery_reason = Some("notDispatchedAfterRestart");
    input.committed_rows = Some(1);
    let out = derive_migration_job_verdict(&input);
    assert_eq!(out.uncertainty, UncertaintyReason::RecoveryRejected);
}

#[test]
fn cancel_request_dispositions_settle_the_four_ways() {
    let mut input = verdict_input(JobState::Running, Some("completed"), &[]);
    input.cancel_requested = true;
    let out = derive_migration_job_verdict(&input);
    assert_eq!(
        out.cancel_disposition.as_str(),
        "requestedInFlight",
        "{:?}",
        out.cancel_disposition
    );
    assert_eq!(out.severity, VerdictSeverity::Partial);

    let mut input = verdict_input(JobState::Cancelled, Some("completed"), &[]);
    input.cancel_requested = true;
    let out = derive_migration_job_verdict(&input);
    assert_eq!(out.cancel_disposition.as_str(), "settledCompleted");
    assert_eq!(
        out.severity,
        VerdictSeverity::Ok,
        "settledCompleted is not a failure"
    );

    let mut input = verdict_input(JobState::Cancelled, Some("rolledBack"), &[]);
    input.cancel_requested = true;
    let out = derive_migration_job_verdict(&input);
    assert_eq!(out.cancel_disposition.as_str(), "settledRolledBack");
    assert_eq!(out.severity, VerdictSeverity::Failed);

    let mut input = verdict_input(JobState::Cancelled, Some("unknown"), &[]);
    input.cancel_requested = true;
    let out = derive_migration_job_verdict(&input);
    assert_eq!(out.cancel_disposition.as_str(), "settledUnknown");
    assert!(out.requires_reconcile, "settledUnknown forces a reconcile");
    assert_eq!(out.severity, VerdictSeverity::Uncertain);

    let mut input = verdict_input(JobState::Cancelled, None, &[]);
    input.cancel_requested = true;
    let out = derive_migration_job_verdict(&input);
    assert_eq!(out.cancel_disposition.as_str(), "notStarted");
    assert_eq!(out.severity, VerdictSeverity::Failed);

    let boundaries = vec![boundary("stage-1", vec!["EVIDENCE_ROWS"])];
    let mut input = verdict_input(JobState::Cancelled, None, &boundaries);
    input.cancel_requested = true;
    let out = derive_migration_job_verdict(&input);
    assert_eq!(out.cancel_disposition.as_str(), "settledPartially");
}

#[test]
fn a_failed_state_or_a_terminal_error_is_the_failed_severity() {
    let out =
        derive_migration_job_verdict(&verdict_input(JobState::Failed, Some("rolledBack"), &[]));
    assert_eq!(out.severity, VerdictSeverity::Failed);

    let mut input = verdict_input(JobState::Succeeded, Some("rolledBack"), &[]);
    input.error = Some("boom");
    let out = derive_migration_job_verdict(&input);
    assert_eq!(
        out.severity,
        VerdictSeverity::Failed,
        "an error outranks a non-completed outcome"
    );

    let mut input = verdict_input(JobState::Succeeded, Some("completed"), &[]);
    input.error = Some("boom");
    let out = derive_migration_job_verdict(&input);
    assert_eq!(
        out.severity,
        VerdictSeverity::Ok,
        "React: completed outranks hasError"
    );
}

#[test]
fn is_migration_job_in_flight_covers_only_queued_and_running() {
    assert!(is_migration_job_in_flight(&JobState::Queued));
    assert!(is_migration_job_in_flight(&JobState::Running));
    for state in [JobState::Succeeded, JobState::Failed, JobState::Cancelled] {
        assert!(!is_migration_job_in_flight(&state));
    }
}


#[test]
fn the_three_locale_keys_the_component_reads_exist() {
    assert!(has("transfer.job.restoredTitle"));
    assert!(has("transfer.job.detailsLoading"));
    assert!(has("transfer.job.detailsUnavailable"));
}
