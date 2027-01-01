use super::*;
fn owner(id: &str, epoch: u32) -> LiveSession {
    LiveSession {
        connection: Some(id.into()),
        generation: epoch,
        kv_epoch: Some(epoch),
        kv_config: Some([1; 32]),
        ..Default::default()
    }
}
#[test]
fn retaining_an_owner_record_alone_cannot_prove_liveness() {
    assert!(!futures_executor::block_on(healthy(&owner("offline", 1))));
}

#[test]
fn failed_pause_restores_only_the_previously_parked_replacement() {
    futures_executor::block_on(async {
        for retained in [true, false] {
            // An owner without a handle cannot safely pause its work.
            let live = Arc::new(Mutex::new(owner("active", 5)));
            let mut sessions = Sessions::default();
            sessions
                .parked
                .insert("unrelated".into(), owner("unrelated", 2));
            let mut next = owner("next", 6);
            next.generation = 12;
            let parked = retained.then(|| "next".to_owned());
            let result = sessions.swap(&live, next, parked).await;
            assert!(result.is_err());
            assert_eq!(activation(&live, "active", 5), None);
            assert_eq!(activation(&live, "next", 6), None);
            assert_eq!(sessions.parked["unrelated"].generation, 2);
            assert_eq!(sessions.parked.len(), 1 + usize::from(retained));
            let saved = sessions.parked.get("next");
            assert_eq!(saved.map(|s| s.generation), retained.then_some(12));
            assert_eq!(saved.and_then(|s| s.kv_epoch), retained.then_some(6));
        }
    });
}

#[test]
fn exact_close_and_capacity_never_evict_another_owner() {
    futures_executor::block_on(async {
        let live = Arc::new(Mutex::new(owner("a", 1)));
        let mut sessions = Sessions::default();
        for n in 1..LIMIT {
            let id = format!("parked-{n}");
            sessions.parked.insert(id.clone(), owner(&id, 12));
        }
        assert!(sessions
            .prepare(&live, "new", 99, Some([1; 32]))
            .await
            .is_err());
        sessions.close(&live, "parked-1", 4).await;
        assert_eq!(sessions.parked.len(), LIMIT - 1);
        sessions.close(&live, "parked-1", 12).await;
        assert_eq!(sessions.parked.len(), LIMIT - 2);
        assert_eq!(activation(&live, "a", 1), Some(1));
        assert_eq!(activation(&live, "a", 12), None);
        assert!(sessions
            .prepare(&live, "a", 7, Some([1; 32]))
            .await
            .is_err());
        assert_eq!(activation(&live, "a", 1), None);
        assert!(!sessions
            .prepare(&live, "a", 8, Some([2; 32]))
            .await
            .unwrap());
        assert_eq!(activation(&live, "a", 1), None);
    });
}
