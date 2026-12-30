//! T470 independent audit: `NavigatorTreeRow` vs React + its ARIA test.
//!
//! Probes branches the coder's suite does not: Space activation, the KV-db
//! click, object/namespace activation, the connection chevron's event
//! isolation, the db-open ARIA label, and rect-based indent at both windows in
//! both palettes. Observations come from the runtime tree and host events.

use datazen_ui::views::navigator::{
    build_flat_rows::inputs::{DatabaseObject, TableInfo},
    types::NavigatorRow,
};
use std::rc::Rc;

use rune::{col, Cx, El, Env, Key, KeyEvent, Mods, Runtime};

use datazen_ui::i18n::t;
use datazen_ui::views::navigator::navigator_tree_row::{
    navigator_tree_row, RowAction, TreeRowHostPort,
};

#[derive(Clone)]
struct Probe {
    events: Vec<RowAction>,
    row: NavigatorRow,
    dark: bool,
}

fn row_view(s: &Probe, _cx: &mut Cx<Probe>) -> El {
    let host = TreeRowHostPort {
        kv_count: Some(3),
        drop_marker: Default::default(),
        on_action: Some(Rc::new(move |st: &mut Probe, action| {
            st.events.push(action)
        })),
    };
    col()
        .w_full()
        .h_full()
        .child(navigator_tree_row(&s.row, s.dark, &host))
}

