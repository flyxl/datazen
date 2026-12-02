use std::rc::Rc;

use datazen_ui_api::native_data_sync::TablePair;
use rune::{El, col, text};

use crate::{
    i18n::t,
    native_transfer_source::SourceDraft,
    state_def::AppState,
    ui::kit::kit,
    views::{
        data_sync::recordset_editor::{BoundName, SyncRecordsetEditor, SyncRecordsetEditorVm},
        data_transfer::source_filter_editor::{SourceFilterEditor, ValueDrafts},
    },
};

pub(super) fn view(state: &AppState, table: &TablePair, dark: bool, layer: &mut Vec<El>) -> El {
    let native = &state.native_transfer;
    let form = &native.formal_sync;
    let k = kit(dark);
    let Some(metadata) = form
        .scope_metadata
        .as_ref()
        .filter(|metadata| metadata.table == *table)
    else {
        return text(
            form.error
                .as_deref()
                .unwrap_or_else(|| t("sync.inspecting")),
        )
        .key("data-sync-scope-status")
        .font(k.ty.text_xsmall)
        .color(k.c.text_muted)
        .wrap();
    };
    let empty = SourceDraft::default();
    let draft = native
        .source_selections
        .get(&table.source_table)
        .unwrap_or(&empty);
    let table: Rc<str> = Rc::from(table.source_table.as_str());
    let keys = metadata.primary_keys.clone();
    let range = SyncRecordsetEditor::<AppState>::new(SyncRecordsetEditorVm {
        primary_keys: keys.clone(),
        recordset: draft.recordset_snapshot(),
        order_select_open: draft.range.order_open,
        limit_error: state.formal_sync_scope(&table).is_err(),
    })
    .draft_edits(&draft.range)
    .bind_start({
        let table = table.clone();
        move |state| &mut scope(state, &table).range.start_edit
    })
    .bind_end({
        let table = table.clone();
        move |state| &mut scope(state, &table).range.end_edit
    })
    .bind_limit({
        let table = table.clone();
        move |state| &mut scope(state, &table).range.limit_edit
    })
    .bind_tuple({
        let table = table.clone();
        move |state, bound, index| {
            let range = &mut scope(state, &table).range;
            match bound {
                BoundName::Start => &mut range.tuple_start_edits[index],
                BoundName::End => &mut range.tuple_end_edits[index],
            }
        }
    })
    .on_toggle_order({
        let table = table.clone();
        move |state| {
            let range = &mut scope(state, &table).range;
            range.order_open = !range.order_open;
        }
    })
    .on_close_order({
        let table = table.clone();
        move |state| scope(state, &table).range.order_open = false
    })
    .on_change({
        let table = table.clone();
        move |state, recordset| scope(state, &table).set_recordset(recordset, &keys)
    })
    .build_inner(dark, &k, layer);
    let filter =
        SourceFilterEditor::<AppState>::new(metadata.columns.clone(), draft.filter_snapshot())
            .open(draft.filter_select)
            .value_drafts(ValueDrafts {
                edits: draft.filter_edits.clone(),
                bind: Rc::new({
                    let table = table.clone();
                    move |state, index| &mut scope(state, &table).filter_edits[index]
                }),
            })
            .on_toggle({
                let table = table.clone();
                move |state, slot| {
                    let draft = scope(state, &table);
                    draft.filter_select = (draft.filter_select != Some(slot)).then_some(slot);
                }
            })
            .on_close({
                let table = table.clone();
                move |state| scope(state, &table).filter_select = None
            })
            .on_change({
                let table = table.clone();
                move |state, filter| scope(state, &table).set_filter(filter)
            })
            .build_inner(dark, &k, layer);
    col()
        .key(format!("data-sync-table-scope-{table}"))
        .w_full()
        .gap(8.0)
        .child(range)
        .child(filter)
}

fn scope<'a>(state: &'a mut AppState, table: &str) -> &'a mut SourceDraft {
    state
        .native_transfer
        .source_selections
        .entry(table.to_owned())
        .or_default()
}
