use crate::components::migration::{
    migration_job_verdict_panel::{
        CancelDisposition, CommitBoundary, MigrationJobVerdict, UncertaintyReason, VerdictSeverity,
    },
    progress::Progress,
};
use datazen_ui_api::JobState;

pub type JobProgress = Progress;

pub fn is_migration_job_in_flight(state: &JobState) -> bool {
    state.is_active()
}

pub struct MigrationJobVerdictInput<'a> {
    pub state: JobState,
    pub effect_outcome: Option<&'a str>,
    pub cancel_requested: bool,
    pub commit_boundaries: Option<&'a [CommitBoundary]>,
    pub recovery_verdict: Option<&'a str>,
    pub recovery_reason: Option<&'a str>,
    pub error: Option<&'a str>,
    pub committed_rows: Option<u64>,
    pub unknown_rows: Option<u64>,
}

fn derive_cancel_disposition(
    effect_outcome: Option<&str>,
    cancel_requested: bool,
    boundaries: Option<&[CommitBoundary]>,
    in_flight: bool,
) -> CancelDisposition {
    if !cancel_requested {
        return CancelDisposition::None;
    }
    if in_flight {
        return CancelDisposition::RequestedInFlight;
    }
    let committed = boundaries.map_or(0, |list| list.len()) > 0;
    match effect_outcome {
        Some("completed") => CancelDisposition::SettledCompleted,
        Some("rolledBack") => CancelDisposition::SettledRolledBack,
        Some("partiallyApplied") => CancelDisposition::SettledPartially,
        Some("unknown") => CancelDisposition::SettledUnknown,
        _ => {
            if committed {
                CancelDisposition::SettledPartially
            } else {
                CancelDisposition::NotStarted
            }
        }
    }
}

fn derive_uncertainty(
    effect_outcome: Option<&str>,
    recovery_verdict: Option<&str>,
    recovery_reason: Option<&str>,
    unverified_boundaries: u64,
    has_unbacked_commit: bool,
    has_write_evidence: bool,
) -> UncertaintyReason {
    if effect_outcome == Some("unknown") {
        return UncertaintyReason::EffectOutcomeUnknown;
    }
    if recovery_verdict == Some("requireManualReview") {
        return UncertaintyReason::ManualReviewRequired;
    }
    if recovery_verdict == Some("reject") {
        return UncertaintyReason::RecoveryRejected;
    }
    if recovery_verdict == Some("notExecuted") {
        let restart_before_dispatch = effect_outcome == Some("notStarted")
            && recovery_reason == Some("notDispatchedAfterRestart");
        let no_committed_writes = matches!(effect_outcome, Some("notStarted") | Some("rolledBack"))
            && recovery_reason == Some("noCommittedWrites");
        if (!restart_before_dispatch && !no_committed_writes) || has_write_evidence {
            return UncertaintyReason::RecoveryRejected;
        }
    }
    if let Some(verdict) = recovery_verdict {
        if verdict != "resumeAfterVerify" && verdict != "notExecuted" {
            return UncertaintyReason::RecoveryRejected;
        }
    }
    if let Some(reason) = recovery_reason {
        if reason.to_lowercase().contains("no checkpoint") {
            return UncertaintyReason::NoCheckpoint;
        }
    }
    if has_unbacked_commit {
        return UncertaintyReason::MissingEvidence;
    }
    if unverified_boundaries > 0 {
        return UncertaintyReason::MissingEvidence;
    }
    UncertaintyReason::None
}

fn pick_severity(
    in_flight: bool,
    uncertainty: UncertaintyReason,
    completed: bool,
    state: &JobState,
    cancel_disposition: CancelDisposition,
    has_error: bool,
) -> VerdictSeverity {
    if uncertainty != UncertaintyReason::None {
        return VerdictSeverity::Uncertain;
    }
    if completed {
        return VerdictSeverity::Ok;
    }
    if in_flight {
        return VerdictSeverity::Partial;
    }
    if has_error || *state == JobState::Failed {
        return VerdictSeverity::Failed;
    }
    match cancel_disposition {
        CancelDisposition::NotStarted => VerdictSeverity::Failed,
        CancelDisposition::SettledRolledBack => VerdictSeverity::Failed,
        CancelDisposition::SettledCompleted => VerdictSeverity::Ok,
        CancelDisposition::SettledPartially => VerdictSeverity::Partial,
        CancelDisposition::SettledUnknown => VerdictSeverity::Uncertain,
        CancelDisposition::RequestedInFlight => VerdictSeverity::Partial,
        CancelDisposition::None => VerdictSeverity::Partial,
    }
}

pub fn derive_migration_job_verdict(input: &MigrationJobVerdictInput<'_>) -> MigrationJobVerdict {
    let boundaries = input.commit_boundaries.unwrap_or(&[]);
    let verified_boundaries = boundaries
        .iter()
        .filter(|boundary| !boundary.evidence.is_empty())
        .count() as u64;
    let unverified_boundaries = boundaries.len() as u64 - verified_boundaries;
    let in_flight = is_migration_job_in_flight(&input.state);
    let cancel_disposition = derive_cancel_disposition(
        input.effect_outcome,
        input.cancel_requested,
        input.commit_boundaries,
        in_flight,
    );
    let uncertainty = derive_uncertainty(
        input.effect_outcome,
        input.recovery_verdict,
        input.recovery_reason,
        unverified_boundaries,
        boundaries.is_empty()
            && (input.committed_rows.unwrap_or(0) > 0 || input.unknown_rows.unwrap_or(0) > 0),
        !boundaries.is_empty()
            || input.committed_rows.unwrap_or(0) > 0
            || input.unknown_rows.unwrap_or(0) > 0,
    );
    let completed = input.effect_outcome == Some("completed")
        && unverified_boundaries == 0
        && !in_flight
        && uncertainty == UncertaintyReason::None;
    let severity = pick_severity(
        in_flight,
        uncertainty,
        completed,
        &input.state,
        cancel_disposition,
        input.error.is_some(),
    );
    MigrationJobVerdict {
        severity,
        cancel_disposition,
        completed,
        verified_boundaries,
        unverified_boundaries,
        uncertainty,
        requires_reconcile: in_flight
            || uncertainty != UncertaintyReason::None
            || cancel_disposition == CancelDisposition::SettledUnknown,
    }
}
