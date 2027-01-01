use super::*;

#[test]
fn commit_jobs_write_through_the_use_case_and_read_back() {
    let dir = temp_dir("commit");
    let mut adapter = opened_adapter(&dir);

    // The page the grid would have loaded: the driver's primary key rides
    // along (N6).
    assert!(adapter.begin_job(AdapterJob::ReadTable {
        generation: 2,
        table: "users".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        structured: vec![],
    }));
    let page = poll_read(&mut adapter).expect("the read answers");
    assert_eq!(
        page.primary_key,
        vec!["id".to_string()],
        "the driver's PK rides the page"
    );

    // One edited row, as the grid's commit batch would build it: the PK
    // value the page showed, the original the page loaded, the new value.
    let batch = datazen_ui_api::CellEditBatch {
        requires_typed_page: false,
        table: "users".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        rows: vec![datazen_ui_api::RowEdit {
            delete_originals: None,
            binary_changes: Vec::new(),
            index: 0,
            identity: vec![("id".into(), page.rows[0][0].clone())],
            changes: vec![(
                "name".into(),
                Some(page.rows[0][1].clone()),
                Some("renamed".into()),
            )],
        }],
    };
    assert!(adapter.begin_job(AdapterJob::CommitCells {
        generation: 3,
        batch
    }));
    let landed = poll_commit(&mut adapter).expect("the commit lands");
    assert_eq!(landed, 1, "one row landed");

    // The next read shows the stored value: a real UPDATE went through.
    assert!(adapter.begin_job(AdapterJob::ReadTable {
        generation: 4,
        table: "users".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        structured: vec![],
    }));
    let page = poll_read(&mut adapter).expect("the read-back answers");
    assert_eq!(page.rows[0][1], "renamed", "the committed value reads back");
    assert_eq!(page.rows[1][1], "user-01", "the other rows are untouched");

    // A change to a column the table does not have is a failure sentence,
    // not a silent no-op.
    let bad = datazen_ui_api::CellEditBatch {
        requires_typed_page: false,
        table: "users".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        rows: vec![datazen_ui_api::RowEdit {
            delete_originals: None,
            binary_changes: Vec::new(),
            index: 1,
            identity: vec![("id".into(), "1".into())],
            changes: vec![(
                "no_such_column".into(),
                Some(String::new()),
                Some("x".into()),
            )],
        }],
    };
    assert!(adapter.begin_job(AdapterJob::CommitCells {
        generation: 5,
        batch: bad
    }));
    let error = poll_commit(&mut adapter).expect_err("an unknown column fails");
    assert!(!error.is_empty(), "the failure carries a sentence: {error}");
}

#[test]
fn reviewed_edit_cannot_follow_a_reopened_same_id_sqlite_pool() {
    let dir = temp_dir("review-owner-reopened");
    let mut adapter = opened_adapter(&dir);
    let batch = datazen_ui_api::CellEditBatch {
        requires_typed_page: false,
        table: "users".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        rows: vec![datazen_ui_api::RowEdit {
            delete_originals: None,
            binary_changes: Vec::new(),
            index: 0,
            identity: vec![("id".into(), "0".into())],
            changes: vec![(
                "name".into(),
                Some("user-00".into()),
                Some("reviewed-name".into()),
            )],
        }],
    };
    let preview = |adapter: &mut LiveAdapter, nonce| {
        assert!(adapter.begin_job(AdapterJob::PreviewCells {
            nonce,
            generation: 0,
            batch: batch.clone()
        }));
        for _ in 0..300 {
            for answer in adapter.poll_jobs() {
                if let AdapterDelivery::CellPreviewRead {
                    nonce: answered,
                    result,
                } = answer
                {
                    assert_eq!(answered, nonce);
                    return result.unwrap().review;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("review preview did not deliver");
    };
    let previous = preview(&mut adapter, 20);
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 1,
        id: "live".into()
    }));
    poll_open(&mut adapter).expect("the same profile opens a different driver pool");
    let current = preview(&mut adapter, 21);
    // Same plan digest and profile revision, but different ownership.
    assert_eq!(current.config_revision, previous.config_revision);
    assert_eq!(
        current.fingerprint.rsplit(':').next(),
        previous.fingerprint.rsplit(':').next()
    );
    assert_ne!(current.fingerprint, previous.fingerprint);
    assert!(adapter.begin_job(AdapterJob::CommitReviewedCells {
        generation: 22,
        batch: batch.clone(),
        review: previous,
    }));
    assert_eq!(
        poll_commit(&mut adapter).unwrap_err(),
        "The reviewed connection changed. Preview the changes again."
    );
    assert!(adapter.begin_job(AdapterJob::CommitReviewedCells {
        generation: 23,
        batch,
        review: current
    }));
    assert_eq!(poll_commit(&mut adapter).unwrap(), 1);
}

