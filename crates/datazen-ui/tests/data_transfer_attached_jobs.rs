//! Exact migration counters, ordering, and the common job state.
use datazen_ui::i18n::{has, t};
use datazen_ui::views::{JobProgress, JobState};

#[test]
fn progress_counts_text_joins_five_buckets_in_order() {
    assert_eq!(
        JobProgress {
            read: Some(8),
            converted: Some(6),
            attempted: Some(4),
            committed: Some(2),
            unknown: Some(0),
        }.counts(),
        "8 / 6 / 4 / 2 / 0"
    );
    assert_eq!(JobProgress {
        read: Some(1),
        unknown: Some(0),
        ..Default::default()
    }.counts(), "1 / — / — / — / 0");
    assert_eq!(JobProgress::default().counts(), "— / — / — / — / —");
}

// ---- pure helpers: state labels, filter, disposition ----

#[test]
fn job_state_round_trips_its_wire_spelling() {
    for (value, spelling) in [
        (JobState::Queued, "queued"),
        (JobState::Running, "running"),
        (JobState::Succeeded, "succeeded"),
        (JobState::Failed, "failed"),
        (JobState::Cancelled, "cancelled"),
    ] {
        assert_eq!(value.as_str(), spelling);
        assert_eq!(JobState::from_str(spelling), Some(value));
    }
    assert_eq!(JobState::from_str("done"), None);
    assert_eq!(JobState::from_str(""), None);
}

#[test]
fn every_attached_jobs_key_resolves() {
    for key in [
        "transfer.job.attachedTitle",
        "migration.progress.counts",
        "migration.cancel.requestedInFlight",
        "migration.cancel.unknownJob",
        "transfer.cancel",
    ] {
        assert!(has(key), "{key} is missing from the locale packs");
        assert_ne!(t(key), key, "{key} echoes instead of translating");
    }
}
