//! T067: the Rune port of `windows/connection/ConnectionNavigatorTree.tsx`.
//!
//! Every assertion observes the product through the runtime's own channels —
//! the element tree (keys, rects, focus, selected state), point picking by key,
//! and the accessibility tree — never through a helper the implementation
//! calls. Geometry is measured from element rects at both required window sizes
//! in both themes, so a self-reported "in bounds" flag cannot make a red green.

mod common;
use datazen_ui::test_support::*;

use datazen_ui::i18n::t;
use rune::rune_json::Value;
use rune::{ElementInfo, Key, KeyEvent, Mods};

/// Controlled connections: ids are addressable (`c00` …) and names/engines are
/// distinct so filtering by each of the three fields can be told apart.
fn connections(n: usize) -> Vec<ConnectionProfile> {
    (0..n)
        .map(|i| ConnectionProfile {
            id: format!("c{i:02}"),
            name: format!("Local {i:02}"),
            engine: if i % 2 == 0 { "SQLite" } else { "PostgreSQL" }.to_owned(),
            host: None,
        })
        .collect()
}

fn catalog() -> datazen_ui_api::Catalog {
    datazen_ui_api::Catalog {
        databases: vec![datazen_ui_api::DatabaseNode {
            name: "app".into(),
            schemas: vec![datazen_ui_api::SchemaNode {
                name: "public".into(),
                tables: vec!["users".into(), "orders".into()],
                views: Vec::new(),
            }],
        }],
    }
}

fn nav_rt(size: (f32, f32), dark: bool, n: usize) -> Runtime<AppState> {
    let mut rt = Runtime::new(
        AppState::default(),
        view,
        size,
        Env {
            system_dark: dark,
            scale: 1.0,
        },
    );
    rt.state.write_ui_setting(Setting::Theme { dark }).ok();
    rt.state.desktop_connections = Some(connections(n));
    rt.state.desktop_catalog = Some(catalog());
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<AppState>) {
    for _ in 0..4 {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
}

fn element(rt: &Runtime<AppState>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("missing element {key}"))
}