#[test]
fn edit_fifo_refuses_superseded_pool_before_preview_or_either_commit_route() {
    let dir = temp_dir("edit-admission-stale-pool");
    let mut adapter = opened_adapter(&dir);
    let batch = datazen_ui_api::CellEditBatch {
        requires_typed_page: false,
        table: "users".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        rows: vec![datazen_ui_api::RowEdit {
            delete_originals: None,
            binary_changes: Vec::new(),
            index: 0,
            identity: vec![("id".into(), "0".into())],
            changes: vec![(
                "name".into(),
                Some("user-00".into()),
                Some("must-not-commit".into()),
            )],
        }],
    };
    let stale = || {
        let mut owner = QueuedSqlAdmission::snapshot(&adapter.session.lock().unwrap()).unwrap();
        owner.pool_id.push_str("-superseded");
        QueuedSqlAdmission::ExactSql(Some(owner))
    };
    for job in [
        HostJob::PreviewCells {
            nonce: 20,
            generation: 0,
            session: stale(),
            batch: batch.clone(),
        },
        HostJob::CommitCells {
            generation: 21,
            session: stale(),
            batch: batch.clone(),
            review: None,
        },
        HostJob::CommitCells {
            generation: 22,
            session: stale(),
            batch: batch.clone(),
            review: Some(datazen_ui_api::CellEditReview {
                fingerprint: "not-the-issue".into(),
                config_revision: 0,
            }),
        },
    ] {
        adapter.jobs.lock().unwrap().send(job).unwrap();
    }
    let mut replies = [false; 3];
    for _ in 0..300 {
        for answer in adapter.poll_jobs() {
            let (i, error) = match answer {
                AdapterDelivery::CellPreviewRead { nonce: 20, result } => (0, result.err()),
                AdapterDelivery::CommitCount {
                    generation: 21,
                    count,
                } => (1, count.err()),
                AdapterDelivery::CommitCount {
                    generation: 22,
                    count,
                } => (2, count.err()),
                _ => continue,
            };
            assert!(error.unwrap().starts_with("The SQL connection changed"));
            replies[i] = true;
        }
        if replies.iter().all(|received| *received) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(replies, [true; 3]);
    assert!(adapter.begin_job(AdapterJob::ReadTable {
        generation: 23,
        table: "users".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        structured: vec![],
    }));
    assert_eq!(poll_read(&mut adapter).unwrap().rows[0][1], "user-00");
}

#[test]
fn a_commit_without_identity_is_refused() {
    let dir = temp_dir("commit-no-identity");
    let mut adapter = opened_adapter(&dir);
    // The PK column missing from the identity: the use case's own gate
    // refuses it (grid.cell.noRowIdentity), not a host re-implementation.
    let batch = datazen_ui_api::CellEditBatch {
        requires_typed_page: false,
        table: "users".into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        rows: vec![datazen_ui_api::RowEdit {
            delete_originals: None,
            binary_changes: Vec::new(),
            index: 0,
            identity: Vec::new(),
            changes: vec![("name".into(), Some("user-00".into()), Some("x".into()))],
        }],
    };
    assert!(adapter.begin_job(AdapterJob::CommitCells {
        generation: 2,
        batch
    }));
    let error = poll_commit(&mut adapter).expect_err("a keyless change cannot commit");
    assert!(
        error.contains("noRowIdentity") || error.contains("primary key"),
        "the refusal names the missing identity: {error}"
    );
}

#[path = "table_editing/strict_page.rs"]
mod strict_page;
