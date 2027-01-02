
use std::collections::{HashMap, HashSet};

use datazen_ui::views::navigator::build_flat_rows::deps::locator::{
    PINNED_GROUP_KEY, RECENT_GROUP_KEY,
};
use datazen_ui::views::navigator::build_flat_rows::inputs::{
    ActiveEntrySnapshot, ConnectionSnapshot, GroupedSection, SchemaStateSnapshot, TableInfo,
    TableType,
};
use datazen_ui::views::navigator::build_flat_rows::{build_navigator_flat_rows, BuildFlatRowsParams};
use datazen_ui::views::navigator::tree_row_aria::{
    aria_level_of, connection_expanded_state, is_navigator_branch, navigator_row_aria,
    VirtualTreeItemAria, TREE_TOP_LEVEL,
};
use datazen_ui::views::navigator::types::NavigatorRow;

fn indent_rem(row: &NavigatorRow) -> f32 {
    row.depth() as f32 * 0.75
}

struct Dump {
    kind: &'static str,
    label: String,
    level: Option<usize>,
    expanded: Option<bool>,
    indent_rem: f32,
}

fn row_key_label(row: &NavigatorRow) -> String {
    match row {
        NavigatorRow::Section { section, .. } => (*section).to_owned(),
        NavigatorRow::Group { group_name, .. } => group_name.clone(),
        NavigatorRow::Connection { id, .. } => id.clone(),
        NavigatorRow::Db { connection_id, db_name, .. }
        | NavigatorRow::KvDb { connection_id, db_name, .. } => {
            format!("{connection_id}/{db_name}")
        }
        NavigatorRow::Schema { schema_name, .. } => schema_name.clone(),
        NavigatorRow::Category { key, .. } => key.clone(),
        NavigatorRow::Table { item, .. } => item.name.clone(),
        NavigatorRow::Object { obj, cat_id, .. } => format!("{}#{cat_id}", obj.name),
        NavigatorRow::DbLoading { owner_key, .. } => owner_key.clone(),
        NavigatorRow::DbError { message, .. } => message.clone(),
        NavigatorRow::NamespaceNode { key, .. } => key.clone(),
        NavigatorRow::EmptyGroup { group_name, .. } => format!("empty:{group_name}"),
        NavigatorRow::NoConnections { .. } => "no-connections".to_owned(),
    }
}

fn dump(rows: &[NavigatorRow]) -> Vec<Dump> {
    rows.iter()
        .map(|row| {
            let aria = navigator_row_aria(row);
            Dump {
                kind: row.kind(),
                label: row_key_label(row),
                level: aria.map(|a: VirtualTreeItemAria| a.level),
                expanded: aria.and_then(|a| a.expanded),
                indent_rem: indent_rem(row),
            }
        })
        .collect()
}


const DEPTH: usize = 2;