fn has(rt: &Runtime<AppState>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

/// Text drawn inside a keyed row, found through the runtime's element paths —
/// the row itself is a container and has no `text` of its own.
fn row_text(rt: &Runtime<AppState>, key: &str) -> Option<String> {
    let row = element(rt, key);
    let prefix = format!("{}/", row.path);
    rt.elements()
        .into_iter()
        .find(|e| {
            !e.exiting && (e.path.starts_with(&prefix) || e.path == row.path) && e.text.is_some()
        })
        .and_then(|e| e.text)
}

fn press_key(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no point for {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn find_json<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
    if node.get("key").and_then(Value::as_str) == Some(key) {
        return Some(node);
    }
    node.get("children")?
        .as_array()?
        .iter()
        .find_map(|c| find_json(c, key))
}

/// `(activeDescendant, the key it resolves to when that row is selected)`.
fn a11y_cursor(rt: &Runtime<AppState>) -> (Option<String>, Option<String>) {
    let json = rt.accessibility_json();
    let tree = find_json(&json, "navigator-connections").expect("the connections tree is in a11y");
    let active = tree
        .get("activeDescendant")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let selected = active
        .as_deref()
        .and_then(|key| find_json(&json, key))
        .and_then(|row| {
            let states = row
                .get("states")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>())
                .unwrap_or_default();
            states
                .contains(&"selected")
                .then(|| row.get("key").and_then(Value::as_str).unwrap().to_owned())
        });
    (active, selected)
}

// ---------------------------------------------------------------------------
// 1. Group collapse/expand and filter-driven auto-expand, with exact keys.
// ---------------------------------------------------------------------------

#[test]
fn group_headers_toggle_by_press_and_keyboard_and_filter_auto_expands() {
    let mut rt = nav_rt((1440.0, 816.0), true, 6);

    rt.state.record_recent_connection("c00");
    settle(&mut rt);
    let recent = element(&rt, "nav-group-recent");
    let all = element(&rt, "nav-group-all");
    assert_eq!(recent.expanded, Some(true), "Recent starts expanded");
    assert_eq!(all.expanded, Some(true), "All starts expanded");
    assert!(has(&rt, "nav-conn-c00"), "a connection row is mounted");

    // Press collapses All; its rows unmount while the header stays addressable.
    press_key(&mut rt, "nav-group-all");
    assert_eq!(
        element(&rt, "nav-group-all").expanded,
        Some(false),
        "press collapsed All"
    );
    assert!(!has(&rt, "nav-conn-c00"), "collapsed All hides its rows");
    assert!(has(&rt, "nav-conn-recent-c00") || has(&rt, "nav-group-recent-empty"));

    // Press again re-expands it.
    press_key(&mut rt, "nav-group-all");
    assert_eq!(
        element(&rt, "nav-group-all").expanded,
        Some(true),
        "press re-expanded All"
    );
    assert!(has(&rt, "nav-conn-c00"), "rows are back");

    // Right/Left on the focused header collapse and expand it.
    let (x, y) = rt.find("nav-group-recent").expect("recent header");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(element(&rt, "nav-group-recent").expanded, Some(false));
    rt.key(KeyEvent {
        key: Key::Right,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(
        element(&rt, "nav-group-recent").expanded,
        Some(true),
        "Right expanded Recent"
    );
    rt.key(KeyEvent {
        key: Key::Left,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(
        element(&rt, "nav-group-recent").expanded,
        Some(false),
        "Left collapsed Recent"
    );

    // Search flattens the groups, including explicitly collapsed groups.
    press_key(&mut rt, "nav-group-all");
    assert_eq!(element(&rt, "nav-group-all").expanded, Some(false));
    rt.state.navigator_filter = rune::TextEdit::new("Local 03".to_owned());
    settle(&mut rt);
    assert!(!has(&rt, "nav-group-recent"));
    assert!(!has(&rt, "nav-group-all"));
    assert!(
        has(&rt, "nav-conn-c03"),
        "the match is visible despite the earlier collapse"
    );
}

// ---------------------------------------------------------------------------
// 2. Connection row filtering (name / engine / id) and per-group empty states.
// ---------------------------------------------------------------------------

#[test]
fn filter_flattens_and_narrows_connection_rows() {
    let mut rt = nav_rt((1440.0, 816.0), true, 8);

    assert!(
        has(&rt, "navigator-filter-input"),
        "the keyed input survives the port"
    );
    assert!(
        has(&rt, "navigator-connection-search-input"),
        "React testid key added on the wrapper"
    );
    assert!(
        !has(&rt, "nav-group-recent"),
        "React omits a Recent section with no history"
    );

    // By name.
    rt.state.navigator_filter = rune::TextEdit::new("Local 05".to_owned());
    settle(&mut rt);
    assert!(has(&rt, "nav-conn-c05"), "name match stays");
    for i in [0, 1, 2, 3, 4, 6, 7] {
        assert!(
            !has(&rt, &format!("nav-conn-c{i:02}")),
            "non-match c{i:02} is filtered out"
        );
    }

    // By engine (case-insensitive substring of the engine label).
    rt.state.navigator_filter = rune::TextEdit::new("postgres".to_owned());
    settle(&mut rt);
    assert!(has(&rt, "nav-conn-c01"), "engine match stays");
    assert!(!has(&rt, "nav-conn-c00"), "SQLite row filtered out");

    // The locator searches profile text (name, engine and host), so raw IDs
    // are not a match unless the same text appears in one of those fields.
    rt.state.navigator_filter = rune::TextEdit::new("c07".to_owned());
    settle(&mut rt);
    assert!(!has(&rt, "nav-conn-c07"));

    // React's ranked search yields no rows for an unmatched query.
    rt.state.navigator_filter = rune::TextEdit::new("zzz-no-match".to_owned());
    settle(&mut rt);
    assert!(!has(&rt, "nav-group-all"));
    assert!(!has(&rt, "nav-conn-c00"));

    // Clearing the filter restores grouping and the full inventory.
    rt.state.navigator_filter = rune::TextEdit::new(String::new());
    settle(&mut rt);
    assert!(has(&rt, "nav-group-all"));
    assert!(has(&rt, "nav-conn-c00"));
}

// ---------------------------------------------------------------------------
// 3. Tree selection / keyboard / reveal after an external selection change.
// ---------------------------------------------------------------------------

#[test]
fn tree_selects_by_keyboard_and_reveals_an_externally_selected_row() {
    let mut rt = nav_rt((960.0, 640.0), true, 48);

    let tree = element(&rt, "navigator-connections");
    assert_eq!(tree.role, "tree", "the container exposes the tree role");
    assert!(
        element(&rt, "nav-group-all").focusable,
        "headers join the tree focus group"
    );
    assert!(
        element(&rt, "nav-conn-c00").focusable,
        "rows join the tree focus group"
    );
    assert_eq!(element(&rt, "nav-conn-c00").role, "treeitem");

    // Press a row: it is the Rune equivalent of selecting + opening it.
    let mut host = common::JobAdapter::new();
    host.catalog = Some(catalog());
    rt.state.desktop = Box::new(host);
    rt.poll = Some(datazen_ui::app_poll);
    press_key(&mut rt, "nav-conn-c00");
    assert_eq!(
        rt.state.recent_connection_ids.first().map(String::as_str),
        Some("c00"),
        "pressing a row records it as recent"
    );

    // The flat tree follows the expanded connection into its catalog before
    // traversing the next profile and allows keyboard selection there.
    let focused = |rt: &Runtime<AppState>| {
        rt.elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key)
    };
    let down = |rt: &mut Runtime<AppState>| {
        rt.key(KeyEvent {
            key: Key::Down,
            mods: Mods::default(),
        });
        settle(rt);
    };
    down(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("tree-db-app"));
    for _ in 0..12 {
        if focused(&rt).as_deref() == Some("nav-conn-c01") {
            break;
        }
        down(&mut rt);
    }
    assert_eq!(focused(&rt).as_deref(), Some("nav-conn-c01"));
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(
        rt.state.recent_connection_ids.first().map(String::as_str),
        Some("c01"),
        "Enter presses the focused row"
    );
    for _ in 0..12 {
        if focused(&rt).as_deref() == Some("nav-conn-c02") {
            break;
        }
        down(&mut rt);
    }
    assert_eq!(focused(&rt).as_deref(), Some("nav-conn-c02"));
    rt.key(KeyEvent {
        key: Key::Text(" ".into()),
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(
        rt.state.recent_connection_ids.first().map(String::as_str),
        Some("c02"),
        "Space presses the focused row"
    );
    // Home/End keep focus inside the group.
    rt.key(KeyEvent {
        key: Key::End,
        mods: Mods::default(),
    });
    settle(&mut rt);
    let at_end = rt
        .elements()
        .into_iter()
        .find(|e| e.focused)
        .map(|e| e.key.unwrap_or_default());
    assert!(at_end
        .as_deref()
        .is_some_and(|k| k.starts_with("nav-conn-") || k == "nav-group-all"));

    // External selection (the `model.select` equivalent) is observed through
    // the accessibility tree: active_descendant must name a mounted, selected
    // row. Clear the pointer first: rune deliberately suppresses reveal while
    // a pointer hovers a row, so the observation must be a pure state change.
    rt.pointer_leave();
    settle(&mut rt);
    rt.state.desktop_connection = Some("c40".into());
    settle(&mut rt);
    let (active, selected) = a11y_cursor(&rt);
    assert_eq!(
        active.as_deref(),
        Some("nav-conn-c40"),
        "active descendant follows selection"
    );
    assert_eq!(
        selected.as_deref(),
        Some("nav-conn-c40"),
        "active descendant is selected and mounted"
    );
    assert!(
        element(&rt, "nav-conn-c40").item_selected,
        "the selected row reports item_selected"
    );

    // ...and the selected row is revealed by scrolling, observed from the row's
    // own rect and by point picking (not from any product-side "scrolled" flag).
    let row = element(&rt, "nav-conn-c40");
    let tree = element(&rt, "navigator-connections");
    assert!(
        row.rect[1] >= tree.rect[1] - 1.0
            && row.rect[1] + row.rect[3] <= tree.rect[1] + tree.rect[3] + 1.0,
        "selected row is inside the tree viewport: row={:?} tree={:?}",
        row.rect,
        tree.rect
    );
    let (x, y) = rt
        .find("nav-conn-c40")
        .expect("the revealed row has a pickable point");
    let picked = rt
        .element_at(x, y)
        .expect("a pickable element at the revealed row's point");
    let prefix = format!("{}/", row.path);
    assert!(
        picked.key() == Some("nav-conn-c40") || picked.path().starts_with(&prefix),
        "the revealed row is what a click at its key position hits: {:?} / {:?}",
        picked.key(),
        picked.path()
    );
}

// ---------------------------------------------------------------------------
// 4. Click target resolution through DOM keys, never viewport coordinates.
// ---------------------------------------------------------------------------

#[test]
fn every_named_target_is_hittable_at_its_key_position() {
    let mut rt = nav_rt((1440.0, 816.0), true, 5);
    let mut host = common::JobAdapter::new();
    host.catalog = Some(catalog());
    rt.state.desktop = Box::new(host);
    rt.poll = Some(datazen_ui::app_poll);
    press_key(&mut rt, "nav-conn-c02"); // populate Recent so its row exists

    // Recent and All share a profile id. Check hit targets after the tree
    // finishes moving the new Recent section into place.
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let targets = [
        "navigator-connections-title",
        "navigator-new-connection",
        "navigator-filter-input",
        "nav-group-recent",
        "nav-group-all",
        "nav-conn-c02",
        "nav-conn-recent-c02",
        "object-tree",
        "tree-db-app",
        "tree-schema-app-public",
        "tree-table-users",
    ];
    for key in targets {
        let target = element(&rt, key);
        let (x, y) = rt
            .find(key)
            .unwrap_or_else(|| panic!("no pickable point for {key}"));
        let picked = rt
            .element_at(x, y)
            .unwrap_or_else(|| panic!("nothing pickable at {key}'s point"));
        let prefix = format!("{}/", target.path);
        assert!(
            picked.key() == Some(key) || picked.path().starts_with(&prefix),
            "clicking {key} at its own key point hits {:?} at {:?}, outside the keyed subtree",
            picked.key(),
            picked.path()
        );
    }

    // A resolved click performs the contract action, not merely a paint check.
    press_key(&mut rt, "nav-group-all");
    assert_eq!(
        element(&rt, "nav-group-all").expanded,
        Some(false),
        "key-resolved click collapses All"
    );
    press_key(&mut rt, "nav-conn-recent-c02");
    assert_eq!(
        rt.state.recent_connection_ids.first().map(String::as_str),
        Some("c02"),
        "key-resolved click on a Recent row selects it"
    );
}

// ---------------------------------------------------------------------------
// 5. Geometry at both required sizes in both themes, from element rects.
// ---------------------------------------------------------------------------

fn assert_no_horizontal_overflow(rt: &Runtime<AppState>, width: f32, where_: &str) {
    for e in rt.elements() {
        let [x, _, w, _] = e.rect;
        assert!(
            x >= -0.5 && x + w <= width + 0.5,
            "{where_}: {:?} rect {:?} hangs past the {width}pt window",
            e.key,
            e.rect
        );
    }
}

#[test]
fn navigator_fits_both_window_sizes_in_both_themes() {
    for (w, h) in [(960.0, 640.0), (1440.0, 816.0)] {
        for dark in [true, false] {
            let where_ = format!("{w}x{h} dark={dark}");
            let mut rt = nav_rt((w, h), dark, 14);
            let mut host = common::JobAdapter::new();
            host.catalog = Some(catalog());
            rt.state.desktop = Box::new(host);
            rt.poll = Some(datazen_ui::app_poll);
            press_key(&mut rt, "nav-conn-c03");

            for key in [
                "datazen-navigator",
                "navigator-title-row",
                "navigator-connections-title",
                "navigator-connection-search-input",
                "navigator-filter-input",
                "navigator-connections",
                "nav-group-recent",
                "nav-group-all",
                "object-tree",
            ] {
                let e = element(&rt, key);
                assert!(
                    e.rect[2] > 0.0 && e.rect[3] > 0.0,
                    "{where_}: {key} has no area: {:?}",
                    e.rect
                );
            }
            assert_no_horizontal_overflow(&rt, w, &where_);

            // Filtering keeps the same no-overflow invariant with all rows visible.
            rt.state.navigator_filter = rune::TextEdit::new("c1".to_owned());
            settle(&mut rt);
            assert_no_horizontal_overflow(&rt, w, &format!("{where_} filtered"));
        }
    }
}

#[test]
fn mounted_connection_menu_copies_only_displayed_name_without_adapter_access() {
    struct NoAdapterAccess;
    datazen_ui_api::default_desktop_ports!(NoAdapterAccess);

    impl datazen_ui_api::ports::ConnectionPort for NoAdapterAccess {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            panic!("Copy Name must never reread saved profiles")
        }
    }

    impl datazen_ui_api::ports::TablePort for NoAdapterAccess {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("Copy Name must not read any table")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("Copy Name must not write any table")
        }
    }

    impl DesktopAdapter for NoAdapterAccess {
        fn begin_job(&mut self, _: AdapterJob) -> bool {
            panic!("Copy Name must not launch any adapter job or open a session")
        }
    }

    let mut profiles = connections(2);
    let displayed_name = "同名  ü";
    for profile in &mut profiles {
        profile.name = displayed_name.into();
        profile.host = Some("not-the-mounted-name.invalid".into());
    }
    let create_runtime = || {
        // Mount only the inventory. Unlike nav_rt, do not seed the catalog:
        // a present desktop catalog is the signal for an open host session.
        let mut state = AppState::default();
        state.desktop_connections = Some(profiles.clone());
        let mut rt = Runtime::new(
            state,
            view,
            (1440.0, 900.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        settle(&mut rt);
        // Trap app calls only after initial inventory has already mounted.
        rt.state.desktop = Box::new(NoAdapterAccess);
        let clipboard = rune::clipboard::memory();
        rt.use_clipboard(&clipboard);
        (rt, clipboard)
    };

    let assert_disconnected = |rt: &Runtime<AppState>| {
        assert!(!rt.state.session_open());
        assert!(rt.state.desktop_connection.is_none());
        assert!(rt.state.connect_loading.is_none());
        assert_eq!(rt.state.active, Section::Connections);
    };
    let menu = "navigator-connection-context-menu";
    let item = "navigator-connection-context-item0";
    let open = |rt: &mut Runtime<AppState>| {
        let (x, y) = rt.find("nav-conn-c01").expect("the chosen real row");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.settle_all();
        settle(rt);
        assert!(has(rt, menu));
        assert!(has(rt, item));
    };
    let (mut rt, clipboard) = create_runtime();
    assert_disconnected(&rt);
    assert!(
        has(&rt, "nav-conn-c00"),
        "same-name decoy must also be mounted"
    );
    assert!(clipboard.text().is_none());
    open(&mut rt);
    press_key(&mut rt, item);
    assert_eq!(
        clipboard.text().as_deref().map(String::as_bytes),
        Some(displayed_name.as_bytes())
    );
    assert!(!has(&rt, menu));
    assert_disconnected(&rt);

    for edge in ["renamed", "removed", "ambiguous"] {
        let (mut rt, clipboard) = create_runtime();
        assert_disconnected(&rt);
        open(&mut rt);
        let (x, y) = rt.find(item).expect("old popup position");
        rt.pointer_down(x, y);
        settle(&mut rt);
        let profiles = rt.state.desktop_connections.as_mut().unwrap();
        match edge {
            "renamed" => profiles[1].name = "changed".into(),
            "removed" => {
                profiles.remove(1);
            }
            "ambiguous" => {
                let duplicate = profiles[1].clone();
                profiles.push(duplicate);
            }
            _ => unreachable!(),
        }
        settle(&mut rt);
        assert!(
            !has(&rt, menu),
            "the changed inventory retires the old menu: {edge}"
        );
        // Release a gesture captured by the old menu, not a fresh press on a
        // different control occupying the same coordinate.
        rt.pointer_up(x, y);
        settle(&mut rt);
        assert!(
            clipboard.text().is_none(),
            "stale selection copied a name: {edge}"
        );
        assert_disconnected(&rt);
    }
}

#[test]
fn mounted_connection_menu_new_query_only_opens_a_blank_draft_for_the_current_sql_session() {
    struct CatalogOnly;
    datazen_ui_api::default_desktop_ports!(CatalogOnly, except QueryPort);

    impl datazen_ui_api::ports::ConnectionPort for CatalogOnly {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            panic!("New Query must not reread profiles or credentials")
        }
    }

    impl datazen_ui_api::ports::QueryPort for CatalogOnly {
        fn native_editor_profile(
            &self,
            engine: &str,
        ) -> Option<datazen_ui_api::native_navigator_objects::EditorProfile<'_>> {
            use datazen_ui_api::native_navigator_objects::EditorProfile;
            let active_engine = &connections(2)[1].engine;
            (engine.eq_ignore_ascii_case(active_engine) || engine == "test-worksheet")
                .then_some(EditorProfile::Sql)
        }

        fn native_query_database_context(&self) -> Option<QueryDatabaseContext> {
            Some(QueryDatabaseContext {
                current: NativeQueryDatabase {
                    connection_id: "c01".into(),
                    database: "app".into(),
                },
                choices: vec!["app".into(), "selected".into()],
            })
        }
    }

    impl datazen_ui_api::ports::TablePort for CatalogOnly {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("New Query must not read rows")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("New Query must not write rows")
        }
    }

    impl DesktopAdapter for CatalogOnly {
        fn begin_job(&mut self, _: AdapterJob) -> bool {
            panic!("New Query must not connect or execute SQL")
        }
    }

    let workspace = || {
        let mut rt = nav_rt((1440.0, 900.0), false, 2);
        rt.state.desktop_connection = Some("c01".into());
        rt.state.navigator_value_search_session_generation = Some(17);
        rt.state.active = Section::Workspace;
        let draft = rt.state.open_query_tab("Original draft").unwrap();
        rt.state.query_database_targets.insert(
            draft,
            NativeQueryDatabase {
                connection_id: "c01".into(),
                database: "selected".into(),
            },
        );
        rt.state.sql = sql_editor::SqlEditor::from_doc("select 123;");
        settle(&mut rt);
        rt.state.desktop = Box::new(CatalogOnly);
        (rt, draft)
    };
    let open = |rt: &mut Runtime<AppState>, id: &str| {
        let (x, y) = rt
            .find(&format!("nav-conn-{id}"))
            .expect("real navigator row");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.settle_all();
        settle(rt);
        assert!(has(rt, "navigator-connection-context-menu"));
    };
    let item = "navigator-connection-context-item0";

    // Only the advertised capability decides whether a future provider gets
    // New Query. The profile alone still cannot grant a session.
    for (engine, title) in [
        ("test-worksheet", "common.newQuery"),
        ("test-unsupported", "common.copyName"),
    ] {
        let (mut rt, draft) = workspace();
        rt.state.desktop_connections.as_mut().unwrap()[1].engine = engine.into();
        rt.invalidate();
        settle(&mut rt);
        open(&mut rt, "c01");
        assert_eq!(row_text(&rt, item).as_deref(), Some(t(title)));
        assert_eq!(rt.state.tabs.selected().map(|tab| tab.id), Some(draft));
        assert_eq!(rt.state.sql.doc(), "select 123;");
    }

    let (mut rt, draft) = workspace();
    open(&mut rt, "c01");
    assert_eq!(row_text(&rt, item).as_deref(), Some(t("common.newQuery")));
    assert_eq!(
        rt.state.tabs.selected().map(|tab| tab.id),
        Some(draft),
        "secondary press itself must not open a tab"
    );
    press_key(&mut rt, item);
    let tab = rt.state.tabs.selected().expect("new real Query tab");
    assert_eq!(tab.kind, TabKind::Query);
    assert_ne!(tab.id, draft);
    assert_eq!(
        rt.state.query_database_targets.get(&tab.id),
        Some(&NativeQueryDatabase {
            connection_id: "c01".into(),
            database: "selected".into()
        })
    );
    assert_eq!(rt.state.sql.doc(), "");
    assert!(rt.state.select_tab(draft));
    assert_eq!(rt.state.sql.doc(), "select 123;");

    let (mut rt, draft) = workspace();
    open(&mut rt, "c00");
    assert_eq!(row_text(&rt, item).as_deref(), Some(t("common.copyName")));
    assert_eq!(rt.state.tabs.selected().map(|tab| tab.id), Some(draft));

    let (mut rt, draft) = workspace();
    open(&mut rt, "c01");
    let (x, y) = rt.find(item).expect("original Query action position");
    rt.pointer_down(x, y);
    rt.state.navigator_value_search_session_generation = Some(18); // same profile, replacement live session
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.tabs.selected().map(|tab| tab.id), Some(draft));
    assert_eq!(rt.state.sql.doc(), "select 123;");
}

#[test]
fn mounted_sqlite_disconnect_waits_for_exact_ack_and_preserves_reopened_owner() {
    use datazen_ui_api::native_sql_close::{Delivery, Outcome, Owner, Request};
    use std::{cell::RefCell, collections::VecDeque, rc::Rc};

    #[derive(Default)]
    struct PortState {
        owner: Option<Owner>,
        requests: Vec<Request>,
        replies: VecDeque<Delivery>,
    }
    struct Port(Rc<RefCell<PortState>>);
    datazen_ui_api::default_desktop_ports!(Port, except SqlWorkspacePort);

    impl datazen_ui_api::ports::ConnectionPort for Port {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(connections(2))
        }
    }

    impl datazen_ui_api::ports::SqlWorkspacePort for Port {
        fn supports_native_sql_close(&self) -> bool {
            true
        }

        fn native_sql_close_owner(&self) -> Option<Owner> {
            self.0.borrow().owner.clone()
        }

        fn begin_native_sql_close(&mut self, request: Request) -> Result<(), Outcome> {
            assert_eq!(self.0.borrow().owner.as_ref(), Some(&request.owner));
            self.0.borrow_mut().requests.push(request);
            Ok(())
        }

        fn poll_native_sql_close(&mut self) -> Option<Delivery> {
            self.0.borrow_mut().replies.pop_front()
        }
    }

    impl datazen_ui_api::ports::TablePort for Port {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("disconnect must not read table rows")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("disconnect must not write table rows")
        }
    }

    impl DesktopAdapter for Port {}

    let owner = Owner {
        connection_id: "c00".into(),
        session_generation: 17,
        host_token: "old-pool".into(),
    };
    let port = Rc::new(RefCell::new(PortState {
        owner: Some(owner.clone()),
        ..PortState::default()
    }));
    let mut rt = nav_rt((1440.0, 900.0), false, 2);
    rt.state.desktop = Box::new(Port(port.clone()));
    rt.state.active = Section::Workspace;
    rt.state.desktop_connection = Some(owner.connection_id.clone());
    rt.state.navigator_value_search_session_generation = Some(owner.session_generation);
    rt.state.open_query_tab("Draft").unwrap();
    rt.state.sql = sql_editor::SqlEditor::from_doc("select 'unsaved'");
    settle(&mut rt);
    assert!(!has(&rt, "navigator-actions"));
    assert!(!has(&rt, "navigator-disconnect"));
    let disconnect = |rt: &mut Runtime<AppState>| {
        let (x, y) = rt.find("nav-conn-c00").expect("mounted live connection");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(rt);
        press_key(rt, "navigator-disconnect");
    };
    disconnect(&mut rt);
    assert!(
        port.borrow().requests.is_empty(),
        "a dirty draft prevents dispatch"
    );
    assert_eq!(rt.state.sql.doc(), "select 'unsaved'");
    assert!(has(&rt, "disconnect-notice"));

    rt.state.sql = sql_editor::SqlEditor::from_doc("");
    settle(&mut rt);
    disconnect(&mut rt);
    assert_eq!(port.borrow().requests.len(), 1);
    let request = port.borrow().requests[0].clone();
    assert_eq!(request.owner, owner);
    assert!(rt.state.desktop_catalog.is_some());
    assert!(has(&rt, "sql-disconnect-pending"));
    port.borrow_mut().replies.push_back(Delivery {
        request: Request {
            request_id: request.request_id + 1,
            owner: owner.clone(),
        },
        outcome: Outcome::Closed,
    });
    datazen_ui::app_poll(&mut rt.state, 1.0, &mut rune::Tx::default());
    settle(&mut rt);
    assert!(
        rt.state.desktop_catalog.is_some(),
        "a foreign acknowledgement is ignored"
    );

    port.borrow_mut().owner = None;
    port.borrow_mut().replies.push_back(Delivery {
        request: request.clone(),
        outcome: Outcome::Closed,
    });
    datazen_ui::app_poll(&mut rt.state, 2.0, &mut rune::Tx::default());
    settle(&mut rt);
    assert!(rt.state.desktop_catalog.is_none());
    assert!(rt.state.desktop_connection.is_none());
    assert!(!has(&rt, "sql-disconnect-pending"));
    assert_eq!(
        rt.state.desktop_connections.as_ref().unwrap().len(),
        2,
        "saved profiles stay visible"
    );

    let successor = Owner {
        host_token: "new-pool".into(),
        session_generation: 18,
        ..owner
    };
    port.borrow_mut().owner = Some(successor.clone());
    rt.state.desktop_catalog = Some(catalog());
    rt.state.desktop_connection = Some(successor.connection_id.clone());
    rt.state.navigator_value_search_session_generation = Some(successor.session_generation);
    port.borrow_mut().replies.push_back(Delivery {
        request,
        outcome: Outcome::Closed,
    });
    datazen_ui::app_poll(&mut rt.state, 3.0, &mut rune::Tx::default());
    settle(&mut rt);
    assert_eq!(
        rt.state.desktop_connection.as_deref(),
        Some(successor.connection_id.as_str())
    );
    assert!(
        rt.state.desktop_catalog.is_some(),
        "late old receipt cannot close a reopened workspace"
    );

    // A new physical owner can supersede a pending close through an
    // independent host entry. Matching request ID alone cannot clear it.
    disconnect(&mut rt);
    let pending_successor = port.borrow().requests[1].clone();
    port.borrow_mut().owner = Some(Owner {
        host_token: "third-pool".into(),
        ..successor
    });
    port.borrow_mut().replies.push_back(Delivery {
        request: pending_successor,
        outcome: Outcome::Closed,
    });
    datazen_ui::app_poll(&mut rt.state, 4.0, &mut rune::Tx::default());
    settle(&mut rt);
    assert!(rt.state.desktop_catalog.is_some());
    assert!(!has(&rt, "sql-disconnect-pending"));
}

