use super::*;
use datazen_ui_api::{
    NativeKvAllSearchBatch as AllBatch, NativeKvAllSearchHit as AllHit,
    NativeKvStringSearchHit as StringHit,
};

fn batch(lease: u64, outcome: Outcome, keys: &[&str]) -> Batch {
    Batch {
        lease,
        scanned_keys: keys.len() as u64,
        outcome,
        hits: keys
            .iter()
            .map(|key| StringHit {
                key: (*key).into(),
                preview: String::new(),
            })
            .collect(),
    }
}

#[test]
fn completed_all_query_clear_resets_presentation_only() {
    let owner = Owner {
        connection_id: "synthetic".into(),
        session_generation: 1,
        db_index: 2,
        pane_id: "pane".into(),
        view_epoch: 7,
    };
    for (key, query) in [(Key::Escape, "sample"), (Key::Enter, "  ")] {
        let mut search = Search {
            owner: Some(owner.clone()),
            attached: true,
            all_supported: true,
            mode: Mode::All,
            run: 3,
            draft: TextEdit::new("value draft"),
            all_draft: TextEdit::new(query),
            ..Search::default()
        };
        search.accept_hits(
            None,
            4,
            Outcome::Complete,
            Some(1),
            [Hit {
                key: "sample".into(),
                origin: Origin::Key,
                preview: Some("sample".into()),
            }]
            .into_iter(),
        );

        assert!(!search.clear_completed_all_from_query(&owner, Mode::All, 2, &key));
        assert!(!search.clear_completed_all_from_query(
            &Owner {
                view_epoch: 6,
                ..owner.clone()
            },
            Mode::All,
            3,
            &key
        ));
        search.reconnect = true;
        assert!(!search.clear_completed_all_from_query(&owner, Mode::All, 3, &key));
        search.reconnect = false;
        search.phase = Phase::Partial;
        search.lease = Some(4);
        assert!(!search.clear_completed_all_from_query(&owner, Mode::All, 3, &key));
        assert!(search.stop_available());
        search.phase = Phase::Complete;
        search.lease = None;

        assert!(search.clear_completed_all_from_query(&owner, Mode::All, 3, &key));
        assert!(search.phase == Phase::Unopened);
        assert!(search.hits.is_empty() && search.seen.is_empty() && search.all_scanned.is_none());
        assert!(search.pending.is_none() && search.lease.is_none());
        assert_eq!(search.draft.text, "value draft");
        assert!(search.all_draft.text.trim().is_empty());
        assert_eq!(search.mode, Mode::All);
        assert_eq!(search.run, 3);
    }
}

#[test]
fn typed_batch_deduplicates_and_empty_partial_is_not_complete() {
    let mut search = Search::default();
    search.accept_batch(None, batch(4, Outcome::More, &[]));
    assert_eq!(search.lease, Some(4));
    assert!(status(&search).contains("Continue"));
    search.accept_batch(Some(4), batch(4, Outcome::More, &["one", "one"]));
    search.accept_batch(Some(4), batch(4, Outcome::Limit, &["one", "two"]));
    assert_eq!(
        search
            .hits
            .iter()
            .map(|hit| hit.key.as_str())
            .collect::<Vec<_>>(),
        ["one", "two"]
    );
    assert!(search.lease.is_none());
    assert!(status(&search).contains("partial"));
}

#[test]
fn terminal_next_or_cancel_stale_releases_exact_lease_but_not_unverified_receipt() {
    for action in [Action::Next { lease: 4 }, Action::Cancel { lease: Some(4) }] {
        let mut search = Search {
            attached: true,
            draft: TextEdit::new("sample"),
            ..Search::default()
        };
        search.accept_batch(None, batch(4, Outcome::More, &["mine"]));
        assert!(search.stop_available());
        search.complete(action, Err(Error::Stale));
        assert!(search.hits.is_empty());
        assert!(search.lease.is_none() && !search.stop_available());
        assert!(search.pending.is_none() && search.can_start());
    }
    let mut search = Search {
        attached: true,
        draft: TextEdit::new("sample"),
        ..Search::default()
    };
    search.accept_batch(None, batch(4, Outcome::More, &["mine"]));
    search.accept_batch(Some(4), batch(5, Outcome::Complete, &["other"]));
    assert!(
        search.hits.is_empty() && !search.seen.contains(&(Origin::StringValue, "other".into()))
    );
    assert!(search.reconnect && !search.can_start() && !search.stop_available());
}

