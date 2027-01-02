use super::*;

#[test]
fn park_and_restore_move_the_same_owned_active_payload() {
    let mut state = AppState::default();
    state.workspace.connect("local").unwrap();
    let tab = state.open_table_tab("customers").unwrap();
    state.table.active.grid.select(0, 1);
    state.table.active.grid.begin_edit();
    assert!(state.table.active.grid.is_editing());
    state.table.active.filter_editor = TextEdit::new("draft-filter-that-must-be-moved-not-cloned");
    let allocation = state.table.active.filter_editor.text.as_ptr();
    let owner = state.table.active.owner.as_ref().unwrap();
    assert_eq!(owner.tab, tab);
    let q = state.open_query_tab("SQL").unwrap();
    assert_ne!(tab, q);
    assert!(state.table.active.owner.is_none());
    let parked = &state.table.table_drafts.parked[&tab].active;
    assert_eq!(parked.owner.as_ref().unwrap().tab, tab);
    assert_eq!(parked.filter_editor.text.as_ptr(), allocation);
    assert!(parked.grid.is_editing());
    assert!(state.select_tab(tab));
    assert!(!state.table.table_drafts.contains(tab));
    assert_eq!(state.table.active.owner.as_ref().unwrap().tab, tab);
    assert_eq!(state.table.active.filter_editor.text.as_ptr(), allocation);
    assert!(state.table.active.grid.is_editing());
}
