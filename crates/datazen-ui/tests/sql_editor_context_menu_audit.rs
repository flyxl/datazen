//! T155 obligations now exercise the mounted Query canvas and the real
//! scoped favorite action, not the retired React callback descriptor port.
//! The registered editor input and formatter are the production owners.

mod common;
use common::FavoritesHostAdapter;
use datazen_ui::{app_key, app_poll, i18n::t, test_support::*};
use datazen_ui_api::WorkspaceApi;
use rune::{Key, KeyEvent, Mods};

const PREFIX: &str = "query-document-context";

fn settle(rt: &mut Runtime<AppState>) {
    rt.settle_all();
    rt.frame(0.0);
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    settle(rt);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn mounted(doc: &str, favorite_owner: bool) -> Runtime<AppState> {
    let mut rt = runtime();
    rt.on_key = Some(app_key);
    rt.poll = Some(app_poll);
    rt.state.workspace.connect("local").unwrap();
    if favorite_owner {
        rt.state.desktop_connection = Some("local".into());
        rt.state.desktop_catalog = Some(rt.state.workspace.catalog());
        rt.state.navigator_value_search_session_generation = Some(7);
        rt.state.desktop = Box::new(FavoritesHostAdapter {
            favorites: Vec::new(),
        });
    }
    rt.state.open_query_tab("Query").unwrap();
    rt.state.sql = datazen_ui::sql_editor::SqlEditor::from_doc(doc);
    rt.frame(0.0);
    click(&mut rt, "sql-editor-scroll");
    rt
}

fn menu(rt: &mut Runtime<AppState>) {
    let (x, y) = rt.find("sql-editor-scroll").expect("mounted query canvas");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt);
    assert!(rt.find(&format!("{PREFIX}-menu")).is_some());
}

fn item(rt: &Runtime<AppState>, index: usize) -> rune::ElementInfo {
    let key = format!("{PREFIX}-item{index}");
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))
        .unwrap_or_else(|| panic!("menu item {index}"))
}

fn item_shortcut(rt: &Runtime<AppState>, index: usize) -> Option<String> {
    let path = item(rt, index).path + "/";
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("shortcut") && e.path.starts_with(&path))
        .and_then(|e| e.text)
}

fn select_all(rt: &mut Runtime<AppState>) {
    let len = rt.state.sql.doc().len();
    rt.update(|state, _| state.sql.set_main_selection(0, len));
    settle(rt);
}

