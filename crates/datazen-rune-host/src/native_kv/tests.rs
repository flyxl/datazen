use super::*;

#[test]
fn redis_form_validates_and_deduplicates_advanced_nodes() {
    assert_eq!(
        redis_form_nodes("a:1, [::1]:6379, a:1").unwrap(),
        ["a:1", "[::1]:6379"]
    );
    for address in ["redis://a:1", "a:0", "a:65536", "::1:6379", "user@a:6379"] {
        assert!(redis_form_nodes(address).is_err(), "{address}");
    }
}

#[test]
fn retained_handle_requires_the_original_epoch_database_and_both_handle_ids() {
    let handle = ConnectionHandle {
        id: "active".into(),
        pool_id: "pool".into(),
    };
    let mut session = LiveSession {
        generation: 9,
        kv_epoch: Some(3),
        connection: Some("profile".into()),
        handle: Some(handle.clone()),
        kv_state: KvSessionState::new(0, vec![0, 2], false),
        ..LiveSession::default()
    };
    let mut request = KvRead {
        connection_id: "profile".into(),
        session_generation: 3,
        request_id: 1,
        db_index: Some(2),
        kind: KvReadKind::Detail { key: "k".into() },
    };
    assert!(session.owns_kv_handle(&request, 2, &handle));
    assert!(!session.owns_kv_handle(&request, 1, &handle));
    assert!(!session.has_kv_epoch("other", 3));
    request.session_generation = session.generation;
    assert!(!session.owns_kv_handle(&request, 2, &handle));
    request.session_generation = 3;
    let mut other = handle.clone();
    other.pool_id.push('2');
    assert!(!session.owns_kv_handle(&request, 2, &other));
    other = handle.clone();
    other.id.push('2');
    assert!(!session.owns_kv_handle(&request, 2, &other));
    session.handle = None;
    assert!(!session.owns_kv_handle(&request, 2, &handle));
}

#[test]
fn write_is_rejected_before_contacting_a_read_only_or_stale_session() {
    let live = Arc::new(Mutex::new(LiveSession {
        kv_epoch: Some(3),
        connection: Some("profile".into()),
        read_only: true,
        ..LiveSession::default()
    }));
    let mut request = KvRead {
        connection_id: "profile".into(),
        session_generation: 3,
        request_id: 1,
        db_index: None,
        kind: KvReadKind::Edit {
            key: "key".into(),
            change: KvChange::Ttl {
                expected_type: "string".into(),
                seconds: -1,
            },
        },
    };
    let error = futures_executor::block_on(read(&live, &request)).expect_err("read only");
    assert!(error.contains("read only"));
    request.session_generation = 2;
    let error = futures_executor::block_on(read(&live, &request)).expect_err("stale epoch");
    assert!(error.contains("no longer active"));
}
