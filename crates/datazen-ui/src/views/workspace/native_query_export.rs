//! Export the selected result through the shared grid export dialog. The selected result, not editor text or live session,
//! owns both the published data reference and all asynchronous feedback.
use crate::components::{
    connection::batch_export_dialog::DataExportCapability,
    data_table::{
        data_export_dialog::{
            DataExportColumn, DataExportDialog, DataExportRequest, DataExportStatus,
        },
        data_export_dialog_options::ExportScope,
    },
};
use crate::i18n::t;
use crate::state_def::{AppState, NativeQueryExportStatus, QueryResultTab};
use crate::types::ResultView;
use crate::ui::kit::kit;
use datazen_ui_api::{AdapterJob, NativeQueryExportRequest};
use rune::tok::{self, type_};
use rune::{text, El, FileDialogOptions, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize};

fn active(state: &AppState) -> Option<&QueryResultTab> {
    let id = state.selected_query_result?;
    let tab = state.query_result_tabs.iter().find(|tab| tab.id == id)?;
    tab.artifact.is_some().then_some(tab)
}

pub(super) fn trigger(state: &AppState, dark: bool) -> Option<El> {
    if state.effective_result_view() != ResultView::Table {
        return None;
    }
    let tab = active(state).filter(|tab| {
        tab.artifact
            .as_ref()
            .is_some_and(|source| source.row_count > 0)
    })?;
    let id = tab.id;
    let busy = tab
        .export_status
        .as_ref()
        .is_some_and(NativeQueryExportStatus::busy);
    let label = t("export.export");
    let open = move |state: &mut AppState, _: &mut Tx| {
        if state.selected_query_result == Some(id)
            && state.active == crate::Section::Workspace
            && super::query_selected(state)
        {
            open_dialog(state, id);
        }
    };
    let control = Button::new(label)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .icon(&crate::icons::ICON_DOWNLOAD)
        .disabled(busy)
        .build(kit(dark))
        .key("data-table-export")
        .help(label);
    Some(if busy {
        control
    } else {
        crate::ui::dialog::focused_enter(
            control.on_press_tx(open),
            "data-table-export".into(),
            open,
        )
    })
}

pub(super) fn status(state: &AppState, theme: tok::Theme) -> Option<El> {
    let (key, message) = match active(state)?.export_status.as_ref()? {
        NativeQueryExportStatus::ChoosingFile => return None,
        NativeQueryExportStatus::Saving => ("query-csv-saving", t("export.exporting").to_owned()),
        NativeQueryExportStatus::Saved => ("query-csv-saved", t("export.success").to_owned()),
        NativeQueryExportStatus::Cancelled => {
            ("query-csv-cancelled", "No file was written.".to_owned())
        }
        NativeQueryExportStatus::Failed(error) => ("query-csv-error", error.clone()),
    };
    Some(
        text(message)
            .key(key)
            .role("status")
            .font(type_::LABEL)
            .color(theme.text_secondary),
    )
}

fn result_columns(
    names: &[String],
    grid: Option<&crate::data_grid::DataGrid>,
) -> Vec<DataExportColumn> {
    let mut counts = std::collections::HashMap::new();
    for name in names {
        *counts.entry(name.as_str()).or_insert(0usize) += 1;
    }
    // Keep existing unique-name control keys, but reserve a namespace for
    // duplicate slots that cannot equal any literal SQL alias on this result.
    names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let mut column = DataExportColumn::new(name.clone());
            if counts.get(name.as_str()).copied().unwrap_or(0) > 1 {
                let mut key = format!("query-slot-{index}");
                let mut disambiguator = 0usize;
                while counts.contains_key(key.as_str()) {
                    disambiguator += 1;
                    key = format!("query-slot-{index}-{disambiguator}");
                }
                column = column.with_picker_identity(key, index + 1);
            }
            if let Some(label) = grid.and_then(|grid| grid.query_column_type(index as u32)) {
                column = column.with_type(label);
            }
            column
        })
        .collect()
}