fn comment_case(input: &str, expected: &str) {
    let mut rt = mounted(input, false);
    select_all(&mut rt);
    menu(&mut rt);
    assert_eq!(rt.state.sql.selected_text(), input);
    click(&mut rt, &format!("{PREFIX}-item8"));
    assert_eq!(rt.state.sql.doc(), expected);
    assert!(rt.state.results.tabs.is_empty());
    assert!(rt.find(&format!("{PREFIX}-menu")).is_none());
    rt.key(KeyEvent {
        key: Key::Command('z'),
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(rt.state.sql.doc(), input);
    assert!(rt.state.sql.focused());
}

#[test]
fn toggle_prefixes_non_empty_lines() {
    comment_case("SELECT 1\n\nSELECT 2", "-- SELECT 1\n\n-- SELECT 2");
}

#[test]
fn toggle_strips_when_all_commented() {
    for (input, expected) in [
        ("-- SELECT 1\n\n-- SELECT 2", "SELECT 1\n\nSELECT 2"),
        ("-- a\n\n  -- b", "a\n\n  b"),
        ("-- a\nb", "-- -- a\n-- b"),
        ("--a\n--b", "a\nb"),
    ] {
        comment_case(input, expected);
    }
}

#[test]
fn assembly_order_and_favorite_action() {
    let mut rt = mounted("SELECT 1", true);
    select_all(&mut rt);
    menu(&mut rt);
    let labels = [
        (0, "menu.cut"),
        (1, "menu.copy"),
        (2, "menu.paste"),
        (3, "common.selectAll"),
        (5, "query.run"),
        (6, "query.runSelection"),
        (7, "query.format"),
        (8, "query.comment"),
        (10, "common.addToFavorites"),
    ];
    let mut previous_y = -1.0;
    for (index, label) in labels {
        let row = item(&rt, index);
        assert_eq!(
            row.accessible_name.as_deref().or(row.label.as_deref()),
            Some(t(label))
        );
        assert!(row.rect[1] > previous_y);
        previous_y = row.rect[1];
    }
    assert!(!item(&rt, 6).disabled);
    assert!(!item(&rt, 10).disabled);
    click(&mut rt, &format!("{PREFIX}-item10"));
    assert!(rt.find("query-favorite-dialog").is_some());
    assert!(rt.state.host_favorites().is_empty());
    click(&mut rt, "query-favorite-cancel");
    assert!(rt.state.host_favorites().is_empty());
    assert!(rt.state.results.tabs.is_empty());
}

#[test]
fn shortcuts_are_attached() {
    let mut rt = mounted("SELECT 1", true);
    menu(&mut rt);
    let modifier = if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl"
    };
    assert_eq!(item_shortcut(&rt, 5), Some(format!("{modifier}+Enter")));
    assert_eq!(item_shortcut(&rt, 6), Some(format!("{modifier}+Enter")));
    assert_eq!(item_shortcut(&rt, 8), Some(format!("{modifier}+/")));
    assert_eq!(item_shortcut(&rt, 10), Some(format!("{modifier}+S")));
    assert_eq!(item_shortcut(&rt, 7), None);
    // The live shared keymap owns the cross-platform label contract.
    for (platform, label) in [
        ("macos", "⌘"),
        ("windows", "Ctrl"),
        ("linux", "Ctrl"),
        ("unknown", "Ctrl"),
    ] {
        assert_eq!(datazen_ui_api::format_mod_key(platform), label);
    }
}

#[test]
fn disabled_states_and_no_fire_on_blank() {
    let mut rt = mounted("   ", true);
    menu(&mut rt);
    for index in [0, 1, 5, 6, 7, 8, 10] {
        assert!(item(&rt, index).disabled, "blank menu item {index}");
    }
    click(&mut rt, &format!("{PREFIX}-item10"));
    assert!(rt.find("query-favorite-dialog").is_none());
    assert!(rt.state.host_favorites().is_empty());
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt);
    select_all(&mut rt);
    menu(&mut rt);
    assert!(
        !item(&rt, 8).disabled,
        "selection can still toggle a comment"
    );
    assert!(item(&rt, 10).disabled, "blank SQL has no captured favorite");
}

#[test]
fn favorite_omitted_without_an_authoritative_connected_owner() {
    let mut rt = mounted("SELECT 1", false);
    menu(&mut rt);
    assert!(rt.find(&format!("{PREFIX}-item10")).is_none());
    assert!(rt.find(&format!("{PREFIX}-sep9")).is_none());
    assert!(!item(&rt, 5).disabled);
    // A real Format port isn't installed here, so it remains mounted but inert.
    assert!(item(&rt, 7).disabled);
    assert!(item(&rt, 6).disabled);
}

#[test]
fn favorite_receives_trimmed_sql() {
    let sql = "  SELECT 2  ";
    let mut rt = mounted(sql, true);
    select_all(&mut rt);
    menu(&mut rt);
    click(&mut rt, &format!("{PREFIX}-item10"));
    assert!(rt.find("query-favorite-dialog").is_some());
    assert!(
        rt.state.host_favorites().is_empty(),
        "name review has not written"
    );
    click(&mut rt, "query-favorite-title-input");
    rt.paste("trimmed selection");
    rt.frame(0.0);
    click(&mut rt, "query-favorite-save");
    let rows = rt.state.host_favorites();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].connection, "local");
    assert_eq!(rows[0].sql, "SELECT 2");
    assert_eq!(rt.state.sql.doc(), sql);
    assert!(rt.state.results.tabs.is_empty());
}

#[test]
fn native_edit_block_is_cut_copy_paste_select_all() {
    let mut rt = mounted("SELECT 1", false);
    menu(&mut rt);
    for (index, label) in ["menu.cut", "menu.copy", "menu.paste", "common.selectAll"]
        .into_iter()
        .enumerate()
    {
        let row = item(&rt, index);
        assert_eq!(
            row.accessible_name.as_deref().or(row.label.as_deref()),
            Some(t(label))
        );
    }
    assert!(item(&rt, 0).disabled);
    assert!(item(&rt, 1).disabled);
    click(&mut rt, &format!("{PREFIX}-item3"));
    assert_eq!(rt.state.sql.selected_text(), "SELECT 1");
    menu(&mut rt);
    assert!(!item(&rt, 0).disabled);
    assert!(!item(&rt, 1).disabled);
    assert!(rt.state.results.tabs.is_empty());
}