fn variants() -> Vec<NavigatorRow> {
    let dp = |depth: usize| (depth, depth);
    vec![
        NavigatorRow::Section {
            depth_pair: dp(0),
            section: "pinned",
            display_name: "Pinned".to_owned(),
            count: 1,
            expanded: true,
        },
        NavigatorRow::Group {
            depth_pair: dp(0),
            group_name: "team-a".to_owned(),
            display_name: "Team A".to_owned(),
            count: 1,
            expanded: true,
        },
        NavigatorRow::Connection {
            depth_pair: dp(DEPTH),
            id: "c1".to_owned(),
            name: "c1".to_owned(),
            engine: "postgres".to_owned(),
            section_group: "team-a".to_owned(),
            is_selected: true,
            status: "connected".to_owned(),
            expanded: true,
            match_payload: None,
        },
        NavigatorRow::Db {
            depth_pair: dp(DEPTH + 1),
            connection_id: "c1".to_owned(),
            db_session_id: "s1".to_owned(),
            db_name: "db1".to_owned(),
            expanded: true,
            loading: false,
            is_open: true,
        },
        NavigatorRow::Schema {
            depth_pair: dp(DEPTH + 2),
            connection_id: "c1".to_owned(),
            db_name: "db1".to_owned(),
            schema_name: "public".to_owned(),
            expanded: true,
        },
        NavigatorRow::Category {
            depth_pair: dp(DEPTH + 3),
            key: "c1::db1::public::tables".to_owned(),
            db_name: "db1".to_owned(),
            cat_id: "tables",
            cat_label_key: "schemaTree.tables",
            count: 1,
            expanded: true,
        },
        NavigatorRow::Table {
            depth_pair: dp(DEPTH + 4),
            item: TableInfo {
                name: "users".to_owned(),
                schema: Some("public".to_owned()),
                table_type: TableType::Table,
            },
            cat_id: "tables",
            is_selected: false,
            connection_id: "c1".to_owned(),
            db_session_id: "s1".to_owned(),
            db_name: "db1".to_owned(),
        },
        NavigatorRow::Object {
            depth_pair: dp(DEPTH + 4),
            obj: datazen_ui::views::navigator::build_flat_rows::inputs::DatabaseObject {
                kind: "function".to_owned(),
                schema: None,
                name: "fn_calc".to_owned(),
                ..Default::default()
            },
            cat_id: "routines",
            connection_id: "c1".to_owned(),
            db_name: "db1".to_owned(),
            schema_name: Some("public".to_owned()),
        },
        NavigatorRow::KvDb {
            depth_pair: dp(DEPTH + 1),
            connection_id: "c2".to_owned(),
            db_session_id: "s2".to_owned(),
            db_name: "db0".to_owned(),
            is_selected: false,
            db_counts_command: None,
        },
        NavigatorRow::DbLoading {
            depth_pair: dp(DEPTH + 1),
            owner_key: "conn:c2".to_owned(),
        },
        NavigatorRow::NamespaceNode {
            depth_pair: dp(DEPTH + 2),
            name: "tbl".to_owned(),
            expanded: false,
            is_leaf: false,
            leaf_kind: None,
            segments: vec!["tbl".to_owned()],
            key: "ns:db1::tbl".to_owned(),
            connection_id: "c3".to_owned(),
            db_session_id: "s3".to_owned(),
        },
        NavigatorRow::EmptyGroup {
            depth_pair: dp(1),
            group_name: "team-b".to_owned(),
        },
        NavigatorRow::NoConnections { depth_pair: dp(0) },
    ]
}

const ALL_TYPES: [&str; 13] = [
    "section",
    "group",
    "connection",
    "db",
    "schema",
    "category",
    "table",
    "object",
    "kv-db",
    "db-loading",
    "namespace-node",
    "empty-group",
    "no-connections",
];

const DECORATIONS: [&str; 2] = ["empty-group", "no-connections"];
const LEAVES: [&str; 4] = ["table", "object", "kv-db", "db-loading"];

fn is_decoration(kind: &str) -> bool {
    DECORATIONS.contains(&kind)
}


#[test]
fn covers_all_13_variants() {
    let rows = variants();
    let mut seen: Vec<&str> = rows.iter().map(|r| r.kind()).collect();
    seen.sort_unstable();
    let mut all = ALL_TYPES;
    all.sort_unstable();
    assert_eq!(seen.len(), 13);
    assert_eq!(seen, all);
}

#[test]
fn announces_a_role_and_a_level_for_every_variant_except_the_two_decorations() {
    for row in variants() {
        let kind = row.kind();
        let aria = navigator_row_aria(&row);
        if is_decoration(kind) {
            assert!(
                aria.is_none(),
                "{kind} must stay out of the tree structure"
            );
        } else {
            let aria = aria.unwrap_or_else(|| panic!("{kind} announced nothing"));
            assert_eq!(aria.role, "treeitem", "{kind} announced no role");
            assert_eq!(
                aria.level,
                row.level_depth() + TREE_TOP_LEVEL,
                "{kind} announced no level"
            );
        }
    }
}

