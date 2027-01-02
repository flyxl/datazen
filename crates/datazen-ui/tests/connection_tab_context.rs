use datazen_ui::{app_key, test_support::*};
use rune::{Key, KeyEvent, Mods};

fn secondary(rt: &mut Runtime<AppState>, id: u32) {
    let [x, y, w, h] = rt.presented(&format!("tab-{id}")).unwrap().0;
    let (x, y) = (x + 8.0_f32.min(w / 4.0), y + h / 2.0);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.find("connection-tab-context-menu").is_some());
}

#[test]
fn mounted_close_targets_only_pristine_draft_even_when_neighbor_is_selected() {
    let mut rt = runtime();
    rt.on_key = Some(app_key);
    rt.state.workspace.connect("local").unwrap();
    let clean = rt.state.open_query_tab("Same label").unwrap();
    let dirty = rt.state.open_query_tab("Same label").unwrap();
    rt.state.query.active_editor.sql.insert("SELECT 42;");
    rt.frame(0.0);
    let (x, y) = rt.find("sql-editor-scroll").expect("mounted Query canvas");
    rt.pointer_down(x,y); rt.pointer_up(x,y); rt.frame(0.0);
    rt.secondary_down(x,y); rt.secondary_up(x,y); rt.settle_all(); rt.frame(0.0);
    assert!(rt.find("query-document-context-menu").is_some());
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.find("query-document-context-menu").is_none());
    secondary(&mut rt, dirty);
    rt.key(KeyEvent { key: Key::Text("must not enter".into()), mods: Mods::default() });
    rt.frame(0.0);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 42;", "keys cannot fall through a tab menu");
    let target = "connection-tab-context-item0";
    let (x, y) = rt.find(target).expect("visible Close item");
    rt.pointer_down(x, y); rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(rt.state.tabs.tabs().len(), 2, "cannot discard the edited draft");
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 42;");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.settle_all();
    rt.frame(0.0);
    secondary(&mut rt, clean);
    assert_eq!(rt.state.tabs.selected().unwrap().id, dirty, "right click does not select");
    let (x, y) = rt.find(target).expect("visible Close item");
    rt.pointer_down(x, y); rt.pointer_up(x, y);
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(rt.state.tabs.tabs().len(), 1);
    assert_eq!(rt.state.tabs.selected().unwrap().id, dirty);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 42;");
    assert!(rt.state.query.active_editor.sql.undo());
    assert!(rt.state.query.active_editor.sql.doc().is_empty());
    secondary(&mut rt, dirty);
    let (x, y) = rt.find(target).unwrap();
    rt.pointer_down(x, y); rt.pointer_up(x, y); rt.frame(0.0);
    assert_eq!(rt.state.tabs.tabs().len(), 1);
    assert!(rt.state.query.active_editor.sql.redo());
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 42;");
}

#[test]
fn mounted_context_close_ranges_keep_the_anchor_and_its_draft() {
    let mut rt = runtime();
    rt.state.workspace.connect("local").unwrap();
    let left = rt.state.open_query_tab("Left").unwrap();
    let anchor = rt.state.open_query_tab("Anchor").unwrap();
    rt.state.query.active_editor.sql.insert("SELECT 42;");
    let right = rt.state.open_query_tab("Right").unwrap();
    rt.frame(0.0);
    secondary(&mut rt, anchor);
    let (x, y) = rt.find("connection-tab-context-item2").expect("Close to the Right");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.settle_all();
    rt.frame(0.0);
    assert!(!rt.state.tabs.tabs().iter().any(|tab| tab.id == right));
    assert_eq!(rt.state.tabs.selected().unwrap().id, anchor);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 42;");

    secondary(&mut rt, anchor);
    let (x, y) = rt.find("connection-tab-context-item1").expect("Close Others");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.settle_all();
    rt.frame(0.0);
    assert!(!rt.state.tabs.tabs().iter().any(|tab| tab.id == left));
    assert_eq!(rt.state.tabs.tabs().len(), 1);
    assert_eq!(rt.state.tabs.selected().unwrap().id, anchor);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 42;");
}
