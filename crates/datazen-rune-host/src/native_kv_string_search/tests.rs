use super::*;

#[test]
fn queued_same_profile_open_retires_the_old_activation_reservation() {
    futures_executor::block_on(async {
        let live = env();
        let first = owner(0, 1);
        let attached = req(&first, 1, Action::Attach);
        assert!(matches!(
            admit_current(&live, &attached),
            Ok((_, Admission::Ready(_)))
        ));
        let old = req(&first, 2, start());
        let (activation, _) = admit_current(&live, &old).unwrap();
        // The earlier Open now takes the exact Redis attachment away
        // from admission, pauses it, and puts it back with a new activation.
        let mut previous = std::mem::take(&mut *live.lock().unwrap());
        let registry = crate::live::host_registry();
        let driver = registry.get(&"redis".to_owned()).await.unwrap();
        let unused_handle = ConnectionHandle {
            id: "unused".into(),
            pool_id: "unused".into(),
        };
        assert!(
            pause_slot(
                driver.as_ref(),
                &unused_handle,
                &mut previous.kv_state.string_search
            )
            .await
        );
        previous.generation = activation + 1;
        *live.lock().unwrap() = previous;
        let second = Owner {
            view_epoch: first.view_epoch + 1,
            ..first
        };
        assert!(
            matches!(admit_current(&live, &req(&second, 3, Action::Attach)), Ok((now, Admission::Ready(_))) if now != activation)
        );
        assert!(
            matches!(admit_current(&live, &req(&second, 4, start())), Ok((now, Admission::Work(_))) if now != activation)
        );
    });
}

fn env() -> Arc<Mutex<LiveSession>> {
    let mut session = LiveSession::default();
    session.connection = Some("owned".into());
    session.kv_epoch = Some(7);
    session.handle = Some(handle());
    session.kv_state.databases = vec![0, 2];
    session.kv_state.string_search_standalone = true;
    Arc::new(Mutex::new(session))
}
fn handle() -> ConnectionHandle {
    ConnectionHandle {
        id: "h".into(),
        pool_id: "p".into(),
    }
}
fn owner(db: u32, epoch: u64) -> Owner {
    Owner {
        connection_id: "owned".into(),
        session_generation: 7,
        db_index: db,
        pane_id: format!("pane-{epoch}"),
        view_epoch: epoch,
    }
}
fn req(owner: &Owner, id: u64, action: Action) -> Request {
    Request {
        owner: owner.clone(),
        request_id: id,
        action,
    }
}
fn start() -> Action {
    Action::Start {
        query: "nEeDlE".into(),
    }
}
fn ready(r: Result<Admission>) -> Reply {
    match r {
        Ok(Admission::Ready(reply)) => reply,
        _ => panic!("expected immediate reply"),
    }
}
fn work(r: Result<Admission>) -> Work {
    match r {
        Ok(Admission::Work(work)) => work,
        _ => panic!("expected reserved work"),
    }
}
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
}
fn batch(id: &str, cursor: u64, key: &str) -> Value {
    json!({"taskId":id,"cursor":cursor,"scannedKeys":1,"done":cursor==0,
           "limitHit":false,"cancelled":false,
           "matched":[{"key":key,"preview":"nEeDlE","matchedIn":"value"}]})
}

fn all_req(owner: &Owner, request_id: u64, action: AllAction) -> AllRequest {
    AllRequest {
        owner: owner.clone(),
        request_id,
        action,
    }
}

fn all_work(result: Result<Work>) -> Work {
    match result {
        Ok(work) => work,
        Err(err) => panic!("unexpected All admission: {err:?}"),
    }
}