#[test]
fn starts_at_level_1_because_aria_level_is_1_based_while_depth_is_0_based() {
    assert_eq!(TREE_TOP_LEVEL, 1);
    for row in variants() {
        if is_decoration(row.kind()) {
            continue;
        }
        assert_eq!(
            aria_level_of(&row),
            row.level_depth() + TREE_TOP_LEVEL,
            "{}",
            row.kind()
        );
    }
    for row in variants() {
        if row.kind() == "section" || row.kind() == "group" {
            assert_eq!(aria_level_of(&row), TREE_TOP_LEVEL);
        }
    }
}

#[test]
fn omits_aria_expanded_on_the_rows_that_own_no_child_list() {
    for row in dump(&variants()) {
        if LEAVES.contains(&row.kind) {
            assert!(
                row.expanded.is_none(),
                "{} reported aria-expanded",
                row.kind
            );
        }
    }
}

#[test]
fn answers_is_this_a_branch_from_the_row_never_from_its_position() {
    let rows = variants();
    let node = rows
        .iter()
        .find(|r| r.kind() == "namespace-node")
        .expect("namespace node in the table");
    assert!(is_navigator_branch(node));
    let mut leaf = node.clone();
    if let NavigatorRow::NamespaceNode { is_leaf, .. } = &mut leaf {
        *is_leaf = true;
    }
    assert!(!is_navigator_branch(&leaf));
}


#[test]
fn never_announces_a_disclosure_on_a_row_the_shell_calls_a_leaf() {
    let rows = variants();
    let branch = rows
        .iter()
        .find(|r| r.kind() == "namespace-node")
        .expect("namespace node in the table")
        .clone();
    let mut leaf = branch.clone();
    if let NavigatorRow::NamespaceNode { is_leaf, name, .. } = &mut leaf {
        *is_leaf = true;
        *name = "mv1".to_owned();
    }
    let mut all = rows;
    all.push(leaf);
    assert_eq!(
        all.iter()
            .filter(|r| matches!(r, NavigatorRow::NamespaceNode { is_leaf: true, .. }))
            .count(),
        1
    );

    for row in &all {
        if is_decoration(row.kind()) {
            continue;
        }
        let announced = navigator_row_aria(row).and_then(|a| a.expanded);
        if !is_navigator_branch(row) {
            assert!(
                announced.is_none(),
                "{} is a leaf but announced a disclosure",
                row_key_label(row)
            );
        }
    }
}

#[test]
fn covers_the_polymorphic_variant_in_both_of_its_states_not_just_the_branch_one() {
    let rows = variants();
    let branch = rows
        .iter()
        .find(|r| r.kind() == "namespace-node")
        .expect("namespace node in the table")
        .clone();
    let mut leaf = branch.clone();
    if let NavigatorRow::NamespaceNode { is_leaf, .. } = &mut leaf {
        *is_leaf = true;
    }

    assert!(is_navigator_branch(&branch));
    assert_eq!(navigator_row_aria(&branch).unwrap().expanded, Some(false));

    assert!(!is_navigator_branch(&leaf));
    assert_eq!(
        navigator_row_aria(&leaf),
        Some(VirtualTreeItemAria {
            role: "treeitem",
            level: aria_level_of(&leaf),
            expanded: None,
        })
    );
}

#[test]
fn keeps_the_connection_exception_explicit_rather_than_accidental() {
    let rows = variants();
    let base = rows
        .iter()
        .find(|r| r.kind() == "connection")
        .expect("connection in the table")
        .clone();
    let mut idle = base.clone();
    if let NavigatorRow::Connection { status, expanded, .. } = &mut idle {
        *status = "error".to_owned();
        *expanded = false;
    }
    assert!(is_navigator_branch(&idle));
    assert_eq!(navigator_row_aria(&idle).unwrap().expanded, None);
    assert_eq!(
        navigator_row_aria(&idle),
        Some(VirtualTreeItemAria {
            role: "treeitem",
            level: aria_level_of(&idle),
            expanded: None,
        })
    );
    assert_eq!(connection_expanded_state(&idle), None);
}