fn runtime(kind: NavigatorRow, dark: bool, size: (f32, f32)) -> Runtime<Probe> {
    let row = kind;
    let mut rt = Runtime::new(
        Probe {
            events: Vec::new(),
            row,
            dark,
        },
        row_view,
        size,
        Env {
            system_dark: dark,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt
}

fn click(rt: &mut Runtime<Probe>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

fn right_click(rt: &mut Runtime<Probe>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.0);
}

fn element<S>(rt: &Runtime<S>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("{key} is laid out"))
}

/// React's section header handles Enter **or** Space (`e.key === 'Enter' ||
/// e.key === ' '`), toggling its group once per key. The port must not require
/// a pointer press and must not double-fire either key.
#[test]
fn section_toggles_on_space_and_enter_exactly_once() {
    let mut rt = runtime(
        NavigatorRow::Section {
            depth_pair: (2, 2),
            section: "pinned",
            display_name: "Pinned".into(),
            count: 1,
            expanded: true,
        },
        true,
        (1440.0, 816.0),
    );
    // Focus through the keyboard only: no pointer press that could itself
    // emit ToggleGroup and mask a missing key handler.
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert!(
        element(&rt, "nav-tree-section-pinned").focused,
        "Tab focuses the section"
    );
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert_eq!(
        rt.state.events,
        [RowAction::ToggleGroup("__pinned__".to_owned())],
        "Enter must toggle the section exactly once"
    );
    rt.state.events.clear();
    rt.key(KeyEvent {
        key: Key::Text(" ".to_owned()),
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert_eq!(
        rt.state.events,
        [RowAction::ToggleGroup("__pinned__".to_owned())],
        "Space must toggle the section exactly once (React onKeyDown ' ')"
    );
}

/// React `kv-db` rows call `onSelectKvDb(connectionId, dbName)` on click (or
/// the select-connection/table fallback). `RowAction::SelectKvDb` exists but a
/// click must actually emit it.
#[test]
fn kv_db_click_selects_the_kv_database() {
    let mut rt = runtime(
        NavigatorRow::KvDb {
            depth_pair: (2, 2),
            connection_id: "c2".into(),
            db_session_id: "s2".into(),
            db_name: "db0".into(),
            is_selected: false,
            db_counts_command: None,
        },
        true,
        (1440.0, 816.0),
    );
    click(&mut rt, "nav-tree-kv-db0");
    assert!(
        rt.state.events.iter().any(
            |a| matches!(a, RowAction::SelectKvDb { connection_id, db_name }
            if connection_id == "c2" && db_name == "db0")
        ),
        "clicking a kv-db must select it; events {:?}",
        rt.state.events
    );
}

/// The open-database pip announces the short ARIA label
/// (`schemaTree.databaseOpenAria`) in React, not the long tooltip title
/// (`schemaTree.databaseOpen`). A screen reader must hear the same text.
#[test]
fn db_open_pip_announces_the_aria_label() {
    let rt = runtime(
        NavigatorRow::Db {
            depth_pair: (2, 2),
            connection_id: "c1".into(),
            db_session_id: "s1".into(),
            db_name: "db1".into(),
            expanded: true,
            loading: false,
            is_open: true,
        },
        true,
        (1440.0, 816.0),
    );
    let pip = element(&rt, "data-db-open");
    assert_eq!(
        pip.label.as_deref(),
        Some(t("schemaTree.databaseOpenAria")),
        "open db pip must announce the ARIA label, not the tooltip title"
    );
}

/// The host owns secondary menus. The row itself emits selection only on a
/// primary press, so opening a menu cannot also open the object.
#[test]
fn object_selection_requires_primary_press() {
    let mut rt = runtime(
        NavigatorRow::Object {
            depth_pair: (2, 2),
            obj: DatabaseObject {
                name: "fn_calc".into(),
                schema: None,
                ..Default::default()
            },
            cat_id: "routines",
            schema_name: None,
            connection_id: "c1".into(),
            db_name: "db1".into(),
        },
        true,
        (1440.0, 816.0),
    );
    right_click(&mut rt, "nav-tree-object-fn_calc");
    assert!(
        rt.state.events.is_empty(),
        "secondary press leaves the object closed"
    );
    click(&mut rt, "nav-tree-object-fn_calc");
    assert_eq!(rt.state.events, [RowAction::SelectObject]);
}

/// Secondary press never selects the table represented by a namespace leaf.
#[test]
fn namespace_leaf_selection_requires_primary_press() {
    let mut rt = runtime(
        NavigatorRow::NamespaceNode {
            depth_pair: (2, 2),
            name: "tbl".into(),
            expanded: false,
            is_leaf: true,
            key: "db1::tbl".into(),
            connection_id: "c3".into(),
            db_session_id: "s3".into(),
            leaf_kind: None,
            segments: vec![],
        },
        true,
        (1440.0, 816.0),
    );
    right_click(&mut rt, "nav-tree-namespace-leaf-tbl");
    assert!(
        rt.state.events.is_empty(),
        "secondary press leaves the table closed"
    );
    click(&mut rt, "nav-tree-namespace-leaf-tbl");
    assert_eq!(
        rt.state.events,
        [RowAction::SelectTable {
            name: "tbl".into(),
            schema: None,
            database: "db1".into(),
        }],
    );
}

/// React stops propagation on the connection chevron button, so pressing it
/// toggles the connection without also selecting it. Both intents reaching the
/// host from one click would be a double action.
#[test]
fn chevron_press_does_not_also_select_the_connection() {
    let mut rt = runtime(
        NavigatorRow::Connection {
            depth_pair: (2, 2),
            id: "c1".into(),
            name: "Orders".into(),
            engine: "pg".into(),
            section_group: "team-a".into(),
            is_selected: false,
            status: "connected".into(),
            expanded: true,
            match_payload: None,
        },
        true,
        (1440.0, 816.0),
    );
    click(&mut rt, "nav-conn-toggle-team-a-c1");
    assert_eq!(
        rt.state.events,
        [RowAction::ToggleConnection {
            connection_id: "c1".into(),
            section_group: "team-a".into(),
        }],
        "the chevron toggles its source row exactly once",
    );
}

/// Rect-based geometry: `paddingLeft` insets the row's children, so the laid
/// out label's rect must move 16pt per depth while the row height stays 28pt,
/// at both windows in both palettes. These read rects, not the indent helper.
#[test]
fn rect_indent_and_height_hold_at_both_sizes_and_palettes() {
    let row_at = |depth| NavigatorRow::Table {
        depth_pair: (depth, depth),
        item: TableInfo {
            name: "users".into(),
            schema: Some("public".into()),
            table_type: Default::default(),
        },
        cat_id: "tables",
        is_selected: false,
        connection_id: "c1".into(),
        db_session_id: "s1".into(),
        db_name: "db1".into(),
    };
    for dark in [true, false] {
        for size in [(960.0, 640.0), (1440.0, 816.0)] {
            let mut prev_x: Option<f32> = None;
            for depth in [0usize, 1, 2, 3] {
                let row = row_at(depth);
                let mut rt = Runtime::new(
                    Probe {
                        events: Vec::new(),
                        row,
                        dark,
                    },
                    row_view,
                    size,
                    Env {
                        system_dark: dark,
                        scale: 1.0,
                    },
                );
                rt.frame(0.0);
                let row_rect = element(&rt, "nav-tree-table-users").rect;
                assert!(
                    (row_rect[3] - 28.0).abs() < 0.5,
                    "row height 28pt at {size:?} dark={dark}: {row_rect:?}"
                );
                assert!(
                    row_rect[0] + row_rect[2] <= size.0 + 0.5,
                    "row stays inside the window at {size:?}: {row_rect:?}"
                );
                let label_x = rt
                    .elements()
                    .into_iter()
                    .find(|e| !e.exiting && e.text.as_deref() == Some("users"))
                    .unwrap_or_else(|| panic!("users label laid out at depth {depth}"))
                    .rect[0];
                if let Some(previous) = prev_x {
                    assert!(
                        (label_x - previous - 16.0).abs() < 0.5,
                        "depth {depth} label must shift 16pt from the previous depth at {size:?} dark={dark}: {previous} -> {label_x}"
                    );
                }
                prev_x = Some(label_x);
            }
        }
    }
}
