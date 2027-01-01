//! Independent audit for the refresh state and the real shared control.

#[path = "common/refresh_completion.rs"]
mod fixture;
use datazen_ui::i18n::t;
use datazen_ui::views::query::toolbar::refresh_completion_button::RefreshCompletionState;
use fixture::*;

#[test]
fn begin_refresh_guard_ignores_empty_session_and_busy_state() {
    let mut s = RefreshCompletionState::default();
    assert!(
        !s.begin_refresh("") && !s.begin_refresh("  "),
        "empty session refuses"
    );
    assert!(!s.can_begin(None));
    assert!(!s.busy, "a refused click does not mark busy");
    s.busy = true;
    assert!(
        !s.begin_refresh("connection-1"),
        "busy refuses a duplicate request"
    );
    s.busy = false;
    s.error = "stale error".to_owned();
    assert!(s.begin_refresh("connection-1"));
    assert!(s.busy);
    assert!(s.error.is_empty(), "starting removes prior error");
}

#[test]
fn error_answer_clears_busy_and_discards_a_prior_success_message() {
    let mut s = RefreshCompletionState::default();
    assert!(s.begin_refresh("connection-1"));
    assert!(
        s.apply_refresh(Ok(())).is_some(),
        "success transfers a notice"
    );
    assert!(s.begin_refresh("connection-1"));
    let notice = s.apply_refresh(Err("schema reload failed".to_owned()));
    assert!(!s.busy, "error answer clears busy");
    assert_eq!(
        s.error, "schema reload failed",
        "error is retained for tooltip"
    );
    assert_eq!(notice, None, "an error does not report success");
    assert_eq!(s.title(), "schema reload failed");
}

#[test]
fn full_label_button_keeps_name_and_error_tooltip() {
    let mut s = Scene::new(true);
    s.icon_only = false;
    s.refresh.error = "boom".to_owned();
    let rt = runtime(s, DESIGN);
    let el = element(&rt);
    assert_eq!(
        el.label.as_deref(),
        Some(t("query.refreshCompletion")),
        "audit: a full-label button keeps the exact accessible name"
    );
    assert_eq!(
        el.help.as_deref(),
        Some("boom"),
        "audit: the tooltip is the error text, not the button label"
    );
}

#[test]
fn default_tooltip_and_name_are_the_exact_i18n_strings() {
    let rt = runtime(Scene::new(false), MIN);
    let el = element(&rt);
    assert_eq!(
        el.label.as_deref(),
        Some(t("query.refreshCompletion")),
        "audit: accessible name is query.refreshCompletion"
    );
    assert_eq!(
        el.help.as_deref(),
        Some(t("query.refreshCompletionTitle")),
        "audit: default tooltip is query.refreshCompletionTitle"
    );
    assert_eq!(
        el.text.as_deref().unwrap_or(""),
        "",
        "audit: icon-only shows no text"
    );
}

#[test]
fn button_rect_is_present_sized_and_in_bounds_at_both_sizes_and_palettes() {
    for (w, h) in [MIN, DESIGN] {
        for dark in [true, false] {
            for icon_only in [true, false] {
                let mut s = Scene::new(dark);
                s.icon_only = icon_only;
                let rt = runtime(s, (w, h));
                let el = element(&rt);
                let [x, y, bw, bh] = el.rect;
                assert!(bw > 0.0 && bh > 0.0, "audit: button has a positive rect at {w}x{h} dark={dark} icon_only={icon_only}: {:?}", el.rect);
                assert!(x >= -0.5 && x + bw <= w + 0.5, "audit: button overflows horizontally at {w}x{h} dark={dark} icon_only={icon_only}: {:?}", el.rect);
                assert!(y >= -0.5 && y + bh <= h + 0.5, "audit: button overflows vertically at {w}x{h} dark={dark} icon_only={icon_only}: {:?}", el.rect);
            }
        }
    }
}
