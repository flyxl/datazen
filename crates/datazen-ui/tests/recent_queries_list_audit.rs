//! Owner and failure audit for the production recent-history preview.
//! The previous synthetic rerun/copy/relative-time fixture was never
//! mounted. Keyboard history actions are tested in the actual global modal.

#[path = "recent_queries/mounted.rs"]
mod mounted;

use mounted::*;

#[test]
fn mixed_preview_page_reports_read_error_and_never_renders_foreign_rows() {
    let (mut rt, probe) = runtime(true, true, false, (1440.0, 900.0));
    let epoch = probe.borrow().requests[0].0;
    let mut rows = page("local", &["own", "foreign"]);
    rows.entries[1].connection_id = "other".into();
    deliver(&mut rt, &probe, epoch, Ok(rows));
    assert!(rt.find("home-recent-preview-error").is_some());
    assert!(rt.find("home-recent-preview-rows").is_none());
    assert!(rt.find("home-recent-preview-sql-0").is_none());
    click(&mut rt, "connections-recent-view-all");
    assert!(
        rt.find("global-query-history").is_some(),
        "read failure does not remove the real history action"
    );
    assert_eq!(
        probe.borrow().requests[1].1.connection_id.as_deref(),
        Some("local")
    );
    assert_no_query(&rt);
}

#[test]
fn same_profile_new_attachment_rejects_the_old_pending_preview() {
    let (mut rt, probe) = runtime(true, true, false, (1440.0, 900.0));
    let old = probe.borrow().requests[0].0;
    {
        let mut p = probe.borrow_mut();
        p.owner.generation = 8;
        p.owner.attachment_token = "new-home-fixture".into();
    }
    rt.state.navigator_value_search_session_generation = Some(8);
    rt.invalidate();
    settle(&mut rt);
    let current = {
        let p = probe.borrow();
        assert_eq!(p.requests.len(), 2);
        assert_eq!(p.requests[1].1.connection_id.as_deref(), Some("local"));
        assert_ne!(p.requests[1].0, old);
        p.requests[1].0
    };
    deliver(&mut rt, &probe, old, Ok(page("local", &["old"])));
    assert!(rt.find("home-recent-preview-rows").is_none());
    deliver(&mut rt, &probe, current, Ok(page("local", &["fresh"])));
    assert_eq!(
        element(&rt, "home-recent-preview-sql-0").text.as_deref(),
        Some("SELECT 'fresh';")
    );
    assert_no_query(&rt);
}

#[test]
fn failed_or_empty_loaded_history_does_not_imitate_a_row_or_execute() {
    for failed in [false, true] {
        let (mut rt, probe) = runtime(true, true, true, (1440.0, 900.0));
        let epoch = probe.borrow().requests[0].0;
        deliver(
            &mut rt,
            &probe,
            epoch,
            if failed {
                Err("fixture history read failed".into())
            } else {
                Ok(page("local", &[]))
            },
        );
        assert!(rt.find("home-recent-preview-rows").is_none());
        assert!(rt.find("home-recent-preview-row-0").is_none());
        assert_eq!(rt.find("home-recent-preview-error").is_some(), failed);
        assert_no_query(&rt);
    }
}