#[test]
fn all_and_string_share_lease_but_cannot_operate_each_others_mode() {
    let live = env();
    let owner = owner(0, 1);
    assert!(all_supported(&live, &owner));
    live.lock().unwrap().kv_state.string_search_standalone = false;
    assert!(!all_supported(&live, &owner));
    live.lock().unwrap().kv_state.string_search_standalone = true;
    assert_eq!(
        ready(admit(&live, &req(&owner, 1, Action::Attach))),
        Reply::Attached
    );
    let request = all_req(
        &owner,
        2,
        AllAction::Start {
            query: "needle".into(),
        },
    );
    let reserved = all_work(admit_all(&live, &request));
    assert!(matches!(
        admit(&live, &req(&owner, 3, start())),
        Err(Error::Busy)
    ));
    assert!(matches!(
        admit(&live, &req(&owner, 4, Action::Cancel { lease: None })),
        Err(Error::Stale)
    ));
    assert!(matches!(
        admit_all(
            &live,
            &all_req(
                &owner,
                5,
                AllAction::Cancel {
                    target: AllTarget::PendingStart { request_id: 3 },
                }
            )
        ),
        Err(Error::Stale)
    ));
    let route = Route {
        handle: handle(),
        port: Port::Recorder(Box::new(|command, args| match command {
            "scan_values" => {
                assert_eq!(args["mode"], "all");
                assert_eq!(args["dbIndex"], 0);
                assert_eq!(args["count"], COUNT);
                let key = "needle-clé";
                Ok(
                    json!({"taskId":"owned-all","cursor":41,"scannedKeys":1,"done":false,
                    "limitHit":false,"cancelled":false,
                    "matched":[{"key":key,"preview":key,"matchedIn":"key"},
                               {"key":key,"preview":"needle-value","matchedIn":"value"}]}),
                )
            }
            "scan_abort" => {
                assert_eq!(args["taskId"], "owned-all");
                Ok(json!({"aborted":true}))
            }
            _ => panic!("unexpected command {command}"),
        })),
    };
    let (normalized, _) = normalize_all(&request);
    let rt = runtime();
    let AllReply::Batch(batch) = rt
        .block_on(run_all_route(&live, &normalized, reserved, &route))
        .unwrap()
    else {
        panic!("expected an All batch");
    };
    assert_eq!(
        batch
            .hits
            .iter()
            .map(|h| (h.key.as_str(), h.origin))
            .collect::<Vec<_>>(),
        vec![
            ("needle-clé", Origin::Key),
            ("needle-clé", Origin::StringValue)
        ]
    );
    assert!(matches!(
        admit(&live, &req(&owner, 6, Action::Next { lease: batch.lease })),
        Err(Error::Stale)
    ));
    assert!(matches!(
        admit(
            &live,
            &req(
                &owner,
                7,
                Action::Cancel {
                    lease: Some(batch.lease)
                }
            )
        ),
        Err(Error::Stale)
    ));
    assert!(matches!(
        live.lock().unwrap().kv_state.string_search.begin_legacy(),
        Err(Error::Busy)
    ));
    let cancel = all_req(
        &owner,
        8,
        AllAction::Cancel {
            target: AllTarget::Lease(batch.lease),
        },
    );
    let reserved = all_work(admit_all(&live, &cancel));
    let (normalized, _) = normalize_all(&cancel);
    assert_eq!(
        rt.block_on(run_all_route(&live, &normalized, reserved, &route)),
        Ok(AllReply::Cancelled)
    );

    let _string = work(admit(&live, &req(&owner, 9, start())));
    assert!(matches!(
        admit_all(
            &live,
            &all_req(
                &owner,
                10,
                AllAction::Next {
                    lease: batch.lease + 1
                }
            )
        ),
        Err(Error::Stale)
    ));
    assert!(matches!(
        admit_all(
            &live,
            &all_req(
                &owner,
                11,
                AllAction::Cancel {
                    target: AllTarget::PendingStart { request_id: 9 },
                }
            )
        ),
        Err(Error::Stale)
    ));
}

