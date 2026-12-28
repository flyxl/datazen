//! Observe actual shell geometry while varying the window's real controls.

use datazen_ui::test_support::*;

fn rect(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("shell key {key} is laid out"))
        .rect
}

fn settle(rt: &mut Runtime<AppState>) {
    for _ in 0..48 {
        rt.frame(1.0 / 60.0);
    }
}

fn assert_title_is_centered(rt: &Runtime<AppState>) {
    let [window_x, _, window_width, _] = rect(rt, "datazen-titlebar");
    let [left_x, _, left_width, _] = rect(rt, "rune-titlebar-left");
    let [right_x, _, _, _] = rect(rt, "datazen-theme-toggle");
    let [label_x, _, label_width, _] = rect(rt, "datazen-titlebar-label");
    assert!((window_x + window_width * 0.5 - label_x - label_width * 0.5).abs() < 1.0);
    assert!(label_x >= left_x + left_width - 0.5);
    assert!(label_x + label_width <= right_x + 0.5);
}

#[test]
fn titlebar_follows_platform_insets_without_reserving_phantom_buttons() {
    let mut rt = runtime();
    settle(&mut rt);
    let left = rect(&rt, "rune-titlebar-left")[0];
    let right = rect(&rt, "datazen-theme-toggle")[0];
    assert_title_is_centered(&rt);

    let leading = rune::Chrome::DEFAULT.titlebar_inset();
    assert!(
        leading > 50.0,
        "legacy default emulates macOS traffic lights"
    );
    // Native headless can still report a legacy Mac traffic-light inset
    // even when the per-platform chrome has no leading caption.
    rt.set_titlebar_inset(leading);
    settle(&mut rt);
    assert_eq!(rect(&rt, "rune-titlebar-left")[0], left);

    let mut platform = rune::ChromeInsets::default();
    platform.leading = leading;
    platform.trailing = 3.0 * rune::Titlebar::CAPTION_BUTTON_WIDTH;
    platform.height = 40.0;
    rt.set_chrome_insets(platform);
    settle(&mut rt);
    assert!((rect(&rt, "rune-titlebar-left")[0] - left - leading).abs() < 1.0);
    let [toggle_x, _, toggle_w, _] = rect(&rt, "datazen-theme-toggle");
    assert!(toggle_x < right);
    assert!((toggle_x + toggle_w - (1440.0 - platform.trailing - 2.0)).abs() < 1.0);
    assert_title_is_centered(&rt);
}

#[test]
fn settings_shows_its_original_localized_title_and_leading_back_button() {
    let mut rt = runtime();
    rt.state.open_settings(None);
    settle(&mut rt);
    assert_eq!(rect(&rt, "settings-back"), [12.0, 6.0, 28.0, 28.0]);
    let title = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("datazen-titlebar-label"))
        .expect("Settings title");
    assert_eq!(
        title.text.as_deref(),
        Some(datazen_ui::i18n::t("win.settings"))
    );
    assert_title_is_centered(&rt);
}

