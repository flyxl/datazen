use std::rc::Rc;

use datazen_ui_api::{
    native_transfer::TransferCatalog, native_transfer_scope::SourceSelectionReview,
};
use rune::{col, El};

use crate::{
    i18n::t,
    native_transfer_source::SourceDraft,
    state_def::AppState,
    ui::kit::kit,
    views::data_transfer::{
        recordset_editor::{RecordsetEditor, RecordsetEditorVm},
        source_filter_editor::{SourceFilterEditor, ValueDrafts},
    },
};

pub(super) fn view(
    state: &AppState,
    table: &str,
    catalog: &TransferCatalog,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    let transfer = &state.native_transfer;
    let empty = SourceDraft::default();
    let draft = transfer.source_selections.get(table).unwrap_or(&empty);
    let filter = source_filter_editor(catalog.columns.clone(), draft, current)
        .disabled(transfer.busy())
        .build_inner(dark, kit(dark), layer);
    let keys = catalog.primary_keys.clone();
    let vm = RecordsetEditorVm {
        columns: catalog.columns.clone(),
        source_column_types: Vec::new(),
        primary_keys: keys.clone(),
        recordset: draft.recordset_snapshot(),
        order_select_open: draft.range.order_open,
        disabled: transfer.busy(),
    };
    let (range, overlays) = RecordsetEditor::<AppState>::new(vm)
        .start_edit(&draft.range.start_edit)
        .end_edit(&draft.range.end_edit)
        .limit_edit(&draft.range.limit_edit)
        .tuple_start_edits(&draft.range.tuple_start_edits)
        .tuple_end_edits(&draft.range.tuple_end_edits)
        .on_start_edit(|state| &mut current(state).range.start_edit)
        .on_end_edit(|state| &mut current(state).range.end_edit)
        .on_limit_edit(|state| &mut current(state).range.limit_edit)
        .on_tuple_start_edit(|state, index| &mut current(state).range.tuple_start_edits[index])
        .on_tuple_end_edit(|state, index| &mut current(state).range.tuple_end_edits[index])
        .on_toggle_order(|state| {
            let range = &mut current(state).range;
            range.order_open = !range.order_open;
        })
        .on_close_order(|state| current(state).range.order_open = false)
        .on_change(move |state, range| current(state).set_recordset(range, &keys))
        .build_inner(dark);
    layer.extend(overlays);
    crate::ui::layout::stack(format!("data-transfer-source-scope-{table}"), 12.0)
        .child(range)
        .child(filter)
}

/// Bind the shared filter component to the caller's existing source draft owner.
pub(super) fn source_filter_editor(
    columns: Vec<String>,
    draft: &SourceDraft,
    bind: impl for<'a> Fn(&'a mut AppState) -> &'a mut SourceDraft + Clone + 'static,
) -> SourceFilterEditor<AppState> {
    let edit = bind.clone();
    let toggle = bind.clone();
    let close = bind.clone();
    SourceFilterEditor::new(columns, draft.filter_snapshot())
        .open(draft.filter_select)
        .value_drafts(ValueDrafts {
            edits: draft.filter_edits.clone(),
            bind: Rc::new(move |state, index| &mut edit(state).filter_edits[index]),
        })
        .on_toggle(move |state, slot| {
            let draft = toggle(state);
            draft.filter_select = (draft.filter_select != Some(slot)).then_some(slot);
        })
        .on_close(move |state| close(state).filter_select = None)
        .on_change(move |state, filter| bind(state).set_filter(filter))
}

pub(super) fn preview_details(scope: &SourceSelectionReview, dark: bool) -> El {
    let k = kit(dark);
    let details = [
        (&scope.predicate, "transfer.sourceFilterPreview"),
        (&scope.recordset, "transfer.recordsetPreview"),
    ];
    col()
        .gap(4.0)
        .children(details.into_iter().filter_map(|(value, label)| {
            value.as_deref().map(|value| {
                crate::ui::typography::caption(k, format!("{}: {value}", t(label))).wrap()
            })
        }))
}

