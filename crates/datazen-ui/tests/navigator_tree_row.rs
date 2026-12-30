//! T470: `NavigatorTreeRow` port — 13 variants, ARIA equivalence, actions and
//! two-window/two-palette geometry. Observations come from the runtime tree and
//! from host-recorded actions.

use datazen_ui::views::navigator::{
    build_flat_rows::inputs::{DatabaseObject, TableInfo},
    types::NavigatorRow,
};
use std::rc::Rc;

use rune::{col, Cx, El, Env, Key, KeyEvent, Mods, Runtime};

use datazen_ui::views::navigator::navigator_tree_row::{
    aria_expanded, aria_level_of, indent_of, is_decoration, is_navigator_branch,
    navigator_tree_row, searched, section_group_key, RowAction, TreeRowHostPort, PINNED_GROUP_KEY,
    RECENT_GROUP_KEY, TREE_TOP_LEVEL,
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

#[test]
fn aria_contract_covers_all_thirteen_variants() {
    let variants: Vec<NavigatorRow> = vec![
        NavigatorRow::Section {
            depth_pair: (2, 2),
            section: "pinned",
            display_name: "Pinned".into(),
            count: 1,
            expanded: true,
        },
        NavigatorRow::Group {
            depth_pair: (2, 2),
            group_name: "team-a".into(),
            display_name: "Team A".into(),
            count: 1,
            expanded: true,
        },
        NavigatorRow::Connection {
            depth_pair: (2, 2),
            id: "c1".into(),
            name: "c1".into(),
            engine: "pg".into(),
            section_group: String::new(),
            is_selected: true,
            status: "connected".into(),
            expanded: true,
            match_payload: None,
        },
        NavigatorRow::Db {
            depth_pair: (2, 2),
            connection_id: "c1".into(),
            db_session_id: "s1".into(),
            db_name: "db1".into(),
            expanded: true,
            loading: false,
            is_open: true,
        },
        NavigatorRow::Schema {
            depth_pair: (2, 2),
            connection_id: "c1".into(),
            db_name: "db1".into(),
            schema_name: "public".into(),
            expanded: true,
        },
        NavigatorRow::Category {
            depth_pair: (2, 2),
            key: "c1::db1::public::tables".into(),
            cat_id: "tables",
            cat_label_key: "schemaTree.tables",
            expanded: true,
            count: 0,
            db_name: "db1".into(),
        },
        NavigatorRow::Table {
            depth_pair: (2, 2),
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
        },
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
        NavigatorRow::KvDb {
            depth_pair: (2, 2),
            connection_id: "c2".into(),
            db_session_id: "s2".into(),
            db_name: "db0".into(),
            is_selected: false,
            db_counts_command: None,
        },
        NavigatorRow::DbLoading {
            depth_pair: (2, 2),
            owner_key: "conn:c2".into(),
        },
        NavigatorRow::DbError {
            depth_pair: (2, 2),
            message: "denied".into(),
            owner_key: "conn:c2".into(),
        },
        NavigatorRow::NamespaceNode {
            depth_pair: (2, 2),
            name: "tbl".into(),
            expanded: false,
            is_leaf: false,
            key: "ns:db1::tbl".into(),
            connection_id: "c3".into(),
            db_session_id: "s3".into(),
            leaf_kind: None,
            segments: vec![],
        },
        NavigatorRow::EmptyGroup {
            depth_pair: (1, 1),
            group_name: "team-b".into(),
        },
        NavigatorRow::NoConnections { depth_pair: (0, 0) },
    ];
    assert_eq!(
        variants.len(),
        14,
        "13 types plus the polymorphic namespace leaf"
    );
    assert_eq!(TREE_TOP_LEVEL, 1);
    for row in &variants {
        if is_decoration(row) {
            assert!(
                aria_expanded(row).is_none(),
                "decorations announce no disclosure"
            );
        } else {
            assert_eq!(aria_level_of(row), row.level_depth() + TREE_TOP_LEVEL);
        }
    }
    // Leaves own no child list: absent, never Some(false).
    for kind in [
        NavigatorRow::Table {
            depth_pair: (2, 2),
            item: TableInfo {
                name: "t".into(),
                schema: None,
                table_type: Default::default(),
            },
            cat_id: "tables",
            is_selected: false,
            connection_id: "c".into(),
            db_session_id: "s".into(),
            db_name: "d".into(),
        },
        NavigatorRow::Object {
            depth_pair: (2, 2),
            obj: DatabaseObject {
                name: "o".into(),
                schema: None,
                ..Default::default()
            },
            cat_id: "routines",
            schema_name: None,
            connection_id: "c1".into(),
            db_name: "db1".into(),
        },
        NavigatorRow::KvDb {
            depth_pair: (2, 2),
            connection_id: "c".into(),
            db_session_id: "s".into(),
            db_name: "d".into(),
            is_selected: false,
            db_counts_command: None,
        },
        NavigatorRow::DbLoading {
            depth_pair: (2, 2),
            owner_key: "k".into(),
        },
    ] {
        let row = kind;
        assert!(!is_navigator_branch(&row));
        assert!(
            aria_expanded(&row).is_none(),
            "leaf must not announce a disclosure"
        );
    }
}

#[test]
fn connection_expansion_exception_and_polymorphic_namespace() {
    let mut conn = NavigatorRow::Connection {
        depth_pair: (2, 2),
        id: "c1".into(),
        name: "c1".into(),
        engine: "pg".into(),
        section_group: String::new(),
        is_selected: false,
        status: "error".into(),
        expanded: false,
        match_payload: None,
    };
    assert!(
        is_navigator_branch(&conn),
        "a database's parent stays a branch while idle"
    );
    assert!(
        aria_expanded(&conn).is_none(),
        "idle connection announces no disclosure"
    );

    if let NavigatorRow::Connection {
        status, expanded, ..
    } = &mut conn
    {
        *status = "connected".into();
        *expanded = true;
    }
    assert_eq!(aria_expanded(&conn), Some(true));

    let branch = NavigatorRow::NamespaceNode {
        depth_pair: (2, 2),
        name: "tbl".into(),
        expanded: false,
        is_leaf: false,
        key: "ns:db1::tbl".into(),
        connection_id: "c3".into(),
        db_session_id: "s3".into(),
        leaf_kind: None,
        segments: vec![],
    };
    assert!(is_navigator_branch(&branch));
    assert_eq!(aria_expanded(&branch), Some(false));
    let mut leaf = branch.clone();
    if let NavigatorRow::NamespaceNode { is_leaf, .. } = &mut leaf {
        *is_leaf = true;
    }
    assert!(!is_navigator_branch(&leaf));
    assert!(aria_expanded(&leaf).is_none());
}

#[test]
fn search_shifts_level_by_one_but_not_indent() {
    let row = NavigatorRow::Db {
        depth_pair: (2, 2),
        connection_id: "c1".into(),
        db_session_id: "s1".into(),
        db_name: "db1".into(),
        expanded: true,
        loading: false,
        is_open: false,
    };
    let shifted = searched(&row);
    assert_eq!(aria_level_of(&shifted), aria_level_of(&row) - 1);
    assert_eq!(
        indent_of(&shifted),
        indent_of(&row),
        "paint indent must not move"
    );

    let root = NavigatorRow::Group {
        depth_pair: (0, 0),
        group_name: "g".into(),
        display_name: "G".into(),
        count: 1,
        expanded: true,
    };
    assert_eq!(
        aria_level_of(&searched(&root)),
        aria_level_of(&root),
        "roots are unaffected"
    );
    assert_eq!(section_group_key("pinned"), PINNED_GROUP_KEY);
    assert_eq!(section_group_key("recent"), RECENT_GROUP_KEY);
}

#[test]
fn section_enter_and_click_toggle_the_group() {
    let row = NavigatorRow::Section {
        depth_pair: (2, 2),
        section: "pinned",
        display_name: "Pinned".into(),
        count: 1,
        expanded: true,
    };
    let mut rt = Runtime::new(
        Probe {
            events: Vec::new(),
            row,
            dark: true,
        },
        row_view,
        (1440.0, 816.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    // The row is a tab stop; focus it with a press before sending the key,
    // mirroring React's tabIndex=0 + onKeyDown on the section header.
    let (x, y) = rt
        .find("nav-tree-section-pinned")
        .unwrap_or_else(|| panic!("section laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(1.0);
    assert!(
        rt.state
            .events
            .iter()
            .any(|a| matches!(a, RowAction::ToggleGroup(group) if group == PINNED_GROUP_KEY)),
        "Enter on the focused section toggles its group; events {:?}",
        rt.state.events
    );
}

#[test]
fn connection_actions_reach_the_host() {
    let row = NavigatorRow::Connection {
        depth_pair: (2, 2),
        id: "c1".into(),
        name: "Orders".into(),
        engine: "pg".into(),
        section_group: "team-a".into(),
        is_selected: false,
        status: "connected".into(),
        expanded: true,
        match_payload: None,
    };
    let mut rt = Runtime::new(
        Probe {
            events: Vec::new(),
            row,
            dark: true,
        },
        row_view,
        (1440.0, 816.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    let (x, y) = rt
        .find("conn-status-c1")
        .unwrap_or_else(|| panic!("status dot laid out"));
    let bounds = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("nav-conn-team-a-c1"))
        .expect("connection in its group")
        .rect;
    assert!(
        !rt.instances.iter().any(|i| {
            let [x, y, w, h] = i.rect;
            x == bounds[0] && y == bounds[1] && h == bounds[3] && (2.0..=3.0).contains(&w)
        }),
        "connection rows should not paint a full-height color stripe"
    );
    // The row owns the click; the status dot is decorative but keyed for lookup.
    let row_x = rt.find("nav-conn-c1").map(|p| p.0).unwrap_or(x);
    let _ = y;
    rt.pointer_down(row_x + 4.0, 12.0);
    rt.pointer_up(row_x + 4.0, 12.0);
    rt.frame(1.0);
    assert!(
        rt.state
            .events
            .iter()
            .any(|a| matches!(a, RowAction::SelectConnection(id) if id == "c1")),
        "clicking a connection selects it; events {:?}",
        rt.state.events
    );
}

#[test]
fn rows_fit_both_windows_in_both_palettes() {
    let kinds = [
        NavigatorRow::Section {
            depth_pair: (2, 2),
            section: "pinned",
            display_name: "Pinned".into(),
            count: 1,
            expanded: true,
        },
        NavigatorRow::Group {
            depth_pair: (2, 2),
            group_name: "team-a".into(),
            display_name: "Team A".into(),
            count: 1,
            expanded: true,
        },
        NavigatorRow::Connection {
            depth_pair: (2, 2),
            id: "c1".into(),
            name: "Long Connection Name".into(),
            engine: "postgresql".into(),
            section_group: String::new(),
            is_selected: true,
            status: "connected".into(),
            expanded: true,
            match_payload: None,
        },
        NavigatorRow::Db {
            depth_pair: (2, 2),
            connection_id: "c1".into(),
            db_session_id: "s1".into(),
            db_name: "db1".into(),
            expanded: true,
            loading: false,
            is_open: true,
        },
        NavigatorRow::Schema {
            depth_pair: (2, 2),
            connection_id: "c1".into(),
            db_name: "db1".into(),
            schema_name: "public".into(),
            expanded: true,
        },
        NavigatorRow::Category {
            depth_pair: (2, 2),
            key: "c1::db1::public::tables".into(),
            cat_id: "tables",
            cat_label_key: "schemaTree.tables",
            expanded: true,
            count: 0,
            db_name: "db1".into(),
        },
        NavigatorRow::Table {
            depth_pair: (2, 2),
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
        },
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
        NavigatorRow::KvDb {
            depth_pair: (2, 2),
            connection_id: "c2".into(),
            db_session_id: "s2".into(),
            db_name: "db0".into(),
            is_selected: false,
            db_counts_command: None,
        },
        NavigatorRow::DbLoading {
            depth_pair: (2, 2),
            owner_key: "conn:c2".into(),
        },
        NavigatorRow::DbError {
            depth_pair: (2, 2),
            message: "permission denied".into(),
            owner_key: "conn:c2".into(),
        },
        NavigatorRow::NamespaceNode {
            depth_pair: (2, 2),
            name: "tbl".into(),
            expanded: true,
            is_leaf: false,
            key: "ns:db1::tbl".into(),
            connection_id: "c3".into(),
            db_session_id: "s3".into(),
            leaf_kind: None,
            segments: vec![],
        },
        NavigatorRow::EmptyGroup {
            depth_pair: (2, 2),
            group_name: "team-b".into(),
        },
        NavigatorRow::NoConnections { depth_pair: (2, 2) },
    ];
    for (index, kind) in kinds.into_iter().enumerate() {
        for dark in [true, false] {
            for size in [(960.0, 640.0), (1440.0, 816.0)] {
                let row = kind.clone();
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
                let outside: Vec<String> = rt
                    .elements()
                    .iter()
                    .filter(|e| {
                        let r = e.rect;
                        r[0] < -0.5
                            || r[1] < -0.5
                            || r[0] + r[2] > size.0 + 0.5
                            || r[1] + r[3] > size.1 + 0.5
                    })
                    .map(|e| format!("{} {:?}", e.key.as_deref().unwrap_or(&e.path), e.rect))
                    .collect();
                assert!(
                    outside.is_empty(),
                    "variant {index} dark={dark} {size:?}: {outside:?}"
                );
            }
        }
    }
}
