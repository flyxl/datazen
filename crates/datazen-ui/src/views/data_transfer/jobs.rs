//! Sync progress and database-transfer verdicts for the mounted migration wizard.
use crate::components::migration::{
    migration_job_verdict_panel::{
        CancelDisposition, CommitBoundary, MigrationJobVerdict, UncertaintyReason, VerdictSeverity,
    },
    progress::{decimal, Progress},
};
use datazen_ui_api::JobState;

/// The two runtime forms a progress bucket can arrive in. React types the
/// bucket `Counter` (a decimal string on the wire — the Rust counter
/// serializes with `collect_str`) but `readJobCounter` also accepts a JSON
/// number, so the value keeps the forms distinct instead of stringifying up
/// front.
#[derive(Clone, Debug, PartialEq)]
pub enum JobCounter {
    /// A JSON number.
    Number(f64),
    /// A decimal string — the encoding Rust actually emits.
    Text(String),
}

pub type JobProgress = Progress<JobCounter>;

pub fn read_job_counter(value: Option<&JobCounter>) -> Option<u64> {
    match value? {
        JobCounter::Number(n) => (n.is_finite() && *n >= 0.0).then(|| n.trunc() as u64),
        JobCounter::Text(text) => {
            decimal(text.trim_matches(|c: char| c.is_whitespace() || c == '\u{FEFF}'))
        }
    }
}

pub fn job_counter_or_zero(value: Option<&JobCounter>) -> u64 {
    read_job_counter(value).unwrap_or(0)
}

pub fn progress_counts_text(progress: &JobProgress) -> String {
    progress.counts(|value| job_counter_or_zero(value.as_ref()))
}

/// React `isMigrationJobInFlight` (`lib/migrationJobVerdict.ts:151-153`):
/// true while the Job is still queued or running.
pub fn is_migration_job_in_flight(state: &JobState) -> bool {
    state.is_active()
}

/// React `MigrationJobVerdictInput` (`lib/migrationJobVerdict.ts:73-92`).
/// `state` is the closed five-state enum of the Job wire; the effect
/// outcome stays the raw wire string because every React consumer of it
/// takes `EffectOutcome | string | null` and matches on the literal
/// spellings.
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

/// React `deriveCancelDisposition` (`lib/migrationJobVerdict.ts:162-187`),
/// line for line. The `cancelled` / `partial` booleans the old command
/// returned are not inputs on purpose: they cannot distinguish "cancelled
/// before writing" from "cancelled after committing".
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
        // The write finished before the cancel landed; reporting this as
        // "cancelled" would be the exact lie the cancel model forbids.
        Some("completed") => CancelDisposition::SettledCompleted,
        Some("rolledBack") => CancelDisposition::SettledRolledBack,
        Some("partiallyApplied") => CancelDisposition::SettledPartially,
        Some("unknown") => CancelDisposition::SettledUnknown,
        // `notStarted`, an absent outcome, or an unknown string. A
        // committed boundary still contradicts "nothing happened".
        _ => {
            if committed {
                CancelDisposition::SettledPartially
            } else {
                CancelDisposition::NotStarted
            }
        }
    }
}

/// React `deriveUncertainty` (`lib/migrationJobVerdict.ts:193-241`), line
/// for line. Recovery adjudication: anything other than
/// `resumeAfterVerify` means the backend refuses to certify the write.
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
    // Only explicit backend proofs may clear the fence. A restart before
    // dispatch and a confirmed no-write/rollback outcome both require zero
    // committed or unknown rows and no commit boundaries.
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
    // A recorded reason is the fail-closed evidence even when the verdict
    // itself stays optimistic; "no checkpoint was recorded" is the
    // canonical one (`/no checkpoint/i`).
    if let Some(reason) = recovery_reason {
        if reason.to_lowercase().contains("no checkpoint") {
            return UncertaintyReason::NoCheckpoint;
        }
    }
    // Rows without a boundary behind them are an evidence gap, checked
    // before the per-boundary count because a structurally empty list
    // would otherwise make this unreachable.
    if has_unbacked_commit {
        return UncertaintyReason::MissingEvidence;
    }
    if unverified_boundaries > 0 {
        return UncertaintyReason::MissingEvidence;
    }
    UncertaintyReason::None
}

/// React `pickSeverity` (`lib/migrationJobVerdict.ts:303-330`), line for
/// line — including its final quirk: the `none` / default arm returns
/// `'partial'` for *both* branches of
/// `input.state === 'succeeded' ? 'partial' : 'partial'`.
fn pick_severity(
    in_flight: bool,
    uncertainty: UncertaintyReason,
    completed: bool,
    state: &JobState,
    cancel_disposition: CancelDisposition,
    has_error: bool,
) -> VerdictSeverity {
    // Uncertainty outranks everything: an undecided verdict must never be
    // presented as a clean one.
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
        // Completed on its own merits; `completed` above already returned 'ok'.
        CancelDisposition::SettledCompleted => VerdictSeverity::Ok,
        CancelDisposition::SettledPartially => VerdictSeverity::Partial,
        CancelDisposition::SettledUnknown => VerdictSeverity::Uncertain,
        CancelDisposition::RequestedInFlight => VerdictSeverity::Partial,
        // React's `case 'none': default:` — both ternary arms are 'partial'.
        CancelDisposition::None => VerdictSeverity::Partial,
    }
}

/// React `deriveMigrationJobVerdict` (`lib/migrationJobVerdict.ts:241-278`),
/// line for line: folds the raw Job verdict into the state a user is shown.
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
        // A commit is only trustworthy when a boundary backs it. Rows with
        // no boundary at all are strictly worse than a boundary missing its
        // `EVIDENCE_*` markers, and both must fail closed.
        boundaries.is_empty()
            && (input.committed_rows.unwrap_or(0) > 0 || input.unknown_rows.unwrap_or(0) > 0),
        !boundaries.is_empty()
            || input.committed_rows.unwrap_or(0) > 0
            || input.unknown_rows.unwrap_or(0) > 0,
    );
    // "Completed" means finished *and* certifiable. An `effectOutcome` of
    // `completed` alone is the backend's progress flag, not proof — letting
    // it pass while uncertainty is open is how an unverifiable write gets
    // presented as a clean success.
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
