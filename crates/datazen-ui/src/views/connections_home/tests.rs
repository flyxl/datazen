use super::*;
use datazen_ui_api::native_connection_folders::NativeFolderView;
use rune::{Cx, Env, Runtime};

fn mounted_home(state: &AppState, _: &mut Cx<AppState>) -> El {
    connections_home(state, tok::theme(false), false)
}

#[test]
fn mounted_home_counts_only_distinct_saved_group_memberships_before_filtering() {
    let profiles = [("one", "Alpha"), ("two", "Beta"), ("three", "Gamma")];
    let mut state = AppState::default();
    state.connection.desktop_connections = Some(
        profiles
            .into_iter()
            .map(|(id, name)| ConnectionProfile {
                id: id.into(),
                name: name.into(),
                engine: "sqlite".into(),
                host: None,
            })
            .collect(),
    );
    state.connection.native_folders.view = Some(NativeFolderView {
        deletable_names: Vec::new(),
        navigator: None,
        names: ["old", "Old", "empty-folder"]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        memberships: [
            ("one", "old"),
            ("two", "old"),
            ("three", "Old"),
            ("gone", "stale"),
        ]
        .into_iter()
        .map(|(id, label)| (id.into(), label.into()))
        .collect(),
    });
    let mut rt = Runtime::new(
        state,
        mounted_home,
        (1440.0, 816.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    let assert_groups = |rt: &Runtime<AppState>, groups| {
        let subtitle = rt
            .elements()
            .into_iter()
            .find(|el| el.key.as_deref() == Some("connections-home-subtitle") && !el.exiting)
            .expect("mounted home subtitle");
        let expected = format!(
            "3 {} · {groups} {} · 1 {}",
            t("connWin.home.hero.subtitleConnections"),
            t("connWin.home.hero.subtitleGroups"),
            t("connWin.home.hero.subtitleTypes"),
        );
        assert_eq!(subtitle.text.as_deref(), Some(expected.as_str()));
    };
    rt.frame(0.0);
    let elements = rt.elements();
    let text_for = |key: &str| {
        elements
            .iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .and_then(|element| element.text.as_deref())
    };
    let connections_title = t("hub.frequent");
    let recent_title = t("connWin.home.recentQueries");
    let recent_empty = t("connWin.home.noRecentQueries");
    let new_connection = t("common.newConnection");
    assert_eq!(
        text_for("connections-section-title"),
        Some(connections_title)
    );
    assert_eq!(text_for("connections-recent-title"), Some(recent_title));
    assert_eq!(text_for("home-recent-empty-i18n"), Some(recent_empty));
    assert!(elements.iter().any(|element| {
        !element.exiting && element.key.as_deref() == Some("connections-recent-card")
    }));
    assert!(elements.iter().any(|element| {
        !element.exiting && element.key.as_deref() == Some("connections-recent-empty")
    }));
    assert!(!elements.iter().any(|element| {
        !element.exiting
            && matches!(
                element.text.as_deref(),
                Some("Your connections" | "Recent queries" | "No recent queries")
            )
    }));
    let create = elements
        .iter()
        .find(|element| element.key.as_deref() == Some("connection-new") && !element.exiting)
        .expect("new connection button");
    assert_eq!(create.label.as_deref(), Some(new_connection));
    assert_groups(&rt, 2);

    let (x, y) = rt.find("home-connections-filter").expect("mounted filter");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.paste("Alpha");
    rt.frame(0.0);
    assert_eq!(rt.state.connection.connection_search.text, "Alpha");
    let cards = rt.elements();
    assert!(cards
        .iter()
        .any(|el| el.key.as_deref() == Some("home-conn-card-one") && !el.exiting));
    assert!(!cards
        .iter()
        .any(|el| el.key.as_deref() == Some("home-conn-card-two") && !el.exiting));
    assert_groups(&rt, 2);

    rt.state.connection.native_folders.view.as_mut().unwrap().memberships[2]
        .1
        .clear();
    rt.invalidate();
    rt.frame(0.0);
    assert_groups(&rt, 1);

    rt.state.connection.native_folders.view = None;
    rt.invalidate();
    rt.frame(0.0);
    assert_groups(&rt, 0);
}

#[test]
fn desktop_lookups_keep_live_ownership_distinct_from_demo_and_duplicate_names() {
    let mut state = AppState::default();
    let demo = state
        .visible_profiles()
        .first()
        .expect("demo inventory")
        .clone();
    state.connection.desktop_connection = Some(demo.id.clone());
    assert!(state.visible_profile(&demo.id).is_some());
    assert!(state.current_desktop_profile().is_none());
    state.connection.desktop_connections = Some(Vec::new());
    assert!(state.visible_profiles().is_empty());
    assert!(state.unique_desktop_profile(&demo.id).is_none());

    let mut other = demo.clone();
    other.name.push_str(" duplicate");
    state.connection.desktop_connections = Some(vec![demo.clone(), other]);
    assert_eq!(state.current_desktop_profile(), Some(&demo));
    assert!(state.unique_desktop_profile(&demo.id).is_none());
    state.connection.desktop_connections = Some(vec![demo.clone()]);
    assert_eq!(state.unique_desktop_profile(&demo.id), Some(&demo));
}