#[test]
fn all_pending_cancel_targets_only_exact_start_and_never_dispatches_retired_work() {
    let live = env();
    let owner = owner(2, 1);
    ready(admit(&live, &req(&owner, 1, Action::Attach)));
    let request = all_req(
        &owner,
        2,
        AllAction::Start {
            query: "needle".into(),
        },
    );
    let pending = all_work(admit_all(&live, &request));
    let cancel = all_req(
        &owner,
        3,
        AllAction::Cancel {
            target: AllTarget::PendingStart { request_id: 2 },
        },
    );
    let cancel_work = all_work(admit_all(&live, &cancel));
    let route = Route {
        handle: handle(),
        port: Port::Recorder(Box::new(|_, _| panic!("retired start did not dispatch"))),
    };
    let rt = runtime();
    let (request, _) = normalize_all(&request);
    let (cancel, _) = normalize_all(&cancel);
    assert_eq!(
        rt.block_on(run_all_route(&live, &request, pending, &route)),
        Err(Error::Stale)
    );
    assert_eq!(
        rt.block_on(run_all_route(&live, &cancel, cancel_work, &route)),
        Ok(AllReply::Cancelled)
    );
}

#[test]
fn unknown_first_id_retirement_blocks_b_until_exact_abort_of_a() {
    let live = env();
    let a = owner(0, 1);
    let b = owner(2, 2);
    assert_eq!(
        ready(admit(&live, &req(&a, 1, Action::Attach))),
        Reply::Attached
    );
    let request_a = req(&a, 2, start());
    let first_a = work(admit(&live, &request_a));
    let during = live.clone();
    let old = a.clone();
    let new = b.clone();
    let trace = Arc::new(Mutex::new(Vec::new()));
    let recorder = trace.clone();
    let route = Route {
        handle: handle(),
        port: Port::Recorder(Box::new(move |cmd, args| {
            recorder.lock().unwrap().push((cmd, args.clone()));
            if cmd == "scan_abort" {
                assert_eq!(args, json!({"taskId":"task-a"}));
                assert!(matches!(
                    admit(&during, &req(&new, 4, start())),
                    Err(Error::Busy)
                ));
                return Ok(json!({"aborted":true}));
            }
            assert_eq!(cmd, "scan_values");
            if args["dbIndex"] == 0 {
                assert!(args["taskId"].is_null());
                let _queued = work(admit(&during, &req(&old, 3, Action::Retire)));
                assert_eq!(
                    ready(admit(&during, &req(&new, 1, Action::Attach))),
                    Reply::Attached
                );
                assert!(matches!(
                    admit(&during, &req(&new, 2, start())),
                    Err(Error::Busy)
                ));
                assert!(matches!(
                    admit(&during, &req(&old, 4, Action::Next { lease: 1 })),
                    Err(Error::Stale)
                ));
                return Ok(batch("task-a", 19, "old-hit"));
            }
            assert_eq!(args["dbIndex"], 2);
            assert!(args["taskId"].is_null());
            Ok(batch("task-b", 0, "db2-hit"))
        })),
    };
    let rt = runtime();
    assert_eq!(
        rt.block_on(run_route(&live, &request_a, first_a, &route)),
        Err(Error::Stale)
    );
    let request_b = req(&b, 5, start());
    let second = work(admit(&live, &request_b));
    let Reply::Batch(batch) = rt
        .block_on(run_route(&live, &request_b, second, &route))
        .unwrap()
    else {
        panic!("expected real B batch");
    };
    assert_eq!(batch.outcome, Outcome::Complete);
    assert_eq!(batch.hits[0].key, "db2-hit");
    let trace = trace.lock().unwrap();
    assert_eq!(
        trace.iter().map(|(cmd, _)| *cmd).collect::<Vec<_>>(),
        ["scan_values", "scan_abort", "scan_values"]
    );
}

