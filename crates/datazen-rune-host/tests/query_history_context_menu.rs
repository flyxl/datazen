//! The real, connection-scoped file history on a disposable SQLite session, through the mounted UI.
use datazen_rune_host::{FileConnectionRepository, LiveAdapter};
use datazen_ui::{app_key, app_poll, start_shared_app_state, view, AppState};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::json;
use std::{
    fs,
    sync::Arc,
    time::{Duration, Instant},
};

fn frame(rt: &mut Runtime<AppState>) {
    rt.frame(1.0 / 60.0);
}
fn wait(rt: &mut Runtime<AppState>, key: &str) -> (f32, f32) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        frame(rt);
        if let Some(point) = rt.find(key) {
            return point;
        }
        assert!(Instant::now() < deadline, "missing mounted {key}");
        std::thread::sleep(Duration::from_millis(8));
    }
}
fn press(rt: &mut Runtime<AppState>, key: &str, secondary: bool) {
    let (x, y) = wait(rt, key);
    if secondary {
        rt.secondary_down(x, y);
        frame(rt);
        rt.secondary_up(x, y);
    } else {
        rt.pointer_down(x, y);
        frame(rt);
        rt.pointer_up(x, y);
    }
    frame(rt);
    rt.settle_all();
    frame(rt);
}

#[test]
fn history_right_click_copies_or_applies_only_the_saved_entry_without_executing_it() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    // SQLite opens a zero-byte file as a valid empty database.
    let db = dir.join("isolated.sqlite");
    fs::write(&db, b"").unwrap();
    let profiles = dir.join("connections.json");
    fs::write(
        &profiles,
        json!({"connections":[{"id":"ctx-sqlite","name":"Context fixture",
        "databaseType":"sqlite","database":db,"connectionTimeout":30,"maxPoolSize":4}]})
        .to_string(),
    )
    .unwrap();
    let history = dir.join("query-history.json");
    let make = |id, sql| {
        json!({"id":id,"connectionId":"ctx-sqlite","database":"main",
        "sql":sql,"executedAt":"2026-01-01T00:00:00Z","executionTimeMs":1,"success":true})
    };
    let chosen = "SELECT 'source two' AS chosen";
    let other = "SELECT 'source one' AS decoy";
    let before = serde_json::to_vec(&json!([make("one", other), make("two", chosen)])).unwrap();
    fs::write(&history, &before).unwrap();
    let repo = FileConnectionRepository::open(&profiles).unwrap();
    let adapter = LiveAdapter::with_data_dir(Arc::new(repo), dir);
    let mut rt = Runtime::new(
        start_shared_app_state(Some(Box::new(adapter))),
        view,
        (1440.0, 900.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.on_key = Some(app_key);
    rt.poll = Some(app_poll);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    press(&mut rt, "home-conn-connect-ctx-sqlite", false);
    press(&mut rt, "home-quick-new-query", false);
    press(&mut rt, "sql-editor-scroll", false);
    rt.key(KeyEvent {
        key: Key::Text("SELECT 'scratch'".into()),
        mods: Mods::default(),
    });
    frame(&mut rt);
    let tab = rt.state.tabs.selected().unwrap().id;
    let tab_count = rt.state.tabs.tabs().len();
    assert_eq!(rt.state.sql.doc(), "SELECT 'scratch'");
    let before_db = fs::read(&db).unwrap();
    press(&mut rt, "query-library-history-toggle", false);
    // Resolve the actual identities through the rendered labels, not a guessed store ordering.
    wait(&mut rt, "query-history-entry-1");
    let card = |r: &Runtime<AppState>, sql: &str| {
        r.elements()
            .into_iter()
            .find(|e| {
                !e.exiting
                    && e.label.as_deref() == Some(sql)
                    && e.key
                        .as_deref()
                        .is_some_and(|k| k.starts_with("query-history-entry-"))
            })
            .and_then(|e| e.key)
            .expect("actual entry")
    };
    let chosen_card = card(&rt, chosen);
    let decoy = card(&rt, other);
    assert_ne!(chosen_card, decoy);
    press(&mut rt, &chosen_card, true);
    press(&mut rt, "history-context-menu-item1", false); // Copy SQL through in-memory Rune clipboard
    assert_eq!(
        clipboard.text().as_deref().map(String::as_str),
        Some(chosen)
    );
    assert_eq!(rt.state.sql.doc(), "SELECT 'scratch'");
    press(&mut rt, &chosen_card, true);
    press(&mut rt, "history-context-menu-item0", false); // Apply to current draft only
    assert_eq!(rt.state.sql.doc(), chosen);
    assert_eq!(rt.state.tabs.selected().unwrap().id, tab);
    assert_eq!(rt.state.tabs.tabs().len(), tab_count);
    assert!(rt.state.results.grid.is_none());
    assert!(rt.find("query-result-tabs").is_none());
    // Primary click applies to the owned draft and participates in its undo stack.
    press(&mut rt, &decoy, false);
    assert_eq!(rt.state.sql.doc(), other);
    assert_eq!(rt.state.tabs.selected().unwrap().id, tab);
    assert_eq!(rt.state.tabs.tabs().len(), tab_count);
    rt.key(KeyEvent {
        key: Key::Command('z'),
        mods: Mods {
            cmd: true,
            ctrl: !cfg!(target_os = "macos"),
            logo: cfg!(target_os = "macos"),
            ..Mods::default()
        },
    });
    frame(&mut rt);
    assert_eq!(rt.state.sql.doc(), chosen);
    // A separate query is explicit. Applying history there leaves the first draft alone.
    press(&mut rt, "conn-toolbar-new-query", false);
    assert_ne!(rt.state.tabs.selected().unwrap().id, tab);
    assert_eq!(rt.state.tabs.tabs().len(), tab_count + 1);
    if rt.find("query-history-entry-1").is_none() {
        press(&mut rt, "query-library-history-toggle", false);
    }
    wait(&mut rt, "query-history-entry-1");
    let other_card = card(&rt, other);
    press(&mut rt, &other_card, false);
    assert_eq!(rt.state.sql.doc(), other);
    assert!(rt.state.results.grid.is_none());
    assert!(rt.find("query-result-tabs").is_none());
    assert_eq!(fs::read(&history).unwrap(), before);
    assert_eq!(fs::read(&db).unwrap(), before_db);
}