#[test]
fn a_connecting_connection_announces_its_disclosure_like_a_connected_one() {
    let rows = variants();
    let base = rows
        .iter()
        .find(|r| r.kind() == "connection")
        .expect("connection in the table")
        .clone();
    for status in ["connected", "connecting"] {
        let mut conn = base.clone();
        if let NavigatorRow::Connection { status: s, expanded, .. } = &mut conn {
            *s = status.to_owned();
            *expanded = true;
        }
        assert_eq!(
            connection_expanded_state(&conn),
            Some(true),
            "{status} owns a child list and must announce it"
        );
        assert_eq!(navigator_row_aria(&conn).unwrap().expanded, Some(true));
    }
    for status in ["idle", "error"] {
        let mut conn = base.clone();
        if let NavigatorRow::Connection { status: s, expanded, .. } = &mut conn {
            *s = status.to_owned();
            *expanded = true;
        }
        assert_eq!(
            connection_expanded_state(&conn),
            None,
            "{status} has nothing to expand and must announce nothing"
        );
    }
}


fn searched(row: &NavigatorRow) -> NavigatorRow {
    if is_decoration(row.kind()) {
        return row.clone();
    }
    let mut next = row.clone();
    let hidden = if row.depth() >= DEPTH { 1 } else { 0 };
    let (depth, level_depth) = row.depth_pair();
    next.set_level_depth(level_depth.saturating_sub(hidden));
    let _ = depth;
    next
}

#[test]
fn drops_the_announced_level_by_one_and_never_by_two_or_by_none() {
    for row in variants() {
        if is_decoration(row.kind()) {
            continue;
        }
        let before = navigator_row_aria(&row).unwrap().level;
        let after = navigator_row_aria(&searched(&row)).unwrap().level;
        let expected = if row.depth() >= DEPTH { before - 1 } else { before };
        assert_eq!(after, expected, "{} (depth {})", row.kind(), row.depth());
    }
}

#[test]
fn paints_the_same_indent_in_both_states_while_announcing_a_different_level() {
    let rows: Vec<NavigatorRow> = variants()
        .into_iter()
        .filter(|r| r.depth() >= DEPTH && !is_decoration(r.kind()))
        .collect();
    assert!(!rows.is_empty());
    for row in rows {
        let before = &dump(std::slice::from_ref(&row))[0];
        let after = &dump(std::slice::from_ref(&searched(&row)))[0];
        assert_eq!(after.indent_rem, before.indent_rem, "{} indent moved", row.kind());
        assert_eq!(after.level, before.level.map(|l| l - 1), "{} level", row.kind());
    }
}

#[test]
fn leaves_the_roots_alone_a_search_hides_nothing_above_a_connection() {
    for row in variants().into_iter().filter(|r| r.depth() < DEPTH && !is_decoration(r.kind())) {
        assert_eq!(
            navigator_row_aria(&searched(&row)).unwrap().level,
            navigator_row_aria(&row).unwrap().level,
            "{}",
            row.kind()
        );
    }
}


fn pg_conn(id: &str) -> ConnectionSnapshot {
    ConnectionSnapshot {
        id: id.to_owned(),
        name: id.to_owned(),
        database_type: "postgresql".to_owned(),
        host: Some("localhost".to_owned()),
        database: Some("db1".to_owned()),
        ..Default::default()
    }
}

fn aria_schema_state() -> SchemaStateSnapshot {
    SchemaStateSnapshot {
        current_database: None,
        databases: vec!["db1".to_owned()],
        database_type: Some("PostgreSQL".to_owned()),
        tables: vec![TableInfo {
            name: "users".to_owned(),
            schema: Some("public".to_owned()),
            table_type: TableType::Table,
        }],
        schema_names: vec!["public".to_owned()],
        ..Default::default()
    }
}