#[test]
fn confirmed_next_failure_can_retry_but_busy_or_quarantine_never_stops_an_unverified_lease() {
    let mut search = Search {
        attached: true,
        draft: TextEdit::new("sample"),
        ..Search::default()
    };
    search.complete(
        Action::Start {
            query: "sample".into(),
        },
        Err(Error::Busy),
    );
    assert!(status(&search).starts_with("Another"));
    assert!(!search.stop_available() && search.can_start());
    search.accept_batch(None, batch(4, Outcome::More, &["mine"]));
    search.complete(
        Action::Next { lease: 4 },
        Err(Error::Failed("confirmed cleanup".into())),
    );
    assert!(search.lease.is_none() && search.pending.is_none());
    assert!(!search.stop_available() && search.can_start());
    search.complete(
        Action::Start { query: "x".into() },
        Err(Error::PermissionDenied),
    );
    assert!(status(&search).contains("not allowed") && search.can_start());
    search.complete(
        Action::Start { query: "x".into() },
        Err(Error::Quarantined {
            permission_denied: true,
        }),
    );
    assert!(status(&search).contains("not allowed") && status(&search).contains("Reconnect"));
    assert!(!search.stop_available() && !search.can_start());
}

#[test]
fn cancel_replaces_pending_operation_and_old_echo_cannot_unlock_the_field() {
    use std::sync::mpsc;
    let owner = Owner {
        connection_id: "synthetic".into(),
        session_generation: 1,
        db_index: 0,
        pane_id: "pane".into(),
        view_epoch: 2,
    };
    let old = Request {
        owner: owner.clone(),
        request_id: 3,
        action: Action::Next { lease: 4 },
    };
    let stop = Request {
        owner,
        request_id: 4,
        action: Action::Cancel { lease: Some(4) },
    };
    let (_tx, receiver) = mpsc::channel();
    let mut search = Search {
        attached: true,
        draft: TextEdit::new("sample"),
        lease: Some(4),
        pending: Some(Pending::Value(stop.clone(), receiver)),
        phase: Phase::Stopping,
        ..Search::default()
    };
    assert!(!search.accept_delivery(Receipt::Value(Delivery {
        request: old,
        result: Ok(Reply::Batch(batch(4, Outcome::Complete, &["late"]))),
    })));
    assert!(search.pending.is_some() && !search.can_start() && !search.stop_available());
    assert!(search.hits.is_empty());
    assert!(search.accept_delivery(Receipt::Value(Delivery {
        request: stop.clone(),
        result: Err(Error::Stale)
    })));
    assert!(search.pending.is_none() && search.can_start() && !search.stop_available());
    assert!(!search.accept_delivery(Receipt::Value(Delivery {
        request: stop,
        result: Ok(Reply::Cancelled)
    })));
}

#[test]
fn all_uses_typed_origin_and_exact_key_for_stable_dedup_under_retention_cap() {
    let hit = |key: &str, origin| AllHit {
        key: key.into(),
        origin,
        preview: String::new(),
    };
    let mut search = Search {
        mode: Mode::All,
        ..Search::default()
    };
    search.complete_all(
        AllAction::Start {
            query: "sample".into(),
        },
        Ok(AllReply::Batch(AllBatch {
            lease: 8,
            scanned_keys: 2,
            outcome: Outcome::More,
            hits: vec![hit("same", Origin::Key), hit("same", Origin::StringValue)],
        })),
    );
    let mut hits = vec![hit("same", Origin::StringValue), hit("same", Origin::Key)];
    hits.extend((0..MAX_HITS).map(|i| hit(&format!("other-{i}"), Origin::Key)));
    search.complete_all(
        AllAction::Next { lease: 8 },
        Ok(AllReply::Batch(AllBatch {
            lease: 8,
            scanned_keys: MAX_HITS as u64 + 2,
            outcome: Outcome::Complete,
            hits,
        })),
    );
    assert_eq!(search.hits.len(), MAX_HITS);
    assert_eq!(search.hits[0].key, "same");
    assert_eq!(search.hits[0].origin, Origin::Key);
    assert_eq!(search.hits[1].key, "same");
    assert_eq!(search.hits[1].origin, Origin::StringValue);
    assert!(search.local_limit && status(&search).contains("partial"));
    assert!(search.lease.is_none());
}

