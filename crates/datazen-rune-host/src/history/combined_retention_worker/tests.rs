use super::*;
use datazen::history::{QueryHistoryEntry, QueryHistoryRepository};
use std::{fs, os::unix::fs::OpenOptionsExt};

#[test]
fn faults_after_review_report_real_scope_counts_and_never_retry() {
    let root = tempfile::tempdir().unwrap();
    let query_path = root.path().join("query-history.json");
    let flow_path = root.path().join("workflow-run-history.json");
    let definitions = root.path().join("workflows.json");
    fs::write(&definitions, b"untouched").unwrap();
    let query = FileQueryHistory::open(&query_path).unwrap();
    futures_executor::block_on(query.add(QueryHistoryEntry {
        id: "q".into(),
        connection_id: "owned".into(),
        database: "main".into(),
        schema: None,
        sql: "SELECT 1".into(),
        executed_at: chrono::DateTime::from_timestamp(0, 0).unwrap(),
        execution_time_ms: 0,
        rows_affected: None,
        success: true,
        error_message: None,
    }))
    .unwrap();
    let fixture = br#"[{"id":"w","workflowId":"owned","workflowName":"Original","variables":{},"result":{"success":true,"finalOutput":"","steps":[],"totalTimeMs":1},"createdAt":"2020-04-01T00:00:00Z"}]"#;
    fs::write(&flow_path, fixture).unwrap();
    let workflow = FileWorkflowRunHistory::open(&flow_path);
    let old_query = fs::read(&query_path).unwrap();
    let owner = Owner {
        surface: Surface::Settings,
        epoch: 1,
        operation_serial: 4,
    };
    let mut controller = Controller::default();
    let wrong_surface = Owner {
        surface: Surface::GlobalHistory,
        ..owner
    };
    assert_eq!(
        controller.handle(
            &query,
            &workflow,
            wrong_surface,
            Request::Review {
                choice: Choice::ClearAll
            }
        ),
        Err(Error::Invalid)
    );
    let review = |controller: &mut Controller| match controller
        .handle(
            &query,
            &workflow,
            owner,
            Request::Review {
                choice: Choice::ClearAll,
            },
        )
        .unwrap()
    {
        Outcome::Reviewed {
            nonce: Some(nonce),
            cutoff_utc: None,
            query_count: 1,
            workflow_count: 1,
        } => nonce,
        _ => panic!("two genuine candidates"),
    };

    let first = review(&mut controller);
    let changed = String::from_utf8(fixture.to_vec())
        .unwrap()
        .replace("Original", "Changed");
    fs::write(&flow_path, &changed).unwrap();
    assert_eq!(
        controller.handle(&query, &workflow, owner, Request::Confirm { nonce: first }),
        Err(Error::Stale)
    );
    assert_eq!(fs::read(&query_path).unwrap(), old_query);
    assert_eq!(fs::read_to_string(&flow_path).unwrap(), changed);
    assert!(!flow_path.with_added_extension("lock").exists());

    let second = review(&mut controller);
    let lock = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(flow_path.with_added_extension("lock"))
        .unwrap();
    lock.try_lock().unwrap();
    assert_eq!(
        controller.handle(
            &query,
            &workflow,
            owner,
            Request::Confirm {
                nonce: second.clone()
            }
        ),
        Ok(Outcome::Completed {
            query: ScopeResult::Committed(1),
            workflow: ScopeResult::Failed(Error::Busy)
        })
    );
    assert_eq!(
        controller.handle(&query, &workflow, owner, Request::Confirm { nonce: second }),
        Err(Error::Stale)
    );
    assert_eq!(fs::read(&query_path).unwrap(), b"[]");
    assert_eq!(fs::read_to_string(&flow_path).unwrap(), changed);
    assert_eq!(fs::read(&definitions).unwrap(), b"untouched");
}
