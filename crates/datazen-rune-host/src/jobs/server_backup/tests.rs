use super::*;
use datazen::jobs::CancelToken;
use datazen_ui_api::ProgressSnapshot;
use std::sync::Mutex;

#[test]
fn reports_driver_object_and_defers_done_until_publication() {
    let job = Arc::new(FileJob(
        Mutex::new(ProgressSnapshot {
            job: 1,
            status: "running".into(),
            percent: 0,
            log: Vec::new(),
            backup_progress: None,
        }),
        CancelToken::new(),
    ));
    let sink = Progress(job.clone());
    let event = DumpProgress {
        current: 1,
        total: 2,
        object_name: "customers".into(),
        phase: DumpPhase::Object,
    };
    sink.backup_progress(event.clone());
    assert_eq!(job.snapshot().percent, 45);
    assert_eq!(
        job.snapshot().backup_progress,
        Some(BackupProgress {
            current: 1,
            total: 2,
            object_name: "customers".into(),
            phase: BackupProgressPhase::Object,
        })
    );

    sink.backup_progress(DumpProgress {
        phase: DumpPhase::Writing,
        ..event.clone()
    });
    assert_eq!(job.snapshot().percent, 95);
    sink.backup_progress(DumpProgress {
        phase: DumpPhase::Done,
        ..event
    });
    assert_eq!(job.snapshot().status, "running");
    assert_eq!(job.snapshot().percent, 95);
}
