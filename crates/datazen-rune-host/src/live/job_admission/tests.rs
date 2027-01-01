use super::*;

#[test]
fn a_poisoned_queue_rejects_the_request_without_panicking() {
    let dir = tempfile::tempdir().unwrap();
    let repo =
        crate::store::FileConnectionRepository::open(&dir.path().join("connections.json"))
            .unwrap();
    let mut adapter = LiveAdapter::new(Arc::new(repo));
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = adapter.jobs.lock().unwrap();
        panic!("simulated sender failure");
    }));
    assert!(failed.is_err() && adapter.jobs.is_poisoned());
    assert!(!adapter.begin_job(AdapterJob::OpenConnection {
        generation: 1,
        id: "unavailable".into(),
    }));
}