fn open_dialog(state: &mut AppState, id: u32) {
    let Some(source) = active(state).and_then(|tab| tab.artifact.as_ref()) else {
        return;
    };
    let grid = state.result_grid.as_ref();
    let columns = result_columns(&source.columns, grid);
    let selected = grid.and_then(|grid| grid.selected_row());
    let row_count = grid.map_or(source.row_count as usize, |grid| grid.rows as usize);
    let form = &mut state.query_export_form;
    form.open = true;
    form.open_epoch = form.open_epoch.wrapping_add(1);
    form.table_name = "query_result".into();
    form.capability = DataExportCapability::LoadedOnly;
    form.rows_len = row_count;
    form.selected_rows_len = usize::from(selected.is_some());
    form.columns = columns;
    form.reset_on_open();
    state.query_export_dialog = Some(id);
}

pub(crate) fn refocus_failed_export(
    state: &AppState,
    delivery: &datazen_ui_api::AdapterDelivery,
    tx: &mut Tx,
) {
    let datazen_ui_api::AdapterDelivery::NativeQueryExportSaved {
        result_id,
        result: Err(_),
    } = delivery
    else {
        return;
    };
    if state.query_export_dialog == Some(*result_id)
        && active(state).is_some_and(|tab| {
            tab.id == *result_id
                && matches!(tab.export_status, Some(NativeQueryExportStatus::Saving))
        })
    {
        tx.return_focus("data-export-dialog-footer-export", true);
    }
}

pub(crate) fn finish(state: &mut AppState, id: u32, result: Result<(), String>) {
    let Some(tab) = state.retained_query_result_mut(id) else {
        return;
    };
    if !matches!(tab.export_status, Some(NativeQueryExportStatus::Saving)) {
        return;
    }
    tab.export_status = Some(match &result {
        Ok(()) => NativeQueryExportStatus::Saved,
        Err(error) => NativeQueryExportStatus::Failed(error.clone()),
    });
    if state.query_export_dialog == Some(id) {
        let form = &mut state.query_export_form;
        match result {
            Ok(()) => form.status = DataExportStatus::Success,
            Err(error) => {
                form.status = DataExportStatus::Form;
                form.error = Some(error);
            }
        }
    }
}

pub(super) fn dialog(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(tab) = active(state).filter(|tab| state.query_export_dialog == Some(tab.id)) else {
        return;
    };
    let id = tab.id;
    DataExportDialog::new("data-export-dialog", &state.query_export_form)
        .on_close_tx(close)
        .on_scope_change(|state, scope| {
            state.query_export_form.scope = scope;
            state.query_export_form.scope_open = false;
        })
        .on_scope_open(|state| {
            let form = &mut state.query_export_form;
            form.scope_open = !form.scope_open;
            form.format_open = false;
        })
        .on_scope_close(|state| state.query_export_form.scope_open = false)
        .on_format_change(|state, format| {
            state.query_export_form.format = format;
            state.query_export_form.format_open = false;
        })
        .on_format_open(|state| {
            let form = &mut state.query_export_form;
            form.format_open = !form.format_open;
            form.scope_open = false;
        })
        .on_format_close(|state| state.query_export_form.format_open = false)
        .picker_is_selected(|state, name| {
            state
                .query_export_form
                .selected_cols
                .iter()
                .any(|col| col == name)
        })
        .picker_on_toggle(|state, name| {
            let columns = &mut state.query_export_form.selected_cols;
            if let Some(index) = columns.iter().position(|col| col == &name) {
                columns.remove(index);
            } else {
                columns.push(name.into());
            }
        })
        .picker_on_select_all(select_all_columns)
        .picker_on_clear_all(|state| state.query_export_form.selected_cols.clear())
        .picker_on_reset_default(select_all_columns)
        .on_export_tx(move |state, tx, request| choose_path(state, tx, id, request))
        .build(state, dark, layer);
}

fn select_all_columns(state: &mut AppState) {
    let form = &mut state.query_export_form;
    form.selected_cols = form
        .columns
        .iter()
        .map(|column| column.selection_key().to_owned())
        .collect();
}

fn close(state: &mut AppState, tx: &mut Tx) {
    state.query_export_dialog = None;
    tx.return_focus("data-table-export", tx.by_keys() || tx.focus_visible());
}