#[test]
fn connected_long_title_stays_centered_when_resizing_and_returning_from_settings() {
    let mut state = AppState::default();
    let name = "DataZen Geometry Fixture ".repeat(32);
    state.desktop_connections = Some(vec![ConnectionProfile {
        id: "geometry".into(),
        name: name.clone(),
        engine: "sqlite".into(),
        host: None,
    }]);
    state.desktop_connection = Some("geometry".into());
    state.desktop_catalog = Some(Catalog {
        databases: Vec::new(),
    });
    state.active = Section::Workspace;
    let mut rt = Runtime::new(state, view, (1440.0, 900.0), Env::new(false, 1.0));
    let mut insets = rune::ChromeInsets::default();
    insets.leading = 66.0;
    insets.height = 40.0;
    rt.set_chrome_insets(insets);

    for (size, scale) in [((1440.0, 900.0), 1.0), ((960.0, 640.0), 2.0)] {
        rt.set_viewport(size, scale);
        settle(&mut rt);
        assert_title_is_centered(&rt);
        let title = rt
            .elements()
            .into_iter()
            .find(|node| !node.exiting && node.key.as_deref() == Some("datazen-titlebar-label"))
            .expect("connection title");
        assert!(title
            .text
            .as_deref()
            .is_some_and(|text| text.starts_with(&name)));
        assert!(
            title.truncate && title.text_cut,
            "the long title must ellipsize"
        );
        assert_eq!(rect(&rt, "datazen-titlebar")[3], 40.0);
    }

    let (x, y) = rt.find("rail-settings").expect("settings entry");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.active, Section::Settings);
    assert_title_is_centered(&rt);
    let (x, y) = rt.find("settings-back").expect("settings back");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.active, Section::Workspace);
    assert_title_is_centered(&rt);
    assert_eq!(rt.state.desktop_connection.as_deref(), Some("geometry"));
    assert!(rt
        .presented_focus_key()
        .is_some_and(|key| key.ends_with("rail-settings")));
}

#[test]
fn navigator_resize_discards_cancelled_preview_and_restores_committed_width() {
    use datazen_ui::{NAVIGATOR_WIDTH_DEFAULT, NAVIGATOR_WIDTH_KEY};
    use datazen_ui_api::WorkspaceApi;

    let mut state = AppState::default();
    state.workspace.connect("local").unwrap();
    state.open_table_tab("customers").unwrap();
    state.active = Section::Workspace;
    let mut rt = Runtime::new(state, view, (960.0, 640.0), Env::new(false, 1.0));
    let handle = format!("splitter:{NAVIGATOR_WIDTH_KEY}");
    let click = |rt: &mut Runtime<AppState>, key: &str| {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    };
    settle(&mut rt);
    let initial = rect(&rt, &handle)[0];
    let (x, y) = rt.find(&handle).unwrap();
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.splitter_preview,
        Some((NAVIGATOR_WIDTH_KEY.into(), NAVIGATOR_WIDTH_DEFAULT))
    );
    rt.pointer_move(x + 44.0, y);
    settle(&mut rt);
    assert!(
        (rect(&rt, &handle)[0] - initial - 44.0).abs() < 1.0,
        "{:?}",
        rt.state.splitter_preview
    );
    assert_eq!(rt.state.layout_size(NAVIGATOR_WIDTH_KEY), None);

    rt.cancel_pointer();
    settle(&mut rt);
    assert!((rect(&rt, &handle)[0] - initial).abs() < 1.0);
    assert_eq!(rt.state.layout_size(NAVIGATOR_WIDTH_KEY), None);

    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(x + 55.0, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x + 55.0, y);
    settle(&mut rt);
    assert_eq!(
        rt.state.layout_size(NAVIGATOR_WIDTH_KEY),
        Some(NAVIGATOR_WIDTH_DEFAULT + 55)
    );
    assert!((rect(&rt, &handle)[0] - initial - 55.0).abs() < 1.0);

    click(&mut rt, "rail-settings");
    assert!(rt.find(&handle).is_none());
    click(&mut rt, "settings-back");
    assert_eq!(rt.state.active, Section::Workspace);
    assert!((rect(&rt, &handle)[0] - initial - 55.0).abs() < 1.0);
    assert!(rt.find("data-grid").is_some());
}

