// Exercise the existing root imports as an external consumer.
use datazen_ui_api::{
    NativeKvAllMatchOrigin, NativeKvAllSearchAction, NativeKvAllSearchBatch,
    NativeKvAllSearchDelivery, NativeKvAllSearchHit, NativeKvAllSearchReply,
    NativeKvAllSearchRequest, NativeKvAllSearchTarget, NativeKvSearchBatch, NativeKvSearchDelivery,
    NativeKvSearchRequest, NativeKvStringSearchAction, NativeKvStringSearchBatch,
    NativeKvStringSearchDelivery, NativeKvStringSearchError, NativeKvStringSearchHit,
    NativeKvStringSearchOutcome, NativeKvStringSearchOwner, NativeKvStringSearchReply,
    NativeKvStringSearchRequest,
};

#[test]
fn native_search_root_aliases_still_share_typed_envelopes() {
    let owner = NativeKvStringSearchOwner {
        connection_id: "profile".into(),
        session_generation: 8,
        db_index: 3,
        pane_id: "search".into(),
        view_epoch: 2,
    };
    let string: NativeKvStringSearchRequest = NativeKvSearchRequest {
        owner: owner.clone(),
        request_id: 12,
        action: NativeKvStringSearchAction::Start {
            query: "needle".into(),
        },
    };
    let batch: NativeKvStringSearchBatch = NativeKvSearchBatch {
        lease: 4,
        scanned_keys: 17,
        outcome: NativeKvStringSearchOutcome::More,
        hits: vec![NativeKvStringSearchHit {
            key: "k".into(),
            preview: "needle".into(),
        }],
    };
    let string: NativeKvStringSearchDelivery = NativeKvSearchDelivery {
        request: string,
        result: Ok(NativeKvStringSearchReply::Batch(batch)),
    };
    assert_eq!(string.request.owner, owner);
    assert!(matches!(
        string.result,
        Ok(NativeKvStringSearchReply::Batch(batch))
            if batch.lease == 4 && batch.hits[0].key == "k"
    ));

    let all: NativeKvAllSearchRequest = NativeKvSearchRequest {
        owner,
        request_id: 13,
        action: NativeKvAllSearchAction::Cancel {
            target: NativeKvAllSearchTarget::PendingStart { request_id: 11 },
        },
    };
    let batch: NativeKvAllSearchBatch = NativeKvSearchBatch {
        lease: 5,
        scanned_keys: 20,
        outcome: NativeKvStringSearchOutcome::Complete,
        hits: vec![NativeKvAllSearchHit {
            key: "k".into(),
            origin: NativeKvAllMatchOrigin::Key,
            preview: String::new(),
        }],
    };
    let all: NativeKvAllSearchDelivery = NativeKvSearchDelivery {
        request: all,
        result: Ok(NativeKvAllSearchReply::Batch(batch)),
    };
    assert!(matches!(
        all.request.action,
        NativeKvAllSearchAction::Cancel {
            target: NativeKvAllSearchTarget::PendingStart { request_id: 11 }
        }
    ));
    assert!(matches!(
        all.result,
        Ok(NativeKvAllSearchReply::Batch(batch))
            if batch.lease == 5 && batch.hits[0].origin == NativeKvAllMatchOrigin::Key
    ));
    let refusal: NativeKvAllSearchDelivery = NativeKvSearchDelivery {
        request: all.request,
        result: Err(NativeKvStringSearchError::Quarantined {
            permission_denied: true,
        }),
    };
    assert_eq!(
        refusal.result,
        Err(NativeKvStringSearchError::Quarantined {
            permission_denied: true
        })
    );
}
