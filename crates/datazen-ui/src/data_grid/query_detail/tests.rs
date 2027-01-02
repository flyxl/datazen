use super::*;
use crate::{
    components::data_table::detail_panel::OwnedValue,
    data_grid::{DataGrid, FindQuery},
    state_def::QueryResultTab,
    types::Section,
};

fn fixture() -> AppState {
    let mut state = AppState::default();
    state.active = Section::Workspace;
    let editor = state.open_query_tab("Query").unwrap();
    state.query.query_detail_open = true;
    let columns = ["alias", "alias", "nil", "blank", "missing"]
        .map(str::to_owned)
        .to_vec();
    let mut grid = DataGrid::new();
    grid.load_page_owned(datazen_ui_api::TablePage::read_only_query_result(
        columns,
        vec![
            ["wrong first", "wrong second", "value", "x", "present"]
                .map(str::to_owned)
                .to_vec(),
            ["right first", "right second", "", ""]
                .map(str::to_owned)
                .to_vec(),
        ],
    ));
    grid.set_result_nulls(vec![vec![false; 5], vec![false, false, true, false]]);
    grid.set_query_column_types(vec!["TEXT".to_owned(); 5]);
    grid.set_result_row_filter(&FindQuery {
        needle: "right first".to_owned(),
        ..Default::default()
    });
    grid.select(0, 0);
    state.query.active_editor.results.tabs.push(QueryResultTab {
        id: 7,
        generation: Some(4),
        owner_editor_tab: Some(editor),
        ..Default::default()
    });
    state.query.active_editor.results.selected = Some(7);
    state.query.active_editor.results.grid = Some(grid);
    state
}

#[test]
fn filtered_result_uses_original_row_and_duplicate_alias_ordinals() {
    let state = fixture();
    let current = owner(&state).unwrap();
    let fields = fields(&state, current).unwrap();
    assert_eq!(fields.len(), 5);
    assert_eq!((fields[0].raw, fields[0].name), (0, "alias"));
    assert_eq!((fields[1].raw, fields[1].name), (1, "alias"));
    assert!(matches!(fields[0].value, OwnedValue::Scalar("right first")));
    assert!(matches!(
        fields[1].value,
        OwnedValue::Scalar("right second")
    ));
    assert!(matches!(fields[2].value, OwnedValue::Null));
    assert!(matches!(fields[3].value, OwnedValue::Scalar("")));
    assert!(matches!(fields[4].value, OwnedValue::Unavailable));
    assert!(fields.iter().all(|field| !field.quick_look && !field.editable_text));
}

#[test]
fn result_switch_and_reset_reject_stale_search_owner() {
    let mut state = fixture();
    let current = owner(&state).unwrap();
    panel_input(&mut state, current).query = rune::TextEdit::new("alias");
    assert_eq!(state.query.active_editor.results.detail.panel.query_text(), "alias");
    state.query.active_editor.results.tabs.push(QueryResultTab {
        id: 8,
        generation: Some(5),
        ..Default::default()
    });
    assert!(state.query.active_editor.results.select(8));
    let next = owner(&state).unwrap();
    assert_ne!(current, next);
    assert!(state.query.active_editor.results.detail.panel.query_text().is_empty());
    panel_input(&mut state, current).query = rune::TextEdit::new("stale");
    assert!(state.query.active_editor.results.detail.panel.query_text().is_empty());
    assert_ne!(current.search_scope(), next.search_scope());
    assert!(state.query.active_editor.results.select(7));
    let reopened = owner(&state).unwrap();
    assert_ne!(current, reopened);
    assert!(state.query.active_editor.results.detail.panel.query_text().is_empty());
    let grid = state.query.active_editor.results.grid.as_mut().unwrap();
    assert_eq!(grid.total_rows(), 2);
    grid.select(1, 0);
    assert!(fields(&state, reopened).is_some());
    state.query.active_editor.results.detail.reset();
    assert_ne!(owner(&state), Some(reopened));
}

#[test]
fn missing_selection_or_wrong_editor_does_not_show_other_result() {
    let mut state = fixture();
    let current = owner(&state).unwrap();
    assert!(owns_result_reason(&state));
    state.query.active_editor.results.selected_mut().unwrap().owner_editor_tab = Some(current.editor + 100);
    assert!(owner(&state).is_none());
    assert!(!owns_result_reason(&state));
    state.query.active_editor.results.selected_mut().unwrap().owner_editor_tab = Some(current.editor);
    state.query.active_editor.results.grid.as_mut().unwrap().clear_selection();
    assert!(fields(&state, current).is_none());
    assert!(!owns_result_reason(&state));
    state.query.query_detail_open = false;
    assert!(owner(&state).is_none());
    assert!(!owns_result_reason(&state));
}

#[test]
fn parked_editor_results_and_detail_input_do_not_cross_owners() {
    let mut state = fixture();
    let first = owner(&state).unwrap();
    panel_input(&mut state, first).query = rune::TextEdit::new("first search");
    let next_editor = state.open_query_tab("Other").unwrap();
    let next = owner(&state).unwrap();
    assert_eq!(next.editor, next_editor);
    assert_ne!(first, next);
    assert!(fields(&state, next).is_none());
    panel_input(&mut state, first).query = rune::TextEdit::new("stale");
    assert!(state.query.active_editor.results.detail.panel.query_text().is_empty());
    assert!(state.select_tab(first.editor));
    let restored = owner(&state).unwrap();
    assert_eq!(restored.result, first.result);
    assert_ne!(restored, first);
    assert!(state.query.active_editor.results.detail.panel.query_text().is_empty());
    let grid = state.query.active_editor.results.grid.as_mut().unwrap();
    assert_eq!(grid.total_rows(), 2);
    grid.select(1, 0);
    let values = fields(&state, restored).unwrap();
    assert!(matches!(values[0].value, OwnedValue::Scalar("right first")));
}

#[test]
fn legacy_missing_null_mask_never_invents_an_empty_string() {
    let mut state = fixture();
    let current = owner(&state).unwrap();
    state
        .query.active_editor.results
        .grid
        .as_mut()
        .unwrap()
        .set_result_nulls(Vec::new());
    let values = fields(&state, current).unwrap();
    assert!(matches!(values[0].value, OwnedValue::Scalar("right first")));
    assert!(matches!(values[2].value, OwnedValue::Unavailable));
    assert!(matches!(values[3].value, OwnedValue::Unavailable));
    assert!(matches!(values[4].value, OwnedValue::Unavailable));
}
