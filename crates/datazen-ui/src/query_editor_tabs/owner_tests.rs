use super::*;

#[test]
fn query_editor_draft_moves_as_one_owner_and_claim_follows_originating_editor() {
    let mut state = AppState::default();
    state.workspace.connect("local").unwrap();
    let first = state.open_query_tab("First").unwrap();
    state.query.active_editor.sql = SqlEditor::from_doc("select 17");
    state
        .query
        .active_editor
        .bind_param_edits
        .insert("parameter".into(), rune::TextEdit::new("same owned value"));
    let scroll = state.query.active_editor.scroll.clone();
    let allocation = state.query.active_editor.bind_param_edits["parameter"]
        .text
        .as_ptr();
    state.load_result_page(vec!["value".into()], vec![vec!["17".into()]]);
    let generation = state.next_query_generation();
    state.bind_query_result_delivery(generation);
    let claim = state.query_result_delivery_slot(generation).unwrap();
    assert!(matches!(claim, ResultSlot::Editor(id) if id == first));

    let second = state.open_query_tab("Second").unwrap();
    assert_ne!(first, second);
    let parked = &state.query.query_editor_tabs.parked[&first];
    assert_eq!(parked.owner, Some(first));
    assert_eq!(parked.sql.doc(), "select 17");
    assert!(Rc::ptr_eq(&parked.scroll, &scroll));
    assert_eq!(
        parked.bind_param_edits["parameter"].text.as_ptr(),
        allocation
    );
    assert!(state.query.active_editor.results.grid.is_none());
    let (session, _) = state.query.result_slot(claim).unwrap();
    session.notice = Some("originating editor received its receipt".into());
    assert!(state.query_result_delivery_slot(generation).is_none());
    assert!(state.query.active_editor.results.notice.is_none());

    assert!(state.select_tab(first));
    assert_eq!(state.query.active_editor.owner, Some(first));
    assert!(!state.query.query_editor_tabs.parked.contains_key(&first));
    assert!(Rc::ptr_eq(&state.query.active_editor.scroll, &scroll));
    assert_eq!(
        state.query.active_editor.bind_param_edits["parameter"]
            .text
            .as_ptr(),
        allocation
    );
    assert_eq!(state.query.active_editor.sql.doc(), "select 17");
    assert_eq!(
        state
            .query
            .active_editor
            .results
            .grid
            .as_ref()
            .unwrap()
            .cell(0, 0),
        "17"
    );
    assert_eq!(
        state.query.active_editor.results.notice.as_deref(),
        Some("originating editor received its receipt")
    );
}
