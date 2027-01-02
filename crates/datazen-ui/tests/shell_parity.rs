
use datazen_ui::test_support::*;

fn root_shell() -> Runtime<AppState> {
    let mut rt = runtime();
    rt.frame(0.0);
    rt
}

fn element_by_key(rt: &Runtime<AppState>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("shell key {key} is laid out"))
}

#[test]
fn shell_ts_is_x_class_and_the_rune_root_carries_its_four_concerns() {
    let mut rt = root_shell();

    for key in [
        "datazen-root",
        "datazen-titlebar",
        "datazen-titlebar-label",
        "datazen-theme-toggle",
        "datazen-body",
        "datazen-page",
    ] {
        assert!(rt.find(key).is_some(), "shell chrome node missing: {key}");
    }

    for section in Section::ALL {
        let label = section.label();
        if section == Section::Tools {
            assert_eq!(label, "Tools");
            continue;
        }
        assert!(
            !label.starts_with("nav."),
            "rail label is localized: {label}"
        );
        assert_ne!(label, section.key(), "rail label is not a key echo");
    }
    let databases = element_by_key(&rt, &format!("rail-{}", Section::Connections.key()));
    assert_eq!(
        databases.label.as_deref(),
        Some(Section::Connections.label())
    );

    let titlebar = element_by_key(&rt, "datazen-titlebar");
    assert!(
        (titlebar.rect[3] - 40.0).abs() < 0.5,
        "titlebar is the 40pt chrome band, got {}",
        titlebar.rect[3]
    );

    let (x, y) = rt
        .find(&format!("rail-{}", Section::WorkspacePages.key()))
        .expect("workspace rail");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(rt.state.active, Section::WorkspacePages);
    let label = element_by_key(&rt, "datazen-titlebar-label");
    assert_eq!(label.text.as_deref(), Some(Section::WorkspacePages.label()));
}

#[test]
fn live_shell_and_settings_use_original_react_surface_roles_in_both_appearances() {
    for (system_dark, page, title, rail, selected) in [
        (false, "#f6f8fb", "#ffffff", "#f1f5f9", "#d9edf9"),
        (true, "#0b0e14", "#0a0d14", "#0e121b", "#172c3b"),
    ] {
        let env = Env {
            system_dark,
            scale: 1.0,
        };
        let mut rt = Runtime::new(AppState::default(), view, (1440.0, 900.0), env);
        rt.frame(0.0);
        let check = |rt: &Runtime<AppState>, key: &str, expected: &str| {
            assert_eq!(
                element_by_key(rt, key).fill,
                rune::color::hex(expected).expect("known CSS color"),
                "{key} (system_dark={system_dark})",
            );
        };
        check(&rt, "datazen-root", page);
        check(&rt, "datazen-titlebar", title);
        let (x, y) = rt.find("rail-settings").expect("Settings entry");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        check(&rt, "settings-nav", rail);
        check(&rt, "settings-nav-general", selected);
    }
}