fn aria_params(
    query: &str,
    grouped: Vec<GroupedSection>,
    expanded_groups: HashSet<String>,
    expanded_connections: HashSet<String>,
) -> BuildFlatRowsParams {
    BuildFlatRowsParams {
        grouped,
        expanded_groups,
        expanded_connections,
        expanded_dbs: HashSet::from(["c1::db1".to_owned()]),
        expanded_schemas: HashSet::from(["c1::db1::public".to_owned()]),
        expanded_cats: HashSet::from([
            "c1::db1::public::tables".to_owned(),
            "c1::db1::public::routines".to_owned(),
        ]),
        active_connections: HashMap::from([(
            "c1".to_owned(),
            ActiveEntrySnapshot {
                db_session_id: Some("s1".to_owned()),
                status: "connected".to_owned(),
            },
        )]),
        active_connection_id: Some("c1".to_owned()),
        schemas: HashMap::from([("s1".to_owned(), aria_schema_state())]),
        query: query.to_owned(),
        ..Default::default()
    }
}

fn grouped_reserved() -> Vec<GroupedSection> {
    vec![
        GroupedSection {
            group: PINNED_GROUP_KEY.to_owned(),
            connections: vec![pg_conn("c1")],
        },
        GroupedSection {
            group: RECENT_GROUP_KEY.to_owned(),
            connections: vec![],
        },
    ]
}

fn grouped_custom() -> Vec<GroupedSection> {
    vec![
        GroupedSection {
            group: "team-b".to_owned(),
            connections: vec![pg_conn("c1")],
        },
        GroupedSection {
            group: "team-z".to_owned(),
            connections: vec![],
        },
    ]
}

fn custom_expand_sets() -> (HashSet<String>, HashSet<String>) {
    (
        HashSet::from(["team-b".to_owned(), "team-z".to_owned()]),
        HashSet::from(["team-b::c1".to_owned()]),
    )
}

fn sorted_kinds(rows: &[NavigatorRow]) -> Vec<&'static str> {
    let mut kinds: Vec<&'static str> = rows.iter().map(|r| r.kind()).collect();
    kinds.sort_unstable();
    kinds.dedup();
    kinds
}

#[test]
fn the_plain_tree_produces_the_roots_and_the_hint_row_under_the_reserved_keys() {
    let plain = dump(&build_navigator_flat_rows(&aria_params(
        "",
        grouped_reserved(),
        HashSet::from([PINNED_GROUP_KEY.to_owned(), RECENT_GROUP_KEY.to_owned()]),
        HashSet::from([format!("{PINNED_GROUP_KEY}::c1")]),
    )));
    assert_eq!(
        plain.iter().map(|d| d.kind).collect::<HashSet<_>>(),
        [
            "category",
            "connection",
            "db",
            "empty-group",
            "schema",
            "section",
            "table"
        ]
        .into_iter()
        .collect::<HashSet<_>>()
    );
}

#[test]
fn a_search_drops_both_root_spellings_and_the_hint_row() {
    let searching = dump(&build_navigator_flat_rows(&aria_params(
        "users",
        grouped_reserved(),
        HashSet::from([PINNED_GROUP_KEY.to_owned(), RECENT_GROUP_KEY.to_owned()]),
        HashSet::from([format!("{PINNED_GROUP_KEY}::c1")]),
    )));
    assert_eq!(
        searching.iter().map(|d| d.kind).collect::<HashSet<_>>(),
        ["category", "connection", "db", "schema", "table"]
            .into_iter()
            .collect::<HashSet<_>>()
    );

    let bare = dump(&build_navigator_flat_rows(&aria_params(
        "",
        vec![],
        HashSet::from([PINNED_GROUP_KEY.to_owned(), RECENT_GROUP_KEY.to_owned()]),
        HashSet::from([format!("{PINNED_GROUP_KEY}::c1")]),
    )));
    assert!(bare.iter().any(|d| d.kind == "no-connections"));
}

