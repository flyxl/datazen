//! T514: exact label/tooltip, disabled sources, double-click guard,
//! refresh action and geometry of the real shared button.

#[path = "common/refresh_completion.rs"]
mod fixture;
use datazen_ui::i18n::t;
use datazen_ui::views::query::toolbar::refresh_completion_button::RefreshCompletionState;
use fixture::*;

#[test]
fn icon_only_button_uses_the_exact_label_and_tooltip() {
    let rt = runtime(Scene::new(true), DESIGN);
    assert_eq!(
        element(&rt).label.as_deref(),
        Some(t("query.refreshCompletion"))
    );
    assert_eq!(
        element(&rt).help.as_deref(),
        Some(t("query.refreshCompletionTitle"))
    );
    assert!(element(&rt).focusable, "an enabled trigger takes focus");
    assert_eq!(
        element(&rt).text.as_deref().unwrap_or(""),
        "",
        "icon-only shows no text"
    );
}

#[test]
fn all_three_disabled_sources_block_press_and_focus() {
    for state in [
        {
            let mut s = Scene::new(false);
            s.blocked = true;
            s
        },
        {
            let mut s = Scene::new(false);
            s.connection = None;
            s
        },
        {
            let mut s = Scene::new(false);
            s.connection = Some("  ".into());
            s
        },
        {
            let mut s = Scene::new(false);
            s.refresh.busy = true;
            s
        },
    ] {
        let mut rt = runtime(state, MIN);
        assert!(!element(&rt).focusable, "disabled state blocks focus");
        click(&mut rt);
        assert_eq!(rt.state.actions, 0, "a disabled trigger emits no action");
    }
    let rt = runtime(Scene::new(true), MIN);
    assert!(element(&rt).focusable, "the default state is enabled");
}

#[test]
fn error_replaces_the_title_and_only_success_reports_done() {
    let mut scene = Scene::new(true);
    assert_eq!(
        scene
            .refresh
            .apply_refresh(Err("metadata refresh failed".to_owned())),
        None
    );
    assert_eq!(scene.refresh.title(), "metadata refresh failed");
    let rt = runtime(scene, MIN);
    assert_eq!(
        element(&rt).help.as_deref(),
        Some("metadata refresh failed")
    );

    let mut state = RefreshCompletionState::default();
    assert!(state.begin_refresh("connection-1"));
    let notice = state.apply_refresh(Ok(()));
    assert_eq!(state.title(), t("query.refreshCompletionTitle"));
    assert_eq!(notice.as_deref(), Some(t("query.refreshCompletionDone")));
}

#[test]
fn a_click_emits_refresh_once_and_the_busy_guard_holds() {
    let mut rt = runtime(Scene::new(false), DESIGN);
    click(&mut rt);
    assert_eq!(rt.state.actions, 1);
    assert!(
        rt.state.refresh.busy,
        "the owner marks the button busy while refreshing"
    );
    assert!(!element(&rt).focusable, "the busy button is disabled");
    click(&mut rt);
    assert_eq!(rt.state.actions, 1, "a second click is ignored while busy");
    let notice = rt.state.refresh.apply_refresh(Ok(()));
    assert!(!rt.state.refresh.busy, "the answer clears busy");
    assert_eq!(notice.as_deref(), Some(t("query.refreshCompletionDone")));
    rt.invalidate();
    rt.frame(0.0);
    assert!(
        element(&rt).focusable,
        "the button is enabled once the answer lands"
    );
}

#[test]
fn full_label_button_keeps_the_same_key_and_action() {
    let mut state = Scene::new(true);
    state.icon_only = false;
    let mut rt = runtime(state, MIN);
    assert_eq!(
        element(&rt).label.as_deref(),
        Some(t("query.refreshCompletion"))
    );
    click(&mut rt);
    assert_eq!(rt.state.actions, 1);
}

#[test]
fn geometry_stays_inside_both_windows_in_both_themes() {
    for (width, height) in [MIN, DESIGN] {
        for dark in [true, false] {
            for icon_only in [true, false] {
                let mut state = Scene::new(dark);
                state.icon_only = icon_only;
                state.refresh.error = "a long metadata refresh failure message".to_owned();
                let rt = runtime(state, (width, height));
                for element in rt.elements().into_iter().filter(|e| !e.exiting) {
                    let [x, y, w, h] = element.rect;
                    assert!(
                        x >= -0.5 && x + w <= width + 0.5,
                        "{width}x{height} dark={dark} icon_only={icon_only}: {:?} {:?} overflows horizontally",
                        element.key,
                        element.rect
                    );
                    assert!(
                        y >= -0.5 && y + h <= height + 0.5,
                        "{width}x{height} dark={dark} icon_only={icon_only}: {:?} {:?} overflows vertically",
                        element.key,
                        element.rect
                    );
                }
            }
        }
    }
}