#[test]
fn mode_switch_waits_for_exact_all_pending_start_cancel() {
    use std::sync::mpsc;
    let owner = Owner {
        connection_id: "synthetic".into(),
        session_generation: 5,
        db_index: 0,
        pane_id: "db0".into(),
        view_epoch: 6,
    };
    let opening = AllRequest {
        owner: owner.clone(),
        request_id: 7,
        action: AllAction::Start {
            query: "sample".into(),
        },
    };
    let (_tx, receiver) = mpsc::channel();
    let mut search = Search {
        attached: true,
        all_supported: true,
        mode: Mode::All,
        phase: Phase::Loading,
        waiting_mode: Some((Mode::Value, true)),
        pending: Some(Pending::All(opening.clone(), receiver)),
        ..Search::default()
    };
    assert!(search.settle_mode().is_none() && !search.can_start());
    let target = search
        .all_cancel_target()
        .expect("pending request ID is our target");
    assert!(matches!(target, AllTarget::PendingStart { request_id: 7 }));
    let cancel = AllRequest {
        owner,
        request_id: 8,
        action: AllAction::Cancel { target },
    };
    let (_tx, receiver) = mpsc::channel();
    search.pending = Some(Pending::All(cancel.clone(), receiver));
    search.phase = Phase::Stopping;
    assert!(!search.accept_delivery(Receipt::All(AllDelivery {
        request: opening,
        result: Err(Error::Stale),
    })));
    assert!(search.settle_mode().is_none());
    assert!(search.accept_delivery(Receipt::All(AllDelivery {
        request: cancel,
        result: Ok(AllReply::Cancelled),
    })));
    assert_eq!(search.settle_mode(), Some((Mode::Value, true)));
    assert_eq!(search.mode, Mode::Value);
    assert!(search.hits.is_empty() && search.pending.is_none());
}

#[test]
fn all_presentation_uses_only_accepted_cumulative_stats_and_exact_previews() {
    let hit = |key: &str, origin, preview: &str| AllHit {
        key: key.into(),
        origin,
        preview: preview.into(),
    };
    let mut search = Search {
        mode: Mode::All,
        ..Search::default()
    };
    assert_eq!(search.all_scanned, None);
    search.complete_all(
        AllAction::Start {
            query: "sample".into(),
        },
        Ok(AllReply::Batch(AllBatch {
            lease: 5,
            scanned_keys: 0,
            outcome: Outcome::More,
            hits: vec![],
        })),
    );
    assert_eq!(search.all_scanned, Some(0));
    search.complete_all(
        AllAction::Next { lease: 5 },
        Ok(AllReply::Batch(AllBatch {
            lease: 5,
            scanned_keys: 4,
            outcome: Outcome::More,
            hits: vec![
                hit("same", Origin::Key, "same"),
                hit("same", Origin::StringValue, "preview 界\n"),
            ],
        })),
    );
    search.complete_all(
        AllAction::Next { lease: 5 },
        Ok(AllReply::Batch(AllBatch {
            lease: 5,
            scanned_keys: 9,
            outcome: Outcome::Limit,
            hits: vec![hit(
                "same",
                Origin::StringValue,
                "duplicate cannot overwrite",
            )],
        })),
    );
    assert_eq!(search.all_scanned, Some(9));
    assert_eq!(search.hits.len(), 2);
    assert_eq!(search.hits[0].preview.as_deref(), Some("same"));
    assert_eq!(search.hits[1].preview.as_deref(), Some("preview 界\n"));
    assert_eq!(preview_line("preview 界\n"), r"preview 界\n");
    assert!(status(&search).contains("partial"));
    search.apply_mode(Mode::Value);
    assert_eq!(search.all_scanned, None);
    assert!(search.hits.is_empty());
    search.accept_batch(None, batch(7, Outcome::Complete, &["value-key"]));
    assert_eq!(search.all_scanned, None);
    assert!(search.hits[0].preview.is_none());
}

#[test]
fn all_header_preserves_idle_scope_and_shows_only_accepted_facts_and_real_status() {
    let mut search = Search {
        mode: Mode::All,
        ..Search::default()
    };
    let heading = all_heading(&search).unwrap();
    assert_eq!(heading.status, ALL_SCOPE);
    assert_eq!(heading.facts, None);
    assert!(!heading.query_too_long);
    search.complete_all(
        AllAction::Start {
            query: "sample".into(),
        },
        Ok(AllReply::Batch(AllBatch {
            lease: 3,
            scanned_keys: 0,
            outcome: Outcome::More,
            hits: vec![],
        })),
    );
    let heading = all_heading(&search).unwrap();
    assert_eq!(heading.facts, Some((0, 0)));
    assert!(heading.status.contains("Continue"));
    search.all_draft = TextEdit::new("界".repeat(100));
    assert!(all_heading(&search).unwrap().query_too_long);
    search.complete_all(
        AllAction::Cancel {
            target: AllTarget::Lease(3),
        },
        Ok(AllReply::Cancelled),
    );
    let heading = all_heading(&search).unwrap();
    assert_eq!(heading.facts, Some((0, 0)));
    assert!(heading.status.contains("stopped"));
    search.apply_mode(Mode::Value);
    assert!(all_heading(&search).is_none());
}