#[test]
fn a_user_created_group_name_adds_a_group_row_and_a_search_still_does_not() {
    let (groups, conns) = custom_expand_sets();
    let custom_grouped = dump(&build_navigator_flat_rows(&aria_params(
        "",
        grouped_custom(),
        groups.clone(),
        conns.clone(),
    )));
    assert_eq!(
        custom_grouped.iter().map(|d| d.kind).collect::<HashSet<_>>(),
        [
            "category",
            "connection",
            "db",
            "empty-group",
            "group",
            "schema",
            "table"
        ]
        .into_iter()
        .collect::<HashSet<_>>()
    );
    assert!(!custom_grouped.iter().any(|d| d.kind == "section"));

    let plain = dump(&build_navigator_flat_rows(&aria_params(
        "",
        grouped_reserved(),
        HashSet::from([PINNED_GROUP_KEY.to_owned(), RECENT_GROUP_KEY.to_owned()]),
        HashSet::from([format!("{PINNED_GROUP_KEY}::c1")]),
    )));
    assert!(!plain.iter().any(|d| d.kind == "group"));

    let searched_custom = dump(&build_navigator_flat_rows(&aria_params(
        "users",
        grouped_custom(),
        groups,
        conns,
    )));
    assert_eq!(
        sorted_kinds(
            &build_navigator_flat_rows(&aria_params(
                "users",
                grouped_custom(),
                custom_expand_sets().0,
                custom_expand_sets().1,
            ))
        ),
        sorted_kinds(&build_navigator_flat_rows(&aria_params(
            "users",
            grouped_reserved(),
            HashSet::from([PINNED_GROUP_KEY.to_owned(), RECENT_GROUP_KEY.to_owned()]),
            HashSet::from([format!("{PINNED_GROUP_KEY}::c1")]),
        )))
    );
    assert!(!searched_custom.iter().any(|d| d.kind == "group"));
    assert!(!searched_custom.iter().any(|d| d.kind == "section"));
}

fn find<'a>(rows: &'a [Dump], label: &str) -> Option<&'a Dump> {
    rows.iter().find(|d| format!("{}:{}", d.kind, d.label) == label)
}

fn plain_and_searching() -> (Vec<Dump>, Vec<Dump>) {
    (
        dump(&build_navigator_flat_rows(&aria_params(
            "",
            grouped_reserved(),
            HashSet::from([PINNED_GROUP_KEY.to_owned(), RECENT_GROUP_KEY.to_owned()]),
            HashSet::from([format!("{PINNED_GROUP_KEY}::c1")]),
        ))),
        dump(&build_navigator_flat_rows(&aria_params(
            "users",
            grouped_reserved(),
            HashSet::from([PINNED_GROUP_KEY.to_owned(), RECENT_GROUP_KEY.to_owned()]),
            HashSet::from([format!("{PINNED_GROUP_KEY}::c1")]),
        ))),
    )
}

#[test]
fn drops_one_level_for_every_row_below_the_header_the_search_removed() {
    let (plain, searching) = plain_and_searching();
    for label in ["db:c1/db1", "schema:public", "category:c1::db1::public::tables"] {
        let before = find(&plain, label).unwrap_or_else(|| panic!("{label} in the plain tree"));
        let after =
            find(&searching, label).unwrap_or_else(|| panic!("{label} in the searched tree"));
        assert_eq!(after.level, before.level.map(|l| l - 1), "{label}");
    }
}

#[test]
fn paints_the_searched_rows_at_the_indent_they_had_before() {
    let (plain, searching) = plain_and_searching();
    for label in ["db:c1/db1", "schema:public", "category:c1::db1::public::tables"] {
        assert_eq!(
            find(&searching, label).unwrap().indent_rem,
            find(&plain, label).unwrap().indent_rem,
            "{label}"
        );
    }
}

#[test]
fn announces_a_level_on_every_row_it_emits_and_none_on_the_two_decorations() {
    let (plain, searching) = plain_and_searching();
    let bare = dump(&build_navigator_flat_rows(&aria_params(
        "",
        vec![],
        HashSet::from([PINNED_GROUP_KEY.to_owned(), RECENT_GROUP_KEY.to_owned()]),
        HashSet::from([format!("{PINNED_GROUP_KEY}::c1")]),
    )));
    for row in plain.iter().chain(&searching).chain(&bare) {
        if is_decoration(row.kind) {
            assert!(row.level.is_none(), "{}", row.kind);
        } else {
            assert!(row.level.is_some(), "{}", row.kind);
        }
    }
}
