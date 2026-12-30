//! History cleanup contracts and the mounted Settings → Behavior journey.
#[path = "common/mounted_settings.rs"]
mod mounted_settings;

use datazen_ui_api::native_combined_retention::{Choice, Error, Nonce, Request};
use mounted_settings::{has, mount, press, replace, settle, text_of};

// Native host starts with neither scope selected. Interact with the real
// checkboxes to move through query-only to the combined review route.
fn both(rt: &mut rune::Runtime<datazen_ui::AppState>) {
    press(rt, "data-cleanup-scope-query");
    assert!(has(rt, "data-cleanup-query-section"));
    press(rt, "data-cleanup-scope-workflow");
    assert!(has(rt, "data-cleanup-both-section"));
}

#[test]
fn requires_at_least_one_scope() {
    let (mut rt, probe) = mount("behavior", vec![]);
    both(&mut rt);
    press(&mut rt, "data-cleanup-scope-query");
    press(&mut rt, "data-cleanup-scope-workflow");
    press(&mut rt, "data-cleanup-workflow-run");
    assert!(probe.borrow().cleanup_requests.is_empty());
    assert!(!has(&rt, "data-cleanup-workflow-confirm"));
    assert!(!text_of(&rt, "data-cleanup-workflow-error").is_empty());
}

#[test]
fn runs_with_preset_retention() {
    let (mut rt, probe) = mount("behavior", vec![]);
    both(&mut rt);
    press(&mut rt, "data-cleanup-both-preset-30");
    press(&mut rt, "data-cleanup-both-review");
    assert_eq!(
        probe.borrow().cleanup_requests,
        [Request::Review {
            choice: Choice::Days(30)
        }]
    );
    assert!(has(&rt, "data-cleanup-both-confirm"));
    press(&mut rt, "data-cleanup-both-accept");
    assert_eq!(
        probe.borrow().cleanup_requests,
        [
            Request::Review {
                choice: Choice::Days(30)
            },
            Request::Confirm {
                nonce: Nonce::from_host_bytes([7; 16])
            },
        ]
    );
    assert!(text_of(&rt, "data-cleanup-both-query-result").contains('3'));
    assert!(text_of(&rt, "data-cleanup-both-workflow-result").contains('5'));
}

#[test]
fn runs_with_null_retention_for_clear_all() {
    let (mut rt, probe) = mount("behavior", vec![]);
    both(&mut rt);
    press(&mut rt, "data-cleanup-both-clear-all");
    press(&mut rt, "data-cleanup-both-review");
    assert_eq!(
        probe.borrow().cleanup_requests,
        [Request::Review {
            choice: Choice::ClearAll
        }]
    );
    press(&mut rt, "data-cleanup-both-accept");
    assert_eq!(
        probe.borrow().cleanup_requests[1],
        Request::Confirm {
            nonce: Nonce::from_host_bytes([7; 16])
        }
    );
    assert!(text_of(&rt, "data-cleanup-both-workflow-result").contains('5'));
}

#[test]
fn a_failed_purge_shows_the_error_line() {
    let (mut rt, probe) = mount("behavior", vec![]);
    probe.borrow_mut().cleanup_error = Some(Error::Unavailable);
    both(&mut rt);
    press(&mut rt, "data-cleanup-both-review");
    press(&mut rt, "data-cleanup-both-accept");
    assert_eq!(probe.borrow().cleanup_requests.len(), 2);
    assert!(matches!(
        probe.borrow().cleanup_requests[1],
        Request::Confirm { .. }
    ));
    assert!(!text_of(&rt, "data-cleanup-both-status").is_empty());
    assert!(!has(&rt, "data-cleanup-both-query-result"));
    assert!(!has(&rt, "data-cleanup-both-workflow-result"));
}

#[test]
fn the_clear_all_press_flips_the_mode_without_committing_on_cancel() {
    let (mut rt, probe) = mount("behavior", vec![]);
    both(&mut rt);
    press(&mut rt, "data-cleanup-both-clear-all");
    press(&mut rt, "data-cleanup-both-review");
    press(&mut rt, "data-cleanup-both-cancel");
    assert_eq!(
        probe.borrow().cleanup_requests,
        [
            Request::Review {
                choice: Choice::ClearAll
            },
            Request::Cancel {
                nonce: Some(Nonce::from_host_bytes([7; 16]))
            },
        ]
    );
    assert!(!has(&rt, "data-cleanup-both-confirm"));
}

#[test]
fn the_section_mounts_with_its_testids() {
    let (mut rt, probe) = mount("behavior", vec![]);
    for key in [
        "data-cleanup-section",
        "data-cleanup-scope-query",
        "data-cleanup-scope-workflow",
        "data-cleanup-preset-7",
        "data-cleanup-preset-30",
        "data-cleanup-preset-90",
        "data-cleanup-custom-days",
        "data-cleanup-clear-all",
        "data-cleanup-workflow-run",
    ] {
        assert!(has(&rt, key), "{key} renders");
    }
    both(&mut rt);
    press(&mut rt, "data-cleanup-both-review");
    assert_eq!(
        probe.borrow().cleanup_requests,
        [Request::Review {
            choice: Choice::Days(30)
        }]
    );
}

