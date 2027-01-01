use super::*;

#[test]
fn failure_replies_keep_fifo_owner_and_settle_the_direct_sql_channel() {
    let (job_tx, mut jobs) = tokio::sync::mpsc::unbounded_channel();
    let (answer_tx, answers) = std::sync::mpsc::channel();
    let (direct_tx, direct) = std::sync::mpsc::channel();
    assert!(job_tx
        .send(HostJob::OpenConnection {
            generation: 7,
            id: "first".into(),
        })
        .is_ok());
    assert!(job_tx
        .send(HostJob::SqlCommand(Box::new(move |worker| {
            direct_tx
                .send(matches!(worker, sql_jobs::Worker::Unavailable))
                .unwrap();
        })))
        .is_ok());
    assert!(job_tx
        .send(HostJob::OpenConnection {
            generation: 12,
            id: "second".into(),
        })
        .is_ok());
    drop(job_tx);
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    let retained =
        retained_time_display::Port::new(std::sync::Arc::new(std::sync::Mutex::new(None)));
    reject_pending(
        &mut jobs,
        &answer_tx,
        &std::io::Error::other("startup fixture"),
        #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
        &retained,
    );
    assert!(direct.try_recv().unwrap());
    for (want_generation, want_id) in [(7, "first"), (12, "second")] {
        let Ok(Deliver(AdapterDelivery::ConnectionOpened {
            generation,
            id,
            catalog: Err(message),
        })) = answers.try_recv()
        else {
            panic!("missing connection failure reply");
        };
        assert_eq!(generation, want_generation);
        assert_eq!(id, want_id);
        assert_eq!(message, "the job runtime did not start: startup fixture");
    }
    assert!(answers.try_recv().is_err());
}

#[test]
fn workflow_startup_rejections_settle_each_reply_kind_and_generation() {
    use super::super::{QueuedSqlAdmission, WorkflowRunTarget};

    let (job_tx, mut jobs) = tokio::sync::mpsc::unbounded_channel();
    let (answer_tx, answers) = std::sync::mpsc::channel();
    for (generation, target) in [
        (8, WorkflowRunTarget::LegacyName("named".into())),
        (12, WorkflowRunTarget::SavedId("exact-id".into())),
    ] {
        assert!(job_tx
            .send(HostJob::RunWorkflow {
                generation,
                target,
                session: QueuedSqlAdmission::Unavailable,
                scope: None,
                variables: Default::default(),
            })
            .is_ok());
    }
    drop(job_tx);
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    let retained =
        retained_time_display::Port::new(std::sync::Arc::new(std::sync::Mutex::new(None)));
    reject_pending(
        &mut jobs,
        &answer_tx,
        &std::io::Error::other("startup fixture"),
        #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
        &retained,
    );
    let notice = "the job runtime did not start: startup fixture";
    assert!(
        matches!(answers.try_recv(), Ok(Deliver(AdapterDelivery::WorkflowRun {
        generation: 8, results: Err(error),
    })) if error == notice)
    );
    assert!(
        matches!(answers.try_recv(), Ok(Deliver(AdapterDelivery::NativeWorkflowRun {
        generation: 12, results: Err(error),
    })) if error == notice)
    );
    assert!(answers.try_recv().is_err());
}

#[test]
fn successful_start_keeps_the_queued_request_for_the_live_worker() {
    let (job_tx, mut jobs) = tokio::sync::mpsc::unbounded_channel();
    let (answers, rx) = std::sync::mpsc::channel();
    assert!(job_tx
        .send(HostJob::OpenConnection {
            generation: 15,
            id: "fixture".into(),
        })
        .is_ok());
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    let retained =
        retained_time_display::Port::new(std::sync::Arc::new(std::sync::Mutex::new(None)));
    let runtime = open(
        &mut jobs,
        &answers,
        #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
        &retained,
    )
    .expect("worker runtime");
    assert!(matches!(
        runtime.block_on(jobs.recv()),
        Some(HostJob::OpenConnection { generation: 15, id }) if id == "fixture"
    ));
    assert!(rx.try_recv().is_err());
}