#[test]
fn known_cancel_never_aborts_b_and_legacy_contends() {
    let live = env();
    let a = owner(0, 1);
    let b = owner(2, 2);
    ready(admit(&live, &req(&a, 1, Action::Attach)));
    live.lock().unwrap().kv_state.string_search.legacy_inflight = true;
    assert!(matches!(
        admit(&live, &req(&a, 2, start())),
        Err(Error::Busy)
    ));
    live.lock().unwrap().kv_state.string_search.legacy_inflight = false;
    let events = Arc::new(Mutex::new(Vec::new()));
    let sent = events.clone();
    let route = Route {
        handle: handle(),
        port: Port::Recorder(Box::new(move |cmd, args| {
            sent.lock().unwrap().push((cmd, args.clone()));
            if cmd == "scan_abort" {
                assert_eq!(args, json!({"taskId":"task-a"}));
                return Ok(json!({"aborted":true}));
            }
            if args["dbIndex"] == 0 {
                Ok(batch("task-a", 22, "a"))
            } else {
                Ok(batch("task-b", 0, "b"))
            }
        })),
    };
    let rt = runtime();
    let ra = req(&a, 3, start());
    let wa = work(admit(&live, &ra));
    let Reply::Batch(a_batch) = rt.block_on(run_route(&live, &ra, wa, &route)).unwrap() else {
        panic!("expected search batch");
    };
    assert_eq!(
        live.lock().unwrap().kv_state.string_search.begin_legacy(),
        Err(Error::Busy)
    );
    assert!(matches!(
        admit(
            &live,
            &req(
                &a,
                4,
                Action::Next {
                    lease: a_batch.lease + 1
                }
            )
        ),
        Err(Error::Stale)
    ));
    let cancel = req(
        &a,
        5,
        Action::Cancel {
            lease: Some(a_batch.lease),
        },
    );
    let w = work(admit(&live, &cancel));
    let _also_retire = work(admit(&live, &req(&a, 6, Action::Retire)));
    ready(admit(&live, &req(&b, 1, Action::Attach)));
    assert!(matches!(
        admit(&live, &req(&b, 2, start())),
        Err(Error::Busy)
    ));
    assert_eq!(
        rt.block_on(run_route(&live, &cancel, w, &route)),
        Ok(Reply::Cancelled)
    );
    let rb = req(&b, 3, start());
    let wb = work(admit(&live, &rb));
    assert!(matches!(
        admit(
            &live,
            &req(
                &a,
                7,
                Action::Cancel {
                    lease: Some(a_batch.lease)
                }
            )
        ),
        Err(Error::Stale)
    ));
    assert!(matches!(
        rt.block_on(run_route(&live, &rb, wb, &route)),
        Ok(Reply::Batch(Batch {
            outcome: Outcome::Complete,
            ..
        }))
    ));
    assert_eq!(events.lock().unwrap().len(), 3);
}

#[test]
fn unknown_token_error_quarantines_instead_of_using_unconditional_abort() {
    let live = env();
    let a = owner(0, 1);
    let b = owner(2, 2);
    ready(admit(&live, &req(&a, 1, Action::Attach)));
    let r = req(&a, 2, start());
    let w = work(admit(&live, &r));
    let route = Route {
        handle: handle(),
        port: Port::Recorder(Box::new(|cmd, _| {
            assert_eq!(cmd, "scan_values");
            Err(Error::PermissionDenied)
        })),
    };
    assert_eq!(
        runtime().block_on(run_route(&live, &r, w, &route)),
        Err(Error::Quarantined {
            permission_denied: true
        })
    );
    ready(admit(&live, &req(&a, 3, Action::Retire)));
    ready(admit(&live, &req(&b, 1, Action::Attach)));
    assert!(matches!(
        admit(&live, &req(&b, 2, start())),
        Err(Error::Quarantined {
            permission_denied: true
        })
    ));
}
#[test]
fn continuation_uses_only_the_owned_driver_token_and_limit_is_not_empty_success() {
    let live = env();
    let a = owner(0, 1);
    ready(admit(&live, &req(&a, 1, Action::Attach)));
    let trace = Arc::new(Mutex::new(Vec::new()));
    let recorder = trace.clone();
    let route = Route {
        handle: handle(),
        port: Port::Recorder(Box::new(move |cmd, args| {
            assert_eq!(cmd, "scan_values");
            assert_eq!(args["maxKeys"], MAX_KEYS);
            assert_eq!(args["byteBudget"], BYTE_BUDGET);
            assert_eq!(args["perValuePeek"], PEEK);
            let mut seen = recorder.lock().unwrap();
            seen.push(args.clone());
            if seen.len() == 1 {
                assert!(args["taskId"].is_null());
                assert_eq!(args["cursor"], 0);
                return Ok(batch("task-a", 33, "first"));
            }
            assert_eq!(args["taskId"], "task-a");
            assert_eq!(args["cursor"], 33);
            Ok(json!({"taskId":"task-a","cursor":78,"scannedKeys":200,
                  "done":false,"limitHit":true,"cancelled":false,"matched":[]}))
        })),
    };
    let rt = runtime();
    let first = req(&a, 2, start());
    let w = work(admit(&live, &first));
    let Reply::Batch(first) = rt.block_on(run_route(&live, &first, w, &route)).unwrap() else {
        panic!("expected search batch");
    };
    assert_eq!(first.outcome, Outcome::More);
    let next = req(&a, 3, Action::Next { lease: first.lease });
    let w = work(admit(&live, &next));
    let Reply::Batch(last) = rt.block_on(run_route(&live, &next, w, &route)).unwrap() else {
        panic!("expected search limit");
    };
    assert_eq!(last.outcome, Outcome::Limit);
    assert!(last.hits.is_empty());
    assert_eq!(last.scanned_keys, 200);
    assert!(matches!(
        admit(&live, &req(&a, 4, Action::Next { lease: first.lease })),
        Err(Error::Stale)
    ));
    assert_eq!(trace.lock().unwrap().len(), 2);
}