#[test]
fn narrow_scaled_window_keeps_settings_chrome_clear_and_back_reachable() {
    for dark in [false, true] {
        let mut rt = Runtime::new(
            AppState::default(),
            view,
            (960.0, 640.0),
            Env {
                system_dark: dark,
                scale: 2.0,
            },
        );
        let mut insets = rune::ChromeInsets::default();
        insets.leading = 66.0;
        insets.height = 40.0;
        rt.set_chrome_insets(insets);
        rt.state.open_settings(None);
        settle(&mut rt);
        assert_title_is_centered(&rt);

        rt.window_focus(false);
        settle(&mut rt);
        rt.window_focus(true);
        let (x, y) = rt.find("settings-back").expect("Back stays reachable");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt);
        assert_eq!(rt.state.active, Section::Connections);
        assert_title_is_centered(&rt);
        let focused = |rt: &Runtime<AppState>| {
            rt.elements()
                .into_iter()
                .find(|node| node.focused && !node.exiting)
                .and_then(|node| node.key)
        };
        assert_eq!(focused(&rt).as_deref(), Some("rail-settings"));
        let enter = rune::KeyEvent {
            key: rune::Key::Enter,
            mods: rune::Mods::default(),
        };
        rt.key(enter.clone());
        rt.key_up(enter);
        settle(&mut rt);
        assert_eq!(rt.state.active, Section::Settings);

        rt.update(|_, tx| tx.focus("settings-back", true));
        settle(&mut rt);
        let space = rune::KeyEvent {
            key: rune::Key::Text(" ".into()),
            mods: rune::Mods::default(),
        };
        rt.key(space.clone());
        rt.key_up(space);
        settle(&mut rt);
        assert_eq!(rt.state.active, Section::Connections);
        assert_eq!(focused(&rt).as_deref(), Some("rail-settings"));
    }
}

// ConnectionPage's Back button uses surface tokens, not the menu's titlebar inks.
// Hover the button padding (outside the SVG): the entire hit target must tint it.
#[test]
fn settings_back_glyph_tracks_the_button_hover_in_both_themes() {
    for (dark, normal, hovered) in [
        (false, "#58708dff", "#26364dff"),
        (true, "#8b94a7ff", "#e6eaf2ff"),
    ] {
        let mut rt = Runtime::new(
            AppState::default(),
            view,
            (1440.0, 900.0),
            Env {
                system_dark: dark,
                scale: 1.0,
            },
        );
        rt.state.open_settings(None);
        settle(&mut rt);
        let node = |rt: &Runtime<AppState>, key: &str| {
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"))
        };
        let back = node(&rt, "settings-back");
        assert!(back.focusable);
        assert_eq!(back.radius, 9.0, "settings back button, dark={dark}");
        let initial = node(&rt, "settings-back-icon");
        assert_eq!(initial.rect, [18.0, 12.0, 16.0, 16.0]);
        assert_eq!(initial.text_color.unwrap().hex(), normal);

        let [x, y, _, _] = back.rect;
        rt.pointer_move(x + 3.0, y + 14.0);
        settle(&mut rt);
        assert_eq!(
            node(&rt, "settings-back-icon").text_color.unwrap().hex(),
            hovered
        );
        rt.pointer_move(x + 3.0, y + 40.0);
        settle(&mut rt);
        assert_eq!(
            node(&rt, "settings-back-icon").text_color.unwrap().hex(),
            normal
        );
    }
}

