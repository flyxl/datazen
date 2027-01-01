use super::*;

#[test]
fn failed_worker_replies_once_without_starting_the_command() {
    let (tx, rx) = mpsc::channel::<Result<(), String>>();
    let task = command(
        QueuedSqlAdmission::Legacy,
        tx,
        "unavailable",
        async |_, _| panic!("an unavailable worker must not run SQL"),
    );
    task(Worker::Unavailable);
    assert_eq!(rx.recv(), Ok(Err("unavailable".to_owned())));
    assert_eq!(rx.try_recv(), Err(mpsc::TryRecvError::Disconnected));
}

#[test]
fn execution_observes_the_original_admission_and_current_worker_session() {
    let live = Arc::new(Mutex::new(LiveSession::default()));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let (tx, rx) = mpsc::channel();
    let task = command(
        QueuedSqlAdmission::Unavailable,
        tx,
        "unavailable",
        async |live, owner| {
            assert!(matches!(owner, QueuedSqlAdmission::Unavailable));
            Ok(live.lock().unwrap().generation)
        },
    );
    live.lock().unwrap().generation = 9;
    task(Worker::Ready(&runtime, &live));
    assert_eq!(rx.recv(), Ok(Ok(9)));
    assert_eq!(rx.try_recv(), Err(mpsc::TryRecvError::Disconnected));
}