fn right_request(id: u64) -> KvRead {
    KvRead {
        connection_id: "owned".into(),
        session_generation: 7,
        request_id: id,
        db_index: Some(0),
        kind: datazen_ui_api::native_kv::KvReadKind::Tool(KvTool::SearchNext),
    }
}

#[test]
fn legacy_failed_next_drops_cursor_and_only_aborts_exact_original_token() {
    for issue in ["wrong", "missing", "timeout", "error"] {
        for ack in [json!(true), json!(false), json!("true")] {
            let live = env();
            let a = owner(0, 1);
            ready(admit(&live, &req(&a, 1, Action::Attach)));
            let trace = Arc::new(Mutex::new(Vec::new()));
            let recorded = trace.clone();
            let acknowledged = ack.as_bool() == Some(true);
            let route = Route {
                handle: handle(),
                port: Port::Recorder(Box::new(move |cmd, args| {
                    let mut events = recorded.lock().unwrap();
                    events.push((cmd, args.clone()));
                    match (cmd, events.len()) {
                        ("scan_values", 1) => Ok(batch("original", 19, "first")),
                        ("scan_values", 2) => {
                            assert_eq!(args["taskId"], "original");
                            assert_eq!(args["cursor"], 19);
                            match issue {
                                "wrong" => Ok(batch("replacement", 0, "not-owned")),
                                "missing" => {
                                    let mut value = batch("original", 0, "invalid");
                                    value.as_object_mut().unwrap().remove("taskId");
                                    Ok(value)
                                }
                                "timeout" => {
                                    Err(Error::Failed("Redis search request timed out.".into()))
                                }
                                _ => Err(Error::PermissionDenied),
                            }
                        }
                        ("scan_abort", 3) => {
                            assert_eq!(args, json!({"taskId":"original"}));
                            Ok(json!({"aborted":ack.clone()}))
                        }
                        _ => panic!("a stale right cursor dispatched after error"),
                    }
                })),
            };
            let rt = runtime();
            let right_start = KvTool::SearchStart {
                query: "needle".into(),
                pattern: "*".into(),
            };
            assert!(matches!(
                rt.block_on(run_legacy_route(
                    &live,
                    &right_request(1),
                    0,
                    &right_start,
                    &route
                )),
                Ok(Some((true, _)))
            ));
            let result = rt.block_on(run_legacy_route(
                &live,
                &right_request(2),
                0,
                &KvTool::SearchNext,
                &route,
            ));
            if acknowledged {
                assert!(matches!(
                    result,
                    Err(Error::Failed(_) | Error::PermissionDenied)
                ));
            } else {
                assert_eq!(
                    result,
                    Err(Error::Quarantined {
                        permission_denied: issue == "error"
                    })
                );
                assert!(matches!(
                    admit(&live, &req(&a, 2, start())),
                    Err(Error::Quarantined { .. })
                ));
            }
            assert!(rt
                .block_on(run_legacy_route(
                    &live,
                    &right_request(3),
                    0,
                    &KvTool::SearchNext,
                    &route
                ))
                .is_err());
            assert_eq!(trace.lock().unwrap().len(), 3);
        }
    }
}

