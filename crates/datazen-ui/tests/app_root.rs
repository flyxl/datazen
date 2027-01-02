
use datazen_ui::test_support::*;

fn root_runtime(state: AppState, size: (f32, f32), dark: bool) -> Runtime<AppState> {
    let mut rt = Runtime::new(
        state,
        view,
        size,
        Env { system_dark: dark, scale: 1.0 },
    );
    rt.frame(0.0);
    rt
}

fn element(rt: &Runtime<AppState>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("{key} is laid out"))
}

fn has_key(rt: &Runtime<AppState>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

#[test]
fn the_first_frame_is_the_window_itself_not_a_loading_chrome() {
    let rt = root_runtime(AppState::default(), (1440.0, 900.0), true);

    for key in [
        "datazen-root",
        "datazen-titlebar",
        "datazen-titlebar-label",
        "datazen-theme-toggle",
        "datazen-body",
        "datazen-page",
        "datazen-rail",
    ] {
        assert!(has_key(&rt, key), "{key} present on the first frame");
    }

    for section in [
        "connections",
        "workflows",
        "dashboards",
        "workspace",
        "wapps",
        "settings",
    ] {
        assert!(
            has_key(&rt, &format!("rail-{section}")),
            "rail-{section} present on the first frame"
        );
    }

    let loading = rt.elements().iter().any(|e| {
        e.label.as_deref() == Some("Loading") || e.text.as_deref() == Some("Loading")
    });
    assert!(
        !loading,
        "no loading announcement: the window is composed directly"
    );
}

#[test]
fn the_root_fills_the_window_within_bounds_at_both_sizes_and_both_themes() {
    for (w, h) in [(960.0, 640.0), (1440.0, 816.0)] {
        for dark in [true, false] {
            let rt = root_runtime(AppState::default(), (w, h), dark);

            let root = element(&rt, "datazen-root");
            assert!(
                (root.rect[0] - 0.0).abs() < 0.5
                    && (root.rect[1] - 0.0).abs() < 0.5
                    && (root.rect[2] - w).abs() < 0.5
                    && (root.rect[3] - h).abs() < 0.5,
                "the root fills {w}x{h} (dark={dark}): {:?}",
                root.rect
            );

            let titlebar = element(&rt, "datazen-titlebar");
            assert!(
                (titlebar.rect[3] - 40.0).abs() < 0.5,
                "the titlebar keeps its 40pt band: {:?}",
                titlebar.rect
            );

            let body = element(&rt, "datazen-body");
            assert!(
                (body.rect[1] - 40.0).abs() < 0.5
                    && (body.rect[1] + body.rect[3] - h).abs() < 0.5,
                "the body fills the window under the chrome: {:?}",
                body.rect
            );

            for key in ["datazen-root", "datazen-titlebar", "datazen-body", "datazen-page"] {
                let e = element(&rt, key);
                assert!(
                    e.rect[0] >= -0.5 && e.rect[0] + e.rect[2] <= w + 0.5,
                    "{key} out of {w}x{h} (dark={dark}): {:?}",
                    e.rect
                );
            }
        }
    }
}

#[test]
fn the_router_is_wired_view_through_app_root_to_the_main_window() {
    let app = include_str!("../src/app.rs");
    assert!(
        app.contains("views::app_root("),
        "app.rs hands its one view entry to the root component"
    );
    assert!(
        !app.contains("views::main_page("),
        "app.rs no longer bypasses the root: App.tsx owns the window routing"
    );

    let root = include_str!("../src/views/app_root.rs");
    assert!(
        root.contains("main_page(state, cx)"),
        "the root's one reachable arm composes the main window's root"
    );
}