fn current(state: &mut AppState) -> &mut SourceDraft {
    let draft = &mut state.native_transfer;
    let table = draft
        .source
        .catalog
        .as_ref()
        .and_then(|catalog| catalog.choice.table.clone())
        .unwrap_or_default();
    draft.source_selections.entry(table).or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{
        native_data_sync::{TableEditorMetadata, TablePair},
        native_transfer::TransferChoice,
    };
    use rune::{Cx, Env, Key, KeyEvent, Runtime};

    const ADD: &str = "data-transfer-source-filter-add";
    const VALUE: &str = "data-transfer-source-filter-row-0-value";
    const COLUMN: &str = "data-transfer-source-filter-row-0-column-trigger";
    const REMOVE: &str = "data-transfer-source-filter-row-0-remove";

    fn fixture(busy: bool) -> AppState {
        let mut state = AppState::default();
        state
            .native_transfer
            .source
            .install_import_catalog(Some(TransferCatalog {
                choice: TransferChoice {
                    requested_scope: None,
                    connection_id: "fixture".into(),
                    table: Some("transfer_table".into()),
                },
                tables: vec!["transfer_table".into(), "sync_table".into()],
                columns: vec!["id".into(), "note".into()],
                primary_keys: vec!["id".into()],
                column_types: Vec::new(),
                identity: "fixture".into(),
                read_only: false,
                sql_scope: None,
                scope_databases: Vec::new(),
                scope_schemas: Vec::new(),
            }));
        state.native_transfer.formal_sync.scope_metadata = Some(TableEditorMetadata {
            table: TablePair {
                source_table: "sync_table".into(),
                target_table: "target_table".into(),
            },
            columns: vec!["id".into(), "note".into()],
            primary_keys: vec!["id".into()],
        });
        state.native_transfer.running = busy;
        state
    }

    fn transfer(state: &AppState, _: &mut Cx<AppState>) -> El {
        let catalog = state.native_transfer.source.catalog.as_ref().unwrap();
        let mut layer = Vec::new();
        let root = view(
            state,
            catalog.choice.table.as_deref().unwrap(),
            catalog,
            false,
            &mut layer,
        );
        rune_kit::root(root, layer)
    }

    fn sync(state: &AppState, _: &mut Cx<AppState>) -> El {
        let metadata = state
            .native_transfer
            .formal_sync
            .scope_metadata
            .as_ref()
            .unwrap();
        let mut layer = Vec::new();
        let root = super::super::wizard_sync_scope::view(state, &metadata.table, false, &mut layer);
        rune_kit::root(root, layer)
    }

    fn frame(rt: &mut Runtime<AppState>) {
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn click(rt: &mut Runtime<AppState>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| {
            let keys: Vec<_> = rt
                .elements()
                .into_iter()
                .filter_map(|e| e.key)
                .filter(|key| key.contains("source-filter"))
                .collect();
            panic!("missing {key}; filter keys {keys:?}")
        });
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        frame(rt);
    }

    #[test]
    fn mounted_scope_filter_edits_only_the_transfer_or_sync_table_owner() {
        for (render, owner, other) in [
            (
                transfer as fn(&AppState, &mut Cx<AppState>) -> El,
                "transfer_table",
                "sync_table",
            ),
            (sync, "sync_table", "transfer_table"),
        ] {
            let mut rt = Runtime::new(
                fixture(false),
                render,
                (1280.0, 800.0),
                Env::new(false, 1.0),
            );
            frame(&mut rt);
            click(&mut rt, ADD);
            let draft = &rt.state.native_transfer.source_selections[owner];
            assert_eq!(draft.filter_edits.len(), 1);
            assert_eq!(draft.filter_snapshot().unwrap().filters[0].column, "id");

            click(&mut rt, COLUMN);
            assert!(rt.state.native_transfer.source_selections[owner]
                .filter_select
                .is_some());
            rt.key(KeyEvent::from(Key::Escape));
            frame(&mut rt);
            assert!(rt.state.native_transfer.source_selections[owner]
                .filter_select
                .is_none());

            click(&mut rt, VALUE);
            rt.key(KeyEvent::from(Key::Text("9007199254740993".into())));
            frame(&mut rt);
            assert_eq!(
                rt.state.native_transfer.source_selections[owner].filter_edits[0].text,
                "9007199254740993"
            );
            rt.key(KeyEvent::from(Key::Enter));
            frame(&mut rt);
            assert_eq!(
                rt.state.native_transfer.source_selections[owner]
                    .filter_snapshot()
                    .unwrap()
                    .filters[0]
                    .value,
                Some(serde_json::json!("9007199254740993"))
            );
            assert!(!rt
                .state
                .native_transfer
                .source_selections
                .contains_key(other));
            click(&mut rt, REMOVE);
            assert!(rt.state.native_transfer.source_selections[owner]
                .filter
                .is_none());
            assert!(rt.state.native_transfer.source_selections[owner]
                .filter_edits
                .is_empty());
            assert!(!rt
                .state
                .native_transfer
                .source_selections
                .contains_key(other));
        }
    }

    #[test]
    fn mounted_transfer_filter_stays_disabled_while_busy() {
        let mut rt = Runtime::new(
            fixture(true),
            transfer,
            (1280.0, 800.0),
            Env::new(false, 1.0),
        );
        frame(&mut rt);
        click(&mut rt, ADD);
        assert!(rt.state.native_transfer.source_selections.is_empty());
    }
}
