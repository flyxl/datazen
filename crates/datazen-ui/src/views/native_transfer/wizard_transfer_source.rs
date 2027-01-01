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
mod tests;
