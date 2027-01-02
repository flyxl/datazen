
#[path = "common/connection_home.rs"]
mod home;

use datazen_ui::views::{home_copy_tick, HOME_COPY_FEEDBACK_MS};
use home::*;
use rune::Tx;

#[test]
fn card_and_action_open_their_own_connection() {
    let profiles = vec![
        profile("local", "Primary", "postgres"),
        profile("replica", "Replica", "postgres"),
    ];
    let mut rt = runtime(true, (1440.0, 816.0), profiles);
    for (marker, target, id) in [
        ("home-conn-card-local", "connection-local", "local"),
        ("home-conn-connect-replica", "conn-open-replica", "replica"),
    ] {
        if !has(&rt, target) {
            click(&mut rt, "rail-connections");
        }
        assert!(!element(&rt, marker).focusable);
        assert!(element(&rt, marker)
            .path
            .starts_with(&element(&rt, target).path));
        click(&mut rt, target);
        assert_eq!(
            rt.state.connection.recent_connection_ids.first().map(String::as_str),
            Some(id)
        );
        assert!(rt.state.connection_is_open(id));
    }
}

#[test]
fn filter_matches_engine_and_host_but_not_internal_ids() {
    let mut profiles = fixtures();
    profiles[0].name = "Primary".into();
    profiles[2].host = Some("cache.internal".into());
    let mut rt = runtime(true, (1440.0, 816.0), profiles);
    for (query, visible, hidden) in [
        (
            "postgresql",
            "home-conn-card-conn-1",
            "home-conn-card-conn-2",
        ),
        (
            "cache.internal",
            "home-conn-card-conn-3",
            "home-conn-card-conn-1",
        ),
        (
            "conn-3",
            "home-connections-no-match",
            "home-conn-card-conn-3",
        ),
    ] {
        click(&mut rt, "home-connections-filter");
        rt.paste(query);
        rt.frame(0.0);
        assert!(has(&rt, visible), "{query} should show {visible}");
        assert!(!has(&rt, hidden), "{query} should hide {hidden}");
        click(&mut rt, "home-connections-filter-clear");
    }
}

#[test]
fn connection_card_is_one_action_in_both_states() {
    let mut rt = runtime(true, (1440.0, 816.0), fixtures());
    assert!(texts(&rt).iter().any(|x| x == "PostgreSQL"));
    for id in [None, Some("conn-1".to_owned())] {
        rt.state.connection.desktop_connection = id;
        refresh(&mut rt);
        assert!(!has(&rt, "conn-status-conn-1"));
        assert!(element(&rt, "connection-conn-1").focusable);
        assert!(!element(&rt, "conn-open-conn-1").focusable);
        for key in ["connWin.home.status.offline", "conn.connected"] {
            assert!(!texts(&rt).iter().any(|x| x == datazen_ui::i18n::t(key)));
        }
    }
}

