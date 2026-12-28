//! History cleanup contracts and the mounted Settings → Behavior journey.
#[path = "common/mounted_settings.rs"]
mod mounted_settings;

use datazen_ui::views::data_cleanup_section::{
    CleanupMessage, CleanupRunDecision, DataCleanupSectionState, HistoryPurgeScope, RetentionMode,
    RETENTION_PRESETS,
};
use datazen_ui_api::native_combined_retention::{Choice, Error, Nonce, Request};
use mounted_settings::{has, mount, press, replace, text_of};

// ---- the pure state machine ---------------------------------------------------

#[test]
fn the_scope_collapse_follows_the_react_rule() {
    let mut state = DataCleanupSectionState::new();
    // Both (the default): all.
    assert_eq!(state.resolve_scope(), Some(HistoryPurgeScope::All));
    state.scope_workflow = false;
    assert_eq!(state.resolve_scope(), Some(HistoryPurgeScope::Query));
    state.scope_workflow = true;
    state.scope_query = false;
    assert_eq!(state.resolve_scope(), Some(HistoryPurgeScope::Workflow));
    state.scope_workflow = false;
    assert_eq!(state.resolve_scope(), None, "no scope checked");
}

#[test]
fn custom_days_parse_clamps_and_default() {
    let mut state = DataCleanupSectionState::new();
    assert_eq!(state.preset_days, 30, "the preset default is 30");
    state.set_custom_days("60");
    assert_eq!(state.retention_mode, RetentionMode::Custom);
    assert_eq!(state.custom_days_value(), 60);
    // Unparsable reads 1 (`Number(...) || 1`).
    state.set_custom_days("");
    assert_eq!(state.custom_days_value(), 1);
    state.set_custom_days("abc");
    assert_eq!(state.custom_days_value(), 1);
    // Zero reads 1 too.
    state.set_custom_days("0");
    assert_eq!(state.custom_days_value(), 1);
    // The 1..=365 clamp.
    state.set_custom_days("9999");
    assert_eq!(state.custom_days_value(), 365);
    state.set_custom_days("-4");
    assert_eq!(state.custom_days_value(), 1);
    // The default field starts at the preset default.
    assert_eq!(DataCleanupSectionState::new().custom_days_value(), 30);
}

#[test]
fn the_presets_and_modes_flip() {
    let mut state = DataCleanupSectionState::new();
    assert_eq!(RETENTION_PRESETS, [7, 30, 90]);
    state.select_preset(7);
    assert_eq!(state.retention_mode, RetentionMode::Preset);
    assert_eq!(state.preset_days, 7);
    state.select_clear_all();
    assert_eq!(state.retention_mode, RetentionMode::ClearAll);
    state.focus_custom();
    assert_eq!(state.retention_mode, RetentionMode::Custom);
}

#[test]
fn begin_run_decides_the_purge_bag() {
    // Preset: the preset days.
    let mut state = DataCleanupSectionState::new();
    state.select_preset(30);
    let CleanupRunDecision::Confirm {
        scope, retain_days, ..
    } = state.begin_run()
    else {
        panic!("a scoped run confirms");
    };
    assert_eq!(scope, HistoryPurgeScope::All);
    assert_eq!(retain_days, Some(30));

    // Clear all: null retainDays.
    let mut state = DataCleanupSectionState::new();
    state.select_clear_all();
    let CleanupRunDecision::Confirm { retain_days, .. } = state.begin_run() else {
        panic!();
    };
    assert_eq!(retain_days, None);

    // Custom: the clamped value.
    let mut state = DataCleanupSectionState::new();
    state.set_custom_days("120");
    let CleanupRunDecision::Confirm { retain_days, .. } = state.begin_run() else {
        panic!();
    };
    assert_eq!(retain_days, Some(120));

    // No scope: the noScope error, nothing armed.
    let mut state = DataCleanupSectionState::new();
    state.scope_query = false;
    state.scope_workflow = false;
    assert_eq!(state.begin_run(), CleanupRunDecision::NoScope);
    assert!(matches!(state.message, Some(CleanupMessage::Error { .. })));
}

#[test]
fn the_result_messages_and_busy_cycle() {
    let mut state = DataCleanupSectionState::new();
    state.begin_purge();
    assert!(state.busy);
    assert!(state.message.is_none());
    state.note_purge_result(Some(5));
    assert!(!state.busy, "finally clears busy");
    assert_eq!(state.message, Some(CleanupMessage::Success { count: 5 }));
    state.begin_purge();
    state.note_purge_result(None);
    assert!(!state.busy);
    assert!(matches!(state.message, Some(CleanupMessage::Error { .. })));
}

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
