//! Actual home history tests replacing the unmounted five-row React prop
//! fixture. The real connected preview is bounded and read-only; real
//! Copy/Open/keyboard actions belong to the scoped global history modal.

#[path = "recent_queries/mounted.rs"]
mod mounted;

use datazen_ui::i18n::t;
use mounted::*;
use rune::{Key, KeyEvent, Mods};

#[test]
fn unsupported_landing_keeps_the_pinned_empty_card_and_inert_history_link() {
    for dark in [false, true] {
        let (mut rt, probe) = runtime(false, false, dark, (1440.0, 900.0));
        for key in [
            "connections-recent-queries",
            "home-recent-queries-section",
            "connections-recent-title",
            "connections-recent-card",
            "connections-recent-empty",
            "connections-recent-view-all",
            "view-all-history-button",
        ] {
            assert!(
                rt.find(key).is_some() || element(&rt, key).key.is_some(),
                "{key}"
            );
        }
        assert_eq!(
            element(&rt, "home-recent-empty-i18n").text.as_deref(),
            Some(t("connWin.home.noRecentQueries"))
        );
        assert!(!element(&rt, "connections-recent-view-all").focusable);
        click(&mut rt, "connections-recent-view-all");
        assert!(rt.find("global-query-history").is_none());
        assert!(probe.borrow().requests.is_empty());
        assert_no_query(&rt);
    }
}

#[test]
fn supported_landing_opens_actual_global_history_without_claiming_an_empty_page() {
    let (mut rt, probe) = runtime(false, true, false, (1440.0, 900.0));
    assert!(rt.find("connections-recent-queries").is_some());
    assert!(element(&rt, "connections-recent-view-all").focusable);
    assert!(rt.find("connections-recent-empty").is_none());
    assert!(
        probe.borrow().requests.is_empty(),
        "header paint must not query history"
    );
    click(&mut rt, "connections-recent-view-all");
    assert!(rt.find("global-query-history").is_some());
    let epoch = {
        let p = probe.borrow();
        assert_eq!(p.requests.len(), 1);
        assert_eq!(p.requests[0].1.connection_id, None);
        p.requests[0].0
    };
    deliver(&mut rt, &probe, epoch, Ok(page("local", &["saved"])));
    assert_eq!(
        element(&rt, "history-entry-card-saved-sql").text.as_deref(),
        Some("SELECT 'saved';")
    );
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert!(rt.find("global-query-history").is_none());
    assert!(rt.find("connections-recent-view-all").is_some());
    assert_no_query(&rt);
}

#[test]
fn connected_history_uses_only_the_first_three_authoritative_read_only_previews() {
    let (mut rt, probe) = runtime(true, true, false, (1440.0, 900.0));
    let epoch = {
        let p = probe.borrow();
        assert_eq!(p.requests.len(), 1);
        assert_eq!(p.requests[0].1.connection_id.as_deref(), Some("local"));
        p.requests[0].0
    };
    assert!(
        rt.find("home-recent-preview-rows").is_none(),
        "pending is not a synthetic list"
    );
    let mut rows = page("local", &["one", "two", "three", "four", "five"]);
    let sql = format!("  SELECT '{}';", "长".repeat(250));
    rows.entries[2].record.sql = sql.clone();
    deliver(&mut rt, &probe, epoch, Ok(rows));
    for (i, label) in [(0, "SELECT 'one';"), (1, "SELECT 'two';")] {
        assert_eq!(
            element(&rt, &format!("home-recent-preview-sql-{i}"))
                .text
                .as_deref(),
            Some(label)
        );
    }
    let bounded = element(&rt, "home-recent-preview-sql-2").text.unwrap();
    assert_eq!(bounded.chars().count(), 181);
    assert!(bounded.ends_with('…'));
    assert!(rt.find("home-recent-preview-row-3").is_none());
    assert!(!element(&rt, "home-recent-preview-row-0").focusable);
    assert!(rt.find("home-query-rerun-one").is_none());
    assert!(rt.find("home-query-copy-one").is_none());
    click(&mut rt, "connections-recent-view-all");
    assert!(rt.find("global-query-history").is_some());
    assert_eq!(probe.borrow().requests.len(), 2);
    assert_eq!(
        probe.borrow().requests[1].1.connection_id.as_deref(),
        Some("local"),
        "the connected header uses the same saved owner"
    );
    assert_no_query(&rt);
}

#[test]
fn actual_home_header_and_empty_card_fit_both_windows_and_themes() {
    for dark in [false, true] {
        for size in [(960.0, 640.0), (1440.0, 816.0)] {
            let (rt, _) = runtime(false, false, dark, size);
            // The surrounding page scrolls vertically. Preserve horizontal
            // containment and the actual section/empty-state keys.
            for key in [
                "connections-recent-queries",
                "connections-recent-card",
                "connections-recent-empty",
                "connections-recent-view-all",
            ] {
                let r = element(&rt, key).rect;
                assert!(r[0] >= -0.5 && r[0] + r[2] <= size.0 + 0.5, "{key} {r:?}");
            }
        }
    }
}
