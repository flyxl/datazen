//! The native DTO supplies exact integers; no JS-number bridge is involved.
use datazen_ui::components::migration::migration_job_verdict_panel::JobProgress as VerdictProgress;
use datazen_ui::views::JobProgress;
use datazen_ui_api::native_database_transfer::TransferProgress;

#[test]
fn native_transfer_progress_stays_exact_in_both_shared_component_paths() {
    let native = TransferProgress {
        read: u64::MAX,
        converted: 9_007_199_254_740_995,
        attempted: 9_007_199_254_740_994,
        committed: 9_007_199_254_740_993,
        unknown: 0,
    };
    let progress: VerdictProgress = JobProgress::from(&native);
    assert_eq!(progress.read, Some(native.read));
    assert_eq!(progress.converted, Some(native.converted));
    assert_eq!(progress.attempted, Some(native.attempted));
    assert_eq!(progress.committed, Some(native.committed));
    assert_eq!(progress.unknown, Some(0));
    assert_eq!(progress.counts(), "18446744073709551615 / 9007199254740995 / 9007199254740994 / 9007199254740993 / 0");
}