#[test]
fn invalid_custom_retention_never_silently_widens_the_deletion() {
    let (mut rt, probe) = mount("behavior", vec![]);
    both(&mut rt);
    replace(&mut rt, "data-cleanup-both-custom-days", "366");
    press(&mut rt, "data-cleanup-both-review");
    assert!(probe.borrow().cleanup_requests.is_empty());
    assert!(!text_of(&rt, "data-cleanup-both-status").is_empty());
    replace(&mut rt, "data-cleanup-both-custom-days", "120");
    press(&mut rt, "data-cleanup-both-review");
    assert_eq!(
        probe.borrow().cleanup_requests,
        [Request::Review {
            choice: Choice::Days(120)
        }]
    );
}

#[test]
fn query_cleanup_ignores_wrong_owners_and_requires_the_reviewed_count() {
    use datazen_ui_api::native_query_retention::{Delivery, Outcome, Owner};
    let (mut rt, probe) = mount("behavior", vec![]);
    press(&mut rt, "data-cleanup-scope-query");
    press(&mut rt, "data-cleanup-query-clear-all");
    press(&mut rt, "data-cleanup-query-review");
    let (owner, request) = probe.borrow().query_requests[0].clone();
    assert_eq!(
        request,
        Request::Review {
            choice: Choice::ClearAll
        }
    );
    let nonce = Nonce::from_host_bytes([9; 16]);
    let reply = Outcome::Reviewed {
        nonce: Some(nonce.clone()),
        cutoff_utc: None,
        count: 7,
    };
    probe.borrow_mut().query_reply = Some(Delivery {
        owner: Owner {
            operation_serial: owner.operation_serial + 1,
            ..owner
        },
        result: Ok(reply.clone()),
    });
    settle(&mut rt);
    assert!(!has(&rt, "data-cleanup-query-confirm"));
    probe.borrow_mut().query_reply = Some(Delivery {
        owner,
        result: Ok(reply),
    });
    settle(&mut rt);
    assert!(has(&rt, "data-cleanup-query-confirm"));
    press(&mut rt, "data-cleanup-query-accept");
    assert_eq!(
        probe.borrow().query_requests[1],
        (owner, Request::Confirm { nonce })
    );
    probe.borrow_mut().query_reply = Some(Delivery {
        owner,
        result: Ok(Outcome::Committed { count: 6 }),
    });
    settle(&mut rt);
    assert_eq!(
        text_of(&rt, "data-cleanup-query-status"),
        datazen_ui::i18n::t("settings.nativeQueryRetention.unavailable")
    );
    assert_eq!(probe.borrow().query_requests.len(), 2);
    assert!(probe.borrow().cleanup_requests.is_empty());
}

#[test]
fn query_cancel_retries_one_busy_admission_and_only_retries_again_on_request() {
    use datazen_ui_api::native_query_retention::{Delivery, Outcome};
    let (mut rt, probe) = mount("behavior", vec![]);
    press(&mut rt, "data-cleanup-scope-query");
    press(&mut rt, "data-cleanup-query-clear-all");
    press(&mut rt, "data-cleanup-query-review");
    let owner = probe.borrow().query_requests[0].0;
    let nonce = Nonce::from_host_bytes([11; 16]);
    probe.borrow_mut().query_reply = Some(Delivery {
        owner,
        result: Ok(Outcome::Reviewed {
            nonce: Some(nonce.clone()),
            cutoff_utc: None,
            count: 2,
        }),
    });
    settle(&mut rt);
    probe.borrow_mut().reject_cancels = true;
    press(&mut rt, "data-cleanup-query-cancel");
    assert!(!has(&rt, "data-cleanup-query-confirm"));
    let expected = (owner, Request::Cancel { nonce: Some(nonce) });
    assert_eq!(
        &probe.borrow().query_requests[1..],
        &[expected.clone(), expected.clone()]
    );
    probe.borrow_mut().reject_cancels = false;
    press(&mut rt, "data-cleanup-query-retry-cancel");
    assert_eq!(probe.borrow().query_requests[3], expected);
    probe.borrow_mut().query_reply = Some(Delivery {
        owner,
        result: Err(Error::Stale),
    });
    settle(&mut rt);
    assert_eq!(probe.borrow().query_requests.len(), 4);
    assert!(!has(&rt, "data-cleanup-query-retry-cancel"));
    press(&mut rt, "data-cleanup-scope-workflow");
    assert!(has(&rt, "data-cleanup-both-section"));
}
