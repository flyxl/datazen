//! Real secondary pointer and menu item dispatch on the mounted native Query page.
use datazen_ui::{app_key, test_support::*};
use rune::{Key, KeyEvent, Mods};

fn click(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.settle_all();
    rt.frame(0.0);
}
fn menu(rt: &mut Runtime<AppState>) {
    let (x, y) = rt.find("sql-editor-scroll").expect("mounted query canvas");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.find("query-document-context-menu").is_some());
}

#[test]
fn actual_secondary_press_edits_only_the_current_query_and_dismisses_without_writes() {
    let mut rt = runtime();
    rt.on_key = Some(app_key);
    rt.state.workspace.connect("local").unwrap();
    let a = rt.state.open_query_tab("Query").unwrap();
    rt.frame(0.0);
    click(&mut rt, "sql-editor-scroll");
    let sql = "SELECT 1;\nSELECT 2;";
    rt.key(KeyEvent { key: Key::Text(sql.into()), mods: Mods::default() });
    rt.frame(0.0);
    menu(&mut rt);
    click(&mut rt, "query-document-context-item3"); // Select All
    assert_eq!(rt.state.sql.selected_text(), sql);
    menu(&mut rt);
    assert_eq!(rt.state.sql.selected_text(), sql, "right-click must preserve the selection");
    click(&mut rt, "query-document-context-item8"); // Toggle Comment
    assert_eq!(rt.state.sql.doc(), "-- SELECT 1;\n-- SELECT 2;");
    assert!(rt.find("query-document-context-menu").is_none());
    rt.key(KeyEvent { key: Key::Command('z'), mods: Mods::default() });
    rt.frame(0.0);
    assert_eq!(rt.state.sql.doc(), sql, "a single undo restores both lines");
    menu(&mut rt);
    rt.key(KeyEvent { key: Key::Text("oops".into()), mods: Mods::default() });
    rt.frame(0.0);
    assert_eq!(rt.state.sql.doc(), sql, "open menu must not leak typing to the query");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.find("query-document-context-menu").is_none());
    assert_eq!(rt.state.sql.doc(), sql);
    menu(&mut rt);
    let b = rt.state.open_query_tab("Query").unwrap();
    assert_ne!(a, b);
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.find("query-document-context-menu").is_none());
    assert!(rt.state.sql.doc().is_empty());
    assert!(rt.state.close_tab(b));
    assert_eq!(rt.state.sql.doc(), sql);
}

#[test]
fn selection_action_runs_only_the_selected_statement() {
    let mut rt = runtime();
    rt.on_key = Some(app_key);
    rt.state.workspace.connect("local").unwrap();
    rt.state.open_query_tab("Query").unwrap();
    rt.frame(0.0);
    click(&mut rt, "sql-editor-scroll");
    let sql = "SELECT 1;\nSELECT missing;";
    rt.key(KeyEvent { key: Key::Text(sql.into()), mods: Mods::default() });
    rt.frame(0.0);
    rt.state.sql.set_main_selection(0, "SELECT 1".len());
    menu(&mut rt);
    click(&mut rt, "query-document-context-item6"); // Run Selection
    assert_eq!(rt.state.result_grid.as_ref().expect("actual query result").cell(0, 0), "1");
    assert_eq!(rt.state.sql.doc(), sql);
}
