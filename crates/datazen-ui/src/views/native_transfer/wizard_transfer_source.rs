use std::rc::Rc;

use datazen_ui_api::{
    native_transfer::TransferCatalog, native_transfer_scope::SourceSelectionReview,
};
use rune::{col, text, El};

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
    let filter =
        SourceFilterEditor::<AppState>::new(catalog.columns.clone(), draft.filter_snapshot())
            .open(draft.filter_select)
            .disabled(transfer.busy())
            .value_drafts(ValueDrafts {
                edits: draft.filter_edits.clone(),
                bind: Rc::new(|state, index| &mut current(state).filter_edits[index]),
            })
            .on_toggle(|state, slot| {
                let draft = current(state);
                draft.filter_select = (draft.filter_select != Some(slot)).then_some(slot);
            })
            .on_close(|state| current(state).filter_select = None)
            .on_change(|state, filter| current(state).set_filter(filter))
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
    col()
        .key(format!("data-transfer-source-scope-{table}"))
        .w_full()
        .gap(12.0)
        .child(range)
        .child(filter)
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
                text(format!("{}: {value}", t(label)))
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_muted)
                    .wrap()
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
