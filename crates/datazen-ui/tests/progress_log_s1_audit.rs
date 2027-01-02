
use datazen_ui::views::{visible_range, ProgressLogState};

fn tanstack_window(scroll_top: f64, viewport_height: f64, count: usize) -> (usize, usize) {
    if count == 0 || viewport_height <= 0.0 {
        return (0, 0);
    }
    let top = scroll_top.max(0.0);
    let last = count - 1;
    let start_index = ((top / 20.0).floor() as usize).min(last);
    let mut end_index = start_index;
    while end_index < last && (end_index as f64 + 1.0) * 20.0 < top + viewport_height {
        end_index += 1;
    }
    let start = start_index.saturating_sub(20);
    let end = (end_index + 20).min(last);
    (start, end + 1)
}

#[test]
fn audit_visible_range_matches_tanstack_on_the_reachable_domain() {
    for count in [1usize, 2, 10, 21, 100, 1500] {
        for viewport in [1.0f64, 20.0, 50.0, 200.0, 333.0] {
            let max_scroll = (count as f64 * 20.0 - viewport).max(0.0);
            let mut positions = vec![0.0, 0.5, 19.9, 20.0, 37.0, 100.0, 400.0, max_scroll];
            if max_scroll > 0.0 {
                positions.push((max_scroll - 0.5).max(0.0));
            }
            for scroll_top in positions {
                if scroll_top > max_scroll {
                    continue;
                }
                assert_eq!(
                    visible_range(scroll_top, viewport, count),
                    tanstack_window(scroll_top, viewport, count),
                    "count={count} viewport={viewport} scroll_top={scroll_top}"
                );
            }
        }
    }
}

#[test]
fn audit_visible_range_past_end_clamps_like_tanstack() {
    assert_eq!(visible_range(2000.0, 200.0, 100), (79, 100));
    assert_eq!(visible_range(5000.0, 200.0, 100), (79, 100));
    assert_eq!(
        visible_range(2000.0, 200.0, 100),
        tanstack_window(2000.0, 200.0, 100)
    );
    assert_eq!(
        visible_range(5000.0, 200.0, 100),
        tanstack_window(5000.0, 200.0, 100)
    );
}

#[test]
fn audit_visible_range_zero_viewport_is_empty_like_tanstack() {
    assert_eq!(visible_range(400.0, 0.0, 100), (0, 0));
    assert_eq!(visible_range(0.0, -8.0, 40), (0, 0));
    assert_eq!(tanstack_window(400.0, 0.0, 100), (0, 0));
}

#[test]
fn audit_copy_feedback_fail_then_repress_then_stale_reports() {
    let mut state = ProgressLogState::new();
    let first = state.copy_pressed();
    assert!(state.fail_copy(first));
    assert!(!state.copied);
    let second = state.copy_pressed();
    assert!(state.copied);
    assert!(!state.expire_copy_feedback(first));
    assert!(!state.fail_copy(first));
    assert!(state.copied);
    assert_eq!(state.copy_request, second);
    assert!(state.fail_copy(second));
    assert!(!state.copied);
}

#[test]
fn audit_copy_feedback_second_click_survives_first_timer() {
    let mut state = ProgressLogState::new();
    let first = state.copy_pressed();
    let second = state.copy_pressed();
    assert!(!state.expire_copy_feedback(first));
    assert!(state.copied);
    assert!(state.expire_copy_feedback(second));
    assert!(!state.copied);
}
