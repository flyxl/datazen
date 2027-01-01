//! Create-table draft guards: the discard confirmation and the tab
//! close guard share one decision at a time.

use super::*;
use crate::structure_editor::draft_defaults::{
    default_create_columns, empty_column_draft, empty_index_draft,
};
use crate::structure_editor::StructureEditorUiConfig;
use datazen_ui_api::TabKind;

fn draft_with(name: &str) -> StructureEditorVm {
    StructureEditorVm {
        table_name: name.to_owned(),
        ..Default::default()
    }
}

fn editor_config() -> StructureEditorUiConfig {
    StructureEditorUiConfig {
        enabled: Some(true),
        default_column_type: "INTEGER".into(),
    }
}

#[test]
fn a_pristine_draft_has_no_content() {
    let mut vm = StructureEditorVm::default();
    vm.columns = default_create_columns(&editor_config());
    assert!(!draft_has_content(&vm));
}

#[test]
fn named_extra_renamed_and_indexed_drafts_all_count() {
    let mut vm = StructureEditorVm::default();
    vm.table_name = "orders".into();
    assert!(draft_has_content(&vm), "a table name is content");
    vm.table_name.clear();
    let mut renamed = empty_column_draft("INTEGER");
    renamed.name = "user_id".into();
    vm.columns = vec![renamed];
    assert!(draft_has_content(&vm), "a renamed primary key is content");
    vm.columns = vec![empty_column_draft("INTEGER"), empty_column_draft("INTEGER")];
    vm.columns[0].name = "id".into();
    vm.columns[1].name = "amount".into();
    assert!(draft_has_content(&vm), "a filled second column is content");
    vm.columns[1].name.clear();
    assert!(!draft_has_content(&vm), "the untouched editor stays pristine");
    vm.columns[0].name = "id".into();
    vm.indexes = vec![empty_index_draft("")];
    assert!(draft_has_content(&vm), "an index is content");
}

#[test]
fn cancel_with_content_asks_before_discarding() {
    let mut state = crate::state_def::AppState::default();
    let tab = state.tabs.open(TabKind::Object, "New Table").expect("tab opens");
    state.create_table.tab = Some(tab);
    state.create_table.draft = draft_with("customer_notes");

    action(&mut state, StructureEditorAction::Cancel);
    assert!(
        state.create_table.confirm.is_open(),
        "a dirty draft asks before closing"
    );
    assert!(
        state.tabs.get(tab).is_some(),
        "cancel alone no longer closes the tab"
    );

    // Keep editing: the request resolves false and the tab survives.
    let keep = state.create_table.confirm.pending_id;
    resolve_table_draft_confirmation(&mut state, keep, false, &mut Tx::default());
    assert!(state.tabs.get(tab).is_some());

    // A stale answer from the first request can never fire again.
    resolve_table_draft_confirmation(&mut state, keep, true, &mut Tx::default());
    assert!(state.tabs.get(tab).is_some());

    // Discarding resolves true and closes the tab.
    action(&mut state, StructureEditorAction::Cancel);
    let discard = state.create_table.confirm.pending_id;
    resolve_table_draft_confirmation(&mut state, discard, true, &mut Tx::default());
    assert!(
        state.tabs.get(tab).is_none(),
        "discard closes the tab"
    );
    assert!(state.create_table.confirm.pending.is_none());
}

#[test]
fn a_fresh_editor_tab_closes_without_asking() {
    let mut state = crate::state_def::AppState::default();
    let tab = state.tabs.open(TabKind::Object, "New Table").expect("tab opens");
    state.create_table.tab = Some(tab);
    state.create_table.draft = StructureEditorVm::default();

    action(&mut state, StructureEditorAction::Cancel);
    assert!(!state.create_table.confirm.is_open());
    assert!(
        state.tabs.get(tab).is_none(),
        "a pristine draft closes outright"
    );
}

#[test]
fn the_tab_strip_close_guards_the_same_draft() {
    let mut state = crate::state_def::AppState::default();
    let tab = state.tabs.open(TabKind::Object, "New Table").expect("tab opens");
    state.create_table.tab = Some(tab);
    state.create_table.draft = draft_with("customer_notes");

    assert!(
        state.maybe_confirm_tab_close(tab, None),
        "the strip's close defers to the confirmation"
    );
    assert!(state.create_table.confirm.is_open());
    assert!(state.tabs.get(tab).is_some());

    // A repeat close while the request is pending still defers.
    assert!(state.maybe_confirm_tab_close(tab, None));

    // Resolving to keep leaves the tab open and the next close asks again.
    let id = state.create_table.confirm.pending_id;
    state.create_table.confirm.answer(id, false);
    assert!(state.tabs.get(tab).is_some());
    assert!(state.maybe_confirm_tab_close(tab, None));
}