fn choose_path(state: &mut AppState, tx: &mut Tx, id: u32, options: DataExportRequest) {
    if state.query_export_dialog != Some(id)
        || state.selected_query_result != Some(id)
        || state.query_export_form.export_disabled()
    {
        return;
    }
    let Some(tab) = state.query_result_tabs.iter_mut().find(|tab| tab.id == id) else {
        return;
    };
    let Some(source) = tab.artifact.clone() else {
        return;
    };
    let columns = options.column_indices;
    if columns.is_empty()
        || columns != state.query_export_form.selected_column_indices()
        || options.columns.len() != columns.len()
        || !columns
            .iter()
            .zip(&options.columns)
            .all(|(&index, header)| source.columns.get(index) == Some(header))
    {
        return;
    }
    let rows = match options.scope {
        ExportScope::CurrentPage => state
            .result_grid
            .as_ref()
            .and_then(|grid| grid.result_row_filter())
            .map(<[usize]>::to_vec),
        ExportScope::Selected => {
            let Some(row) = state
                .result_grid
                .as_ref()
                .and_then(|grid| grid.selected_row().map(|row| grid.original_row(row)))
            else {
                return;
            };
            Some(vec![row])
        }
        _ => return,
    };
    let request = NativeQueryExportRequest {
        source,
        columns,
        rows,
        format: options.format,
        database_type: state
            .desktop_connection
            .as_ref()
            .zip(state.desktop_connections.as_ref())
            .and_then(|(id, profiles)| profiles.iter().find(|profile| &profile.id == id))
            .map(|profile| profile.engine.clone()),
    };
    state.query_export_form.status = DataExportStatus::Exporting;
    state.query_export_form.error = None;
    tab.export_status = Some(NativeQueryExportStatus::ChoosingFile);
    let extension = options.format.file_extension();
    let picker = FileDialogOptions {
        title: t("export.export").to_owned(),
        file_name: Some(format!("query_result.{extension}")),
        ..Default::default()
    }
    .filter(options.format.label(), &[extension]);
    tx.save_file(picker, move |state: &mut AppState, response, tx| {
        let Some(index) = state.query_result_tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        if state.query_export_dialog != Some(id) || state.selected_query_result != Some(id) {
            state.query_result_tabs[index].export_status = None;
            return;
        }
        let error = match response {
            Ok(Some(destination))
                if state.desktop.begin_job(AdapterJob::SaveNativeQueryExport {
                    result_id: id,
                    request,
                    destination: destination.clone(),
                }) =>
            {
                state.query_result_tabs[index].export_status =
                    Some(NativeQueryExportStatus::Saving);
                return;
            }
            Ok(Some(_)) => "The native result export did not start.",
            Ok(None) => {
                state.query_result_tabs[index].export_status =
                    Some(NativeQueryExportStatus::Cancelled);
                state.query_export_form.status = DataExportStatus::Form;
                tx.return_focus("data-export-dialog-footer-export", true);
                return;
            }
            Err(_) => "The file picker was unavailable.",
        };
        state.query_result_tabs[index].export_status =
            Some(NativeQueryExportStatus::Failed(error.into()));
        state.query_export_form.status = DataExportStatus::Form;
        state.query_export_form.error = Some(error.into());
        tx.return_focus("data-export-dialog-footer-export", true);
    });
}

#[cfg(test)]
mod column_tests {
    use super::*;
    use crate::components::data_table::data_export_dialog::DataExportVm;

    #[test]
    fn duplicate_query_aliases_keep_independent_ordinals_with_literal_key_collisions() {
        let names = ["repeated", "repeated", "query-slot-0", "query-slot-0-1"].map(str::to_owned);
        let mut form = DataExportVm {
            columns: result_columns(&names, None),
            ..Default::default()
        };
        form.reset_on_open();
        assert_eq!(form.selected_column_indices(), [0, 1, 2, 3]);
        assert_eq!(form.selected_column_names(), names);
        assert_eq!(form.columns[0].selection_key(), "query-slot-0-2");
        assert_eq!(form.columns[2].selection_key(), "query-slot-0");
        assert_eq!(form.columns[3].selection_key(), "query-slot-0-1");

        form.selected_cols = vec![form.columns[1].selection_key().to_owned()];
        assert_eq!(form.selected_column_indices(), [1]);
        assert_eq!(form.selected_column_names(), ["repeated"]);
        form.reset_on_open();
        assert_eq!(form.selected_column_indices(), [0, 1, 2, 3]);
    }
}