#[test]
fn cancelled_driver_terminal_accepts_either_done_bit_without_abort() {
    for done in [true, false] {
        let live = env();
        let a = owner(0, 1);
        ready(admit(&live, &req(&a, 1, Action::Attach)));
        let first = req(&a, 2, start());
        let w = work(admit(&live, &first));
        let route = Route {
            handle: handle(),
            port: Port::Recorder(Box::new(move |cmd, _| {
                assert_eq!(cmd, "scan_values"); // cancelled response is already terminal.
                Ok(
                    json!({"taskId":"original","cursor":0,"scannedKeys":0,"done":done,
                      "limitHit":false,"cancelled":true,"matched":[]}),
                )
            })),
        };
        assert!(matches!(
            runtime().block_on(run_route(&live, &first, w, &route)),
            Ok(Reply::Batch(Batch {
                outcome: Outcome::Cancelled,
                ..
            }))
        ));
        let _new = work(admit(&live, &req(&a, 3, start())));
    }
}

#[test]
fn typed_and_legacy_explicit_abort_ack_false_or_string_quarantines() {
    for ack in [json!(false), json!("true")] {
        for typed in [true, false] {
            let live = env();
            let a = owner(0, 1);
            ready(admit(&live, &req(&a, 1, Action::Attach)));
            let count = Arc::new(Mutex::new(0));
            let events = count.clone();
            let ack = ack.clone();
            let route = Route {
                handle: handle(),
                port: Port::Recorder(Box::new(move |cmd, args| {
                    let mut n = events.lock().unwrap();
                    *n += 1;
                    match *n {
                        1 => {
                            assert_eq!(cmd, "scan_values");
                            Ok(batch("original", 5, "first"))
                        }
                        2 => {
                            assert_eq!(cmd, "scan_abort");
                            assert_eq!(args, json!({"taskId":"original"}));
                            Ok(json!({"aborted":ack.clone()}))
                        }
                        _ => panic!("quarantined state dispatched another command"),
                    }
                })),
            };
            let rt = runtime();
            if typed {
                let first = req(&a, 2, start());
                let work1 = work(admit(&live, &first));
                let Reply::Batch(batch) = rt
                    .block_on(run_route(&live, &first, work1, &route))
                    .unwrap()
                else {
                    panic!("first batch expected");
                };
                let cancel = req(
                    &a,
                    3,
                    Action::Cancel {
                        lease: Some(batch.lease),
                    },
                );
                let cancel_work = work(admit(&live, &cancel));
                assert_eq!(
                    rt.block_on(run_route(&live, &cancel, cancel_work, &route)),
                    Err(Error::Quarantined {
                        permission_denied: false
                    })
                );
                assert!(matches!(
                    admit(&live, &req(&a, 4, Action::Next { lease: batch.lease })),
                    Err(Error::Quarantined { .. })
                ));
            } else {
                let op = KvTool::SearchStart {
                    query: "needle".into(),
                    pattern: "*".into(),
                };
                assert!(rt
                    .block_on(run_legacy_route(&live, &right_request(1), 0, &op, &route))
                    .is_ok());
                assert_eq!(
                    rt.block_on(run_legacy_route(
                        &live,
                        &right_request(2),
                        0,
                        &KvTool::SearchStop,
                        &route
                    )),
                    Err(Error::Quarantined {
                        permission_denied: false
                    })
                );
            }
            assert_eq!(
                rt.block_on(run_legacy_route(
                    &live,
                    &right_request(3),
                    0,
                    &KvTool::SearchNext,
                    &route
                )),
                Err(Error::Quarantined {
                    permission_denied: false
                })
            );
            assert_eq!(*count.lock().unwrap(), 2);
        }
    }
}