// The real host, not a SettingsContent fixture: keep the previously selected
// route while tabbing and use the same activation callback as a mouse click.
#[test]
fn settings_nav_is_tabbable_with_dom_button_activation() {
    use rune::{Key, KeyEvent, Mods};

    let mut rt = runtime();
    rt.state.open_settings(None);
    // A row with its own keyboard action remains reachable even under
    // Apple's "Tab only visits fields" preference.
    rt.set_full_keyboard_access(false);
    rt.set_tab_visits_controls(false);
    settle(&mut rt);
    let key = |rt: &mut Runtime<AppState>, key, shift| {
        let event = KeyEvent {
            key,
            mods: Mods {
                shift,
                ..Mods::default()
            },
        };
        rt.key(event.clone());
        if !matches!(&event.key, Key::Text(t) if t == " ") {
            rt.key_up(event);
        }
        settle(rt);
    };
    let focused = |rt: &Runtime<AppState>| {
        rt.elements()
            .into_iter()
            .find(|e| e.focused && !e.exiting)
            .and_then(|e| e.key)
    };
    for _ in 0..64 {
        key(&mut rt, Key::Tab, false);
        if focused(&rt).as_deref() == Some("settings-nav-general") {
            break;
        }
    }
    assert_eq!(focused(&rt).as_deref(), Some("settings-nav-general"));
    key(&mut rt, Key::Tab, false);
    assert_eq!(focused(&rt).as_deref(), Some("settings-nav-appearance"));
    assert!(rt
        .elements()
        .iter()
        .any(|e| e.focus_visible && e.focused && e.role == "button"));
    key(&mut rt, Key::Down, false);
    assert_eq!(focused(&rt).as_deref(), Some("settings-nav-appearance"));
    assert_eq!(
        rt.state.settings_section(),
        "general",
        "focus alone never selects"
    );
    key(&mut rt, Key::Enter, false);
    assert_eq!(rt.state.settings_section(), "appearance");
    assert_eq!(focused(&rt).as_deref(), Some("settings-nav-appearance"));

    key(&mut rt, Key::Tab, false);
    assert_eq!(focused(&rt).as_deref(), Some("settings-nav-dataBrowsing"));
    let space = KeyEvent {
        key: Key::Text(" ".into()),
        mods: Mods::default(),
    };
    key(&mut rt, space.key.clone(), false);
    rt.repeat_key(space.clone());
    settle(&mut rt);
    assert_eq!(
        rt.state.settings_section(),
        "appearance",
        "Space does not click until release"
    );
    assert!(rt.key_up(space.clone()));
    settle(&mut rt);
    assert_eq!(rt.state.settings_section(), "dataBrowsing");
    assert_eq!(focused(&rt).as_deref(), Some("settings-nav-dataBrowsing"));

    key(&mut rt, Key::Tab, true);
    assert_eq!(focused(&rt).as_deref(), Some("settings-nav-appearance"));
    key(&mut rt, space.key.clone(), false);
    key(&mut rt, Key::Tab, true);
    assert_eq!(focused(&rt).as_deref(), Some("settings-nav-general"));
    key(&mut rt, Key::Tab, false);
    assert_eq!(focused(&rt).as_deref(), Some("settings-nav-appearance"));
    rt.repeat_key(space.clone());
    settle(&mut rt);
    assert!(rt.key_up(space));
    settle(&mut rt);
    assert_eq!(
        rt.state.settings_section(),
        "dataBrowsing",
        "a lost focus cancels the old press"
    );

    let (x, y) = rt
        .find("settings-nav-editor")
        .expect("editor navigation button");
    rt.pointer_down(x, y);
    settle(&mut rt);
    assert_eq!(
        rt.state.settings_section(),
        "dataBrowsing",
        "pointer press still waits for release"
    );
    rt.pointer_move(x + 180.0, y);
    rt.pointer_up(x + 180.0, y);
    settle(&mut rt);
    assert_eq!(
        rt.state.settings_section(),
        "dataBrowsing",
        "release outside cancels the click"
    );
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.settings_section(), "editor");
}

#[test]
fn settings_back_returns_keyboard_focus_to_the_settings_rail() {
    use rune::{Key, KeyEvent, Mods};

    let mut rt = runtime();
    rt.state.open_settings(Some("editor"));
    settle(&mut rt);
    let focused = |rt: &Runtime<AppState>, key: &str| {
        rt.elements().into_iter().any(|node| {
            !node.exiting && node.focused && node.focus_visible && node.key.as_deref() == Some(key)
        })
    };
    for _ in 0..48 {
        if focused(&rt, "settings-back") {
            break;
        }
        rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        });
        settle(&mut rt);
    }
    assert!(focused(&rt, "settings-back"));
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(rt.state.active, Section::Connections);
    assert!(focused(&rt, "rail-settings"));
}
