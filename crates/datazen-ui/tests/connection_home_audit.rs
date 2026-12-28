//! T144 independent audit: `ConnectionWorkspaceHome` port.
//!
//! Observes the rendered tree through `Runtime` (keys, text, rects) and real
//! pointer events. Covers branches the coder's suite does not: React testid
//! markers and their press targets, metadata filtering, pinned status-pill and chip
//! text, the copy marker before/at its deadline, and second-copy retargeting.

#[path = "common/connection_home.rs"]
mod home;

use datazen_ui::views::{ConnectionHomeSlotVm, HOME_COPY_FEEDBACK_MS};
use home::*;
use rune::Tx;

/// The inert React markers identify the enclosing Rune press targets.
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
        assert!(!element(&rt, marker).focusable);
        assert!(element(&rt, marker)
            .path
            .starts_with(&element(&rt, target).path));
        click(&mut rt, target);
        assert_eq!(
            rt.state.recent_connection_ids.first().map(String::as_str),
            Some(id)
        );
        assert!(rt.state.connection_is_open(id));
    }
}

/// React searches user-facing metadata, including the engine label and host.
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

/// Status pill and engine chip carry the exact pinned translations per state.
#[test]
fn status_pill_and_engine_chip_pin_exact_text() {
    let mut rt = runtime(true, (1440.0, 816.0), fixtures());
    let rendered = texts(&rt);
    assert!(
        rendered
            .iter()
            .any(|x| x == datazen_ui::i18n::t("connWin.home.status.offline")),
        "offline pill label is exact"
    );
    assert!(
        rendered.iter().any(|x| x == "PostgreSQL"),
        "engine chip shows the engine label"
    );

    // An open connection switches the pill text to `conn.connected`.
    rt.state.desktop_connection = Some("conn-1".to_owned());
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    assert!(has(&rt, "conn-status-conn-1"), "pill stays keyed when open");
    assert!(
        texts(&rt)
            .iter()
            .any(|x| x == datazen_ui::i18n::t("conn.connected")),
        "open pill uses the connected translation"
    );
}

/// The copy marker is request-bound: it holds before the deadline, a second
/// copy retargets it, and `app_poll` only clears at the recorded deadline.
#[test]
fn copy_marker_holds_before_deadline_and_retargets() {
    assert_eq!(HOME_COPY_FEEDBACK_MS, 2000);
    let mut rt = runtime(true, (1440.0, 816.0), fixtures());

    click(&mut rt, "home-mcp-copy-button");
    let until = rt.state.home_copied_until.expect("deadline recorded");
    let wake = rt.wake_deadline().expect("real wake armed");
    assert!((wake - until).abs() <= 0.01, "wake pinned to the deadline");

    // A poll before the deadline leaves the marker and its label intact.
    assert!(!datazen_ui::app_poll(
        &mut rt.state,
        until - 0.5,
        &mut Tx::default()
    ));
    refresh(&mut rt);
    assert_eq!(rt.state.home_copied_id.as_deref(), Some("__mcp__"));
    assert_eq!(
        element(&rt, "home-mcp-copy-button").label.as_deref(),
        Some(datazen_ui::i18n::t("connWin.home.aiIntegration.copied"))
    );

    // A second copy 1s later moves the recorded deadline and the wake by 1s.
    rt.frame(1.0);
    click(&mut rt, "home-mcp-copy-button");
    let until2 = rt
        .state
        .home_copied_until
        .expect("second deadline recorded");
    // click() steps a 1/60s frame after the press, so allow that slack.
    assert!(
        (until2 - until - 1.0).abs() <= 0.05,
        "deadline advances with the clock"
    );
    let wake2 = rt.wake_deadline().expect("second wake armed");
    assert!(
        wake2 <= until2 + 0.01,
        "a wake is pending no later than the latest deadline"
    );

    // Polling at the earlier (superseded) deadline must NOT clear the marker.
    assert!(!datazen_ui::app_poll(
        &mut rt.state,
        until,
        &mut Tx::default()
    ));
    assert_eq!(rt.state.home_copied_id.as_deref(), Some("__mcp__"));

    assert!(datazen_ui::app_poll(
        &mut rt.state,
        until2,
        &mut Tx::default()
    ));
    refresh(&mut rt);
    assert!(rt.state.home_copied_until.is_none());
    assert!(rt.state.home_copied_id.is_none());
}

/// React state 3b's takeover carries the slot props; the root test id survives
/// while the host banner is removed wholesale, then restored on removal.
#[test]
fn kv_slot_props_and_root_testid_survive_takeover() {
    let mut rt = runtime(true, (960.0, 640.0), fixtures());
    assert!(!has(&rt, "home-kv-connection-home"));
    rt.state.home_slot = Some(ConnectionHomeSlotVm {
        connection_id: "cfg-1".to_owned(),
        db_session_id: "conn-1".to_owned(),
        connection_name: "Redis local".to_owned(),
        database_type: "redis".to_owned(),
        initial_database: "db3".to_owned(),
    });
    refresh(&mut rt);
    assert!(
        has(&rt, "connection-workspace-home"),
        "root test id survives"
    );
    assert_eq!(
        element(&rt, "home-kv-connection-home").label.as_deref(),
        Some("kv-connection-home")
    );
    let rendered = texts(&rt);
    for value in ["cfg-1", "conn-1", "Redis local", "Redis", "db3"] {
        assert!(
            rendered.iter().any(|x| x == value),
            "slot prop {value:?} is shown"
        );
    }
    assert!(!has(&rt, "connections-home-hero"));
}

/// Rect-based containment, independent of the view's own reported values,
/// for all three home states at both required windows in dark mode.
#[test]
fn audit_rects_stay_inside_both_windows() {
    for (w, h) in [(960.0, 640.0), (1440.0, 816.0)] {
        let empty = runtime(true, (w, h), Vec::new());
        assert_rects_inside(&empty, w, h, "empty");

        let landing = runtime(true, (w, h), fixtures());
        assert_rects_inside(&landing, w, h, "landing");

        let mut kv = runtime(true, (w, h), fixtures());
        kv.state.home_slot = Some(ConnectionHomeSlotVm {
            connection_id: "cfg-1".to_owned(),
            db_session_id: "conn-1".to_owned(),
            connection_name: "Redis local".to_owned(),
            database_type: "redis".to_owned(),
            initial_database: "db3".to_owned(),
        });
        refresh(&mut kv);
        assert_rects_inside(&kv, w, h, "kv");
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