#[test]
fn navigator_structure_secondary_rejects_ambiguous_catalog_and_replaced_pool() {
    use datazen_ui_api::native_sql_close::Owner;
    use std::{cell::RefCell, rc::Rc};

    struct Port(Rc<RefCell<Owner>>);
    datazen_ui_api::default_desktop_ports!(Port, except QueryPort, SqlWorkspacePort);

    impl datazen_ui_api::ports::ConnectionPort for Port {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(connections(2))
        }
    }

    impl datazen_ui_api::ports::QueryPort for Port {
        fn native_editor_profile(
            &self,
            engine: &str,
        ) -> Option<datazen_ui_api::native_navigator_objects::EditorProfile<'_>> {
            use datazen_ui_api::native_navigator_objects::{EditorProfile, FileCatalog};
            engine
                .eq_ignore_ascii_case(&connections(1)[0].engine)
                .then_some(EditorProfile::File(FileCatalog {
                    engine: "test-file",
                    name: "primary",
                }))
        }
    }

    impl datazen_ui_api::ports::SqlWorkspacePort for Port {
        fn native_sql_close_owner(&self) -> Option<Owner> {
            Some(self.0.borrow().clone())
        }
    }

    impl datazen_ui_api::ports::TablePort for Port {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("bare read")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("write")
        }
    }

    impl DesktopAdapter for Port {
        fn begin_job(&mut self, _: AdapterJob) -> bool {
            panic!("stale menu dispatched a job")
        }
    }

    let mut rt = nav_rt((1440.0, 900.0), false, 2);
    let owner = Rc::new(RefCell::new(Owner {
        connection_id: "c00".into(),
        session_generation: 17,
        host_token: "original-pool".into(),
    }));
    rt.state.desktop = Box::new(Port(owner.clone()));
    rt.state.active = Section::Workspace;
    rt.state.desktop_connection = Some("c00".into());
    rt.state.navigator_value_search_session_generation = Some(17);
    let mut catalog = catalog();
    catalog.databases[0].schemas[0].name = "app".into();
    rt.state.desktop_catalog = Some(catalog.clone());
    settle(&mut rt);

    let secondary = |rt: &mut Runtime<AppState>| {
        let (x, y) = rt.find("tree-table-users").expect("mounted relation leaf");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(rt);
    };
    let key = "navigator-table-structure-item1";
    secondary(&mut rt);
    assert!(has(&rt, key));
    assert!(rt.state.tabs.selected().is_none());
    let (x, y) = rt.find(key).expect("visible Open Structure");
    rt.pointer_down(x, y);
    owner.borrow_mut().host_token = "different-pool-same-generation".into();
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(!has(&rt, key));
    assert!(rt.state.tabs.selected().is_none());

    catalog.databases[0].schemas[0].views.push("users".into());
    rt.state.desktop_catalog = Some(catalog);
    settle(&mut rt);
    secondary(&mut rt);
    assert!(!has(&rt, key));
    assert!(rt.state.tabs.selected().is_none());
}
