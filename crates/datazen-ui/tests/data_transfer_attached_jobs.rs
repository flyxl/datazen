//! Migration counter parsing, ordering, and the common job state.
use datazen_ui::i18n::{has, t};
use datazen_ui::views::{
    job_counter_or_zero, progress_counts_text, read_job_counter, JobCounter, JobProgress, JobState,
};

fn counter(value: u64) -> Option<JobCounter> {
    Some(JobCounter::Number(value as f64))
}

#[test]
fn read_job_counter_accepts_numbers_and_text() {
    assert_eq!(read_job_counter(Some(&JobCounter::Number(8.0))), Some(8));
    // `Math.trunc`, not rounding.
    assert_eq!(read_job_counter(Some(&JobCounter::Number(8.9))), Some(8));
    assert_eq!(read_job_counter(Some(&JobCounter::Number(-0.0))), Some(0));
    assert_eq!(
        read_job_counter(Some(&JobCounter::Text("8".to_string()))),
        Some(8)
    );
    // Leading zeros normalize, as `BigInt("007")` does.
    assert_eq!(
        read_job_counter(Some(&JobCounter::Text("007".to_string()))),
        Some(7)
    );
    // The largest safe integer survives as a string; one past it does not
    // (the string branch keeps React's `Number.isSafeInteger` gate).
    assert_eq!(
        read_job_counter(Some(&JobCounter::Text("9007199254740991".to_string()))),
        Some(9_007_199_254_740_991)
    );
    assert_eq!(
        read_job_counter(Some(&JobCounter::Number(9_007_199_254_740_991.0))),
        Some(9_007_199_254_740_991)
    );
    // The number branch has NO safe-integer gate (React: only
    // `Number.isFinite(value) && value >= 0`, then `Math.trunc`), so 2^53
    // — and 10^16 — read as themselves.
    assert_eq!(
        read_job_counter(Some(&JobCounter::Number(9_007_199_254_740_992.0))),
        Some(9_007_199_254_740_992)
    );
    assert_eq!(
        read_job_counter(Some(&JobCounter::Number(10_000_000_000_000_000.0))),
        Some(10_000_000_000_000_000)
    );
}

#[test]
fn read_job_counter_trims_js_whitespace_before_the_digit_check() {
    assert_eq!(
        read_job_counter(Some(&JobCounter::Text("  8\t".to_string()))),
        Some(8)
    );
    // U+FEFF is whitespace to JS `trim` but not to Rust `is_whitespace`.
    assert_eq!(
        read_job_counter(Some(&JobCounter::Text("\u{FEFF}8".to_string()))),
        Some(8)
    );
}

#[test]
fn read_job_counter_rejects_what_react_rejects() {
    assert_eq!(read_job_counter(None), None);
    assert_eq!(read_job_counter(Some(&JobCounter::Number(-1.0))), None);
    assert_eq!(read_job_counter(Some(&JobCounter::Number(f64::NAN))), None);
    assert_eq!(
        read_job_counter(Some(&JobCounter::Number(f64::INFINITY))),
        None
    );
    // The safe-integer gate lives on the string branch only.
    assert_eq!(
        read_job_counter(Some(&JobCounter::Text("9007199254740993".to_string()))),
        None
    );
    // Twenty-three digits pass the digit check but overflow u64, so the
    // parse itself refuses — still `None`, never a wrap or a panic.
    assert_eq!(
        read_job_counter(Some(&JobCounter::Text(
            "99999999999999999999999".to_string()
        ))),
        None
    );
    assert_eq!(
        read_job_counter(Some(&JobCounter::Text(String::new()))),
        None
    );
    assert_eq!(
        read_job_counter(Some(&JobCounter::Text("  ".to_string()))),
        None
    );
    assert_eq!(
        read_job_counter(Some(&JobCounter::Text("-3".to_string()))),
        None
    );
    assert_eq!(
        read_job_counter(Some(&JobCounter::Text("8.5".to_string()))),
        None
    );
    assert_eq!(
        read_job_counter(Some(&JobCounter::Text("8e3".to_string()))),
        None
    );
    assert_eq!(
        read_job_counter(Some(&JobCounter::Text("８".to_string()))),
        None,
        "full-width digits are not ASCII digits"
    );
}

#[test]
fn job_counter_or_zero_falls_back_to_zero() {
    assert_eq!(job_counter_or_zero(None), 0);
    assert_eq!(
        job_counter_or_zero(Some(&JobCounter::Text("nope".to_string()))),
        0
    );
    assert_eq!(job_counter_or_zero(Some(&JobCounter::Number(3.0))), 3);
}

#[test]
fn progress_counts_text_joins_five_buckets_in_order() {
    assert_eq!(
        progress_counts_text(&JobProgress {
            read: counter(8),
            converted: counter(6),
            attempted: counter(4),
            committed: counter(2),
            unknown: counter(0),
        }),
        "8 / 6 / 4 / 2 / 0"
    );
    let mut progress = JobProgress::default();
    progress.read = counter(1);
    progress.unknown = Some(JobCounter::Text("bad".to_string()));
    assert_eq!(progress_counts_text(&progress), "1 / 0 / 0 / 0 / 0");
    assert_eq!(
        progress_counts_text(&JobProgress::default()),
        "0 / 0 / 0 / 0 / 0"
    );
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