#[test]
fn copy_marker_holds_before_deadline_and_retargets() {
    assert_eq!(HOME_COPY_FEEDBACK_MS, 2000);
    let mut rt = runtime(true, (1440.0, 816.0), fixtures());
    let mut settled = false;
    for _ in 0..16 {
        if !datazen_ui::app_poll(&mut rt.state, 0.0, &mut Tx::default()) {
            settled = true;
            break;
        }
    }
    assert!(settled, "unrelated app owners settle before the copy test");
    refresh(&mut rt);
    assert!(rt.state.connection.home_copied_id.is_none());
    assert!(rt.state.connection.home_copied_until.is_none());
    assert!(rt.wake_deadline().is_none());

    click(&mut rt, "home-mcp-copy-button");
    let until = rt.state.connection.home_copied_until.expect("deadline recorded");
    let wake = rt.wake_deadline().expect("real wake armed");
    assert!((wake - until).abs() <= 0.01, "wake pinned to the deadline");

    assert!(!home_copy_tick(&mut rt.state, until - 0.5));
    assert!(!datazen_ui::app_poll(
        &mut rt.state,
        until - 0.5,
        &mut Tx::default()
    ));
    refresh(&mut rt);
    assert_eq!(rt.state.connection.home_copied_until, Some(until));
    assert_eq!(rt.state.connection.home_copied_id.as_deref(), Some("__mcp__"));
    assert_eq!(
        element(&rt, "home-mcp-copy-button").label.as_deref(),
        Some(datazen_ui::i18n::t("connWin.home.aiIntegration.copied"))
    );

    rt.frame(1.0);
    click(&mut rt, "home-mcp-copy-button");
    let until2 = rt
        .state
        .connection.home_copied_until
        .expect("second deadline recorded");
    assert!(
        (until2 - until - 1.0).abs() <= 0.05,
        "deadline advances with the clock"
    );
    let wake2 = rt.wake_deadline().expect("second wake armed");
    assert!(
        wake2 <= until2 + 0.01,
        "a wake is pending no later than the latest deadline"
    );

    assert!(!home_copy_tick(&mut rt.state, until));
    assert!(!datazen_ui::app_poll(
        &mut rt.state,
        until,
        &mut Tx::default()
    ));
    refresh(&mut rt);
    assert_eq!(rt.state.connection.home_copied_until, Some(until2));
    assert_eq!(rt.state.connection.home_copied_id.as_deref(), Some("__mcp__"));
    assert_eq!(
        element(&rt, "home-mcp-copy-button").label.as_deref(),
        Some(datazen_ui::i18n::t("connWin.home.aiIntegration.copied"))
    );

    assert!(datazen_ui::app_poll(
        &mut rt.state,
        until2,
        &mut Tx::default()
    ));
    refresh(&mut rt);
    assert!(rt.state.connection.home_copied_until.is_none());
    assert!(rt.state.connection.home_copied_id.is_none());
    assert_eq!(
        element(&rt, "home-mcp-copy-button").label.as_deref(),
        Some(datazen_ui::i18n::t("connWin.home.aiIntegration.copy"))
    );
    assert!(!home_copy_tick(&mut rt.state, until2 + 1.0));
}

#[test]
fn redis_card_and_landing_root_are_present_without_a_live_driver_home() {
    let rt = runtime(true, (960.0, 640.0), fixtures());
    let root = element(&rt, "connection-list");
    for key in [
        "connections-home-hero",
        "home-conn-card-conn-3",
        "conn-open-conn-3",
    ] {
        assert!(element(&rt, key)
            .path
            .starts_with(&format!("{}/", root.path)));
    }
    assert!(has(&rt, "connections-home-hero"));
    assert!(has(&rt, "home-conn-card-conn-3"));
    assert!(has(&rt, "conn-open-conn-3"));
    assert!(texts(&rt).iter().any(|value| value == "Redis-Cache"));
    assert!(!has(&rt, "home-kv-connection-home"));
    assert!(!has(&rt, "native-kv-overview-page"));
}

#[test]
fn audit_rects_stay_inside_both_windows() {
    for (w, h) in [(960.0, 640.0), (1440.0, 816.0)] {
        let empty = runtime(true, (w, h), Vec::new());
        assert_rects_inside(&empty, w, h, "empty");

        let landing = runtime(true, (w, h), fixtures());
        assert_rects_inside(&landing, w, h, "landing");
    }
}

#[test]
fn light_home_filter_preserves_explicit_collapse_and_original_query() {
    let mut profiles: Vec<_> = (0..7)
        .map(|i| profile(&format!("p{i}"), &format!("Profile {i}"), "sqlite"))
        .collect();
    profiles[3].host = Some("OnlyHost.Example".to_owned());
    let mut rt = runtime(false, (1440.0, 1200.0), profiles);
    assert!(!has(&rt, "home-conn-card-p6"));
    click(&mut rt, "connections-show-all");
    assert!(has(&rt, "home-conn-card-p6"));
    click(&mut rt, "home-connections-filter");
    rt.paste(" onlyHOST ");
    rt.frame(0.0);
    assert!(has(&rt, "home-conn-card-p3"));
    assert!(!has(&rt, "home-conn-card-p1"));
    click(&mut rt, "connections-show-all");
    assert!(!has(&rt, "connections-show-all"));
    click(&mut rt, "home-connections-filter-clear");
    assert!(has(&rt, "home-conn-card-p5"));
    assert!(!has(&rt, "home-conn-card-p6"));
    click(&mut rt, "home-connections-filter");
    rt.paste(" NoSuChHost ");
    rt.frame(0.0);
    assert!(has(&rt, "home-connections-no-match"));
    let expected =
        datazen_ui::i18n::t("connWin.home.connections.noMatch").replace("{query}", "NoSuChHost");
    assert!(texts(&rt).contains(&expected));
    assert!(!has(&rt, "connections-show-all"));
}
