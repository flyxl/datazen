//! The shared Data Export dialog, mounted from a real table grid or its row detail.
use crate::ui::button::KeyedButton;
use std::{
    sync::{atomic::Ordering, mpsc::TryRecvError},
    time::Duration,
};

use datazen_ui_api::{
    native_batch_export::{Job, Outcome},
    native_grid_export::{Page, Request, Scope},
    NativeTableRowCount,
};
use rune::{El, FileDialogOptions, Tx};
use rune_kit::ButtonVariant;

use crate::{
    components::{
        connection::batch_export_dialog::DataExportCapability,
        data_table::{
            data_export_dialog::{
                DataExportColumn, DataExportDialog, DataExportRequest, DataExportStatus,
                DataExportVm,
            },
            data_export_dialog_options::ExportScope,
        },
    },
    i18n::t,
    ui::{dialog::on_activate, kit::kit},
    AppState, Section,
};

const DIALOG: &str = "data-export-dialog";
const FOOTER_EXPORT: &str = "data-export-dialog-footer-export";
const FOOTER_CLOSE: &str = "data-export-dialog-footer-close";
const FOOTER_CANCEL_EXPORT: &str = "data-export-dialog-footer-cancel-export";
const POLL_INTERVAL: Duration = Duration::from_millis(40);

#[derive(Default)]
pub(crate) struct NativeGridExport {
    form: DataExportVm,
    review: Option<Review>,
    job: Option<Job>,
}

struct Review {
    page: Page,
    tab: u32,
    opener: &'static str,
    keyboard: bool,
    selected: Vec<u32>,
    detail: Option<u32>,
}

/// Identity shared by the Grid dialog and the Settings save picker. A zero
/// row table still has an identity, even when the Grid dialog cannot open.
pub(crate) fn displayed_page(state: &AppState) -> Option<(Page, u32)> {
    if state.table_loading.is_some()
        || state.table_read_error.is_some()
        || state.connect_loading.is_some()
        || !state.grid.has_page()
    {
        return None;
    }
    Some((
        Page {
            connection: state.desktop_connection.clone()?,
            session: state.navigator_value_search_session_generation?,
            generation: state.read_generation,
            table: state.selected_table()?,
            bound: state.selected_bound_table().cloned(),
        },
        state.tabs.selected()?.id,
    ))
}

fn page(state: &AppState) -> Option<(Page, u32)> {
    (state.active == Section::Workspace
        && state.table_view == crate::TableView::Data
        && state.grid.rows != 0
        && state.grid.displayed_count() != 0
        && state.desktop.supports_native_grid_export())
    .then(|| displayed_page(state))
    .flatten()
}

pub(crate) fn active(state: &AppState) -> bool {
    let slot = &state.native_grid_export;
    slot.form.open
        && slot.review.as_ref().is_some_and(|review| {
            page(state)
                .as_ref()
                .is_some_and(|(page, tab)| page == &review.page && *tab == review.tab)
        })
}

pub(super) fn trigger(
    state: &AppState,
    dark: bool,
    key: &'static str,
    scope: ExportScope,
    row: Option<u32>,
) -> Option<El> {
    let (owner, tab) = page(state)?;
    let row_owner = row.and_then(|row| {
        state
            .grid
            .detail_row_owner()
            .filter(|(selected, _)| *selected == row)
    });
    let (label, hint) = if scope == ExportScope::FilteredTable {
        (t("filter.exportFiltered"), t("filter.exportFilteredHint"))
    } else {
        (t("export.export"), t("common.exportData"))
    };
    let button = crate::ui::button::small(label, ButtonVariant::Ghost)
        .icon(&crate::icons::ICON_DOWNLOAD)
        .build_keyed(kit(dark), key)
        .help(hint);
    let run = move |state: &mut AppState, tx: &mut Tx| {
        if page(state).as_ref() != Some(&(owner.clone(), tab))
            || (row_owner.is_some() && state.grid.detail_row_owner() != row_owner)
        {
            return;
        }
        open(state, tx, key, scope, row);
    };
    Some(on_activate(button, key.into(), run))
}

pub(super) fn can_context_export(state: &AppState) -> bool {
    page(state).is_some()
}

pub(super) fn open(
    state: &mut AppState,
    tx: &mut Tx,
    opener: &'static str,
    scope: ExportScope,
    row: Option<u32>,
) {
    if state.native_grid_export.form.open || state.native_grid_export.job.is_some() {
        return;
    }
    let Some((page, tab)) = page(state) else {
        return;
    };
    let selected = row
        .filter(|&row| row < state.grid.rows)
        .map(|row| vec![row])
        .or_else(|| state.grid.selected_row_indices())
        .or_else(|| state.grid.selected_row().map(|row| vec![row]))
        .unwrap_or_default();
    let columns = (0..state.grid.displayed_count())
        .filter_map(|position| {
            let raw = state.grid.displayed_raw(position)?;
            let column = DataExportColumn::new(state.grid.column_name(raw)?);
            Some(if let Some(kind) = state.grid.column_type(raw) {
                column.with_type(kind)
            } else {
                column
            })
        })
        .collect::<Vec<_>>();
    if columns.is_empty() {
        return;
    }
    let engine = state
        .desktop_profile(&page.connection)
        .map(|profile| profile.engine.clone());
    let primary_key_columns = state.grid.primary_key_columns().to_vec();
    let detail = row.filter(|&row| row < state.grid.rows);
    let form = &mut state.native_grid_export.form;
    form.open = true;
    form.open_epoch = form.open_epoch.wrapping_add(1);
    form.table_name.clone_from(&page.table);
    form.database_type = engine;
    form.db_session_id = detail.is_none().then(|| page.session.to_string());
    form.total_rows = match state.grid.row_count() {
        NativeTableRowCount::Exact(total) => Some(total),
        _ => None,
    };
    form.primary_key_columns = primary_key_columns;
    form.columns = columns;
    form.rows_len = if detail.is_some() {
        1
    } else {
        state.grid.rows as usize
    };
    form.selected_rows_len = if detail.is_none() { selected.len() } else { 0 };
    form.initial_scope = Some(scope);
    form.has_filtered_builder = detail.is_none();
    form.capability = if detail.is_some() {
        DataExportCapability::LoadedOnly
    } else {
        DataExportCapability::FullTable
    };
    form.reset_on_open();
    state.native_grid_export.review = Some(Review {
        page,
        tab,
        opener,
        keyboard: tx.by_keys() || tx.focus_visible(),
        selected,
        detail,
    });
}

fn close(state: &mut AppState, tx: &mut Tx) {
    let slot = &mut state.native_grid_export;
    if slot.form.status == DataExportStatus::Exporting {
        return;
    }
    slot.form.open = false;
    if let Some(review) = slot.review.take() {
        tx.return_focus(
            review.opener,
            review.keyboard || tx.by_keys() || tx.focus_visible(),
        );
    }
}

fn select_all(state: &mut AppState) {
    let form = &mut state.native_grid_export.form;
    form.selected_cols = form
        .columns
        .iter()
        .map(|column| column.selection_key().to_owned())
        .collect();
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    if !active(state) {
        return;
    }
    let form = &state.native_grid_export.form;
    DataExportDialog::new(DIALOG, form)
        .on_close_tx(close)
        .on_scope_change(|state, scope| {
            let form = &mut state.native_grid_export.form;
            form.scope = scope;
            form.scope_open = false;
        })
        .on_scope_open(|state| {
            let form = &mut state.native_grid_export.form;
            form.scope_open = !form.scope_open;
            form.format_open = false;
        })
        .on_scope_close(|state| state.native_grid_export.form.scope_open = false)
        .on_format_change(|state, format| {
            let form = &mut state.native_grid_export.form;
            form.format = format;
            form.format_open = false;
        })
        .on_format_open(|state| {
            let form = &mut state.native_grid_export.form;
            form.format_open = !form.format_open;
            form.scope_open = false;
        })
        .on_format_close(|state| state.native_grid_export.form.format_open = false)
        .picker_is_selected(|state, name| {
            state
                .native_grid_export
                .form
                .selected_cols
                .iter()
                .any(|col| col == name)
        })
        .picker_on_toggle(|state, name| {
            let selected = &mut state.native_grid_export.form.selected_cols;
            if let Some(index) = selected.iter().position(|col| col == &name) {
                selected.remove(index);
            } else {
                selected.push(name);
            }
        })
        .picker_on_select_all(select_all)
        .picker_on_clear_all(|state| state.native_grid_export.form.selected_cols.clear())
        .picker_on_reset_default(select_all)
        .on_export_tx(choose_path)
        .on_cancel_export(|state| {
            let slot = &mut state.native_grid_export;
            if let Some(job) = &slot.job {
                job.cancel.store(true, Ordering::SeqCst);
                slot.form.cancelling = true;
            }
        })
        .build(state, dark, layer);
}

fn choose_path(state: &mut AppState, tx: &mut Tx, options: DataExportRequest) {
    if !active(state) {
        return;
    }
    let slot = &mut state.native_grid_export;
    let Some(review) = &slot.review else {
        return;
    };
    if slot.form.export_disabled() || options.columns != slot.form.selected_column_names() {
        return;
    }
    let scope = match options.scope {
        ExportScope::CurrentPage if review.detail.is_some() => {
            let Some(row) = review.detail else {
                return;
            };
            Scope::Loaded(vec![row as usize])
        }
        ExportScope::CurrentPage => Scope::Loaded((0..slot.form.rows_len).collect()),
        ExportScope::Selected => {
            if review.selected.is_empty() {
                return;
            }
            Scope::Loaded(review.selected.iter().map(|&row| row as usize).collect())
        }
        ExportScope::EntireTable => Scope::Entire,
        ExportScope::FilteredTable => Scope::Filtered,
    };
    let streaming = options.scope.is_streaming();
    let page = review.page.clone();
    let epoch = slot.form.open_epoch;
    let extension = options.format.file_extension();
    let name = options.table_name.replace(['/', '\\', ':'], "_");
    let picker = FileDialogOptions {
        title: t("common.exportData").into(),
        file_name: Some(format!("{name}.{extension}")),
        ..Default::default()
    }
    .filter(options.format.label(), &[extension]);
    slot.form.status = DataExportStatus::Exporting;
    slot.form.error = None;
    slot.form.cancelling = false;
    tx.save_file(picker, move |state: &mut AppState, reply, tx| {
        if state.native_grid_export.form.open_epoch != epoch || !active(state) {
            return;
        }
        let failure = match reply {
            Ok(Some(path)) => match state.desktop.begin_native_grid_export(Request {
                page,
                scope,
                columns: options.columns,
                format: options.format,
                path,
            }) {
                Ok(job) => {
                    state.native_grid_export.job = Some(job);
                    if streaming {
                        tx.return_focus(FOOTER_CANCEL_EXPORT, true);
                    }
                    tx.wake_after(POLL_INTERVAL);
                    return;
                }
                Err(error) => Some(error),
            },
            Ok(None) => None,
            Err(_) => Some("The file picker was unavailable.".to_owned()),
        };
        state.native_grid_export.form.error = failure;
        state.native_grid_export.form.status = DataExportStatus::Form;
        tx.return_focus(FOOTER_EXPORT, true);
    });
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    if state.native_grid_export.form.open && !active(state) {
        let slot = &mut state.native_grid_export;
        if let Some(job) = slot.job.take() {
            job.cancel.store(true, Ordering::SeqCst);
        }
        slot.form.open = false;
        slot.review = None;
        return true;
    }
    let slot = &mut state.native_grid_export;
    let Some(job) = slot.job.as_ref() else {
        return false;
    };
    while job.progress.try_recv().is_ok() {}
    let outcome = match job.result.try_recv() {
        Ok(value) => value,
        Err(TryRecvError::Disconnected) => {
            Outcome::Failed("The table data export was interrupted.".into())
        }
        Err(TryRecvError::Empty) => {
            tx.wake_after(POLL_INTERVAL);
            return false;
        }
    };
    slot.job = None;
    slot.form.cancelling = false;
    let error = match outcome {
        Outcome::Saved => {
            slot.form.status = DataExportStatus::Success;
            false
        }
        Outcome::Aborted => {
            slot.form.status = DataExportStatus::Aborted;
            slot.form.partial_deleted = true;
            false
        }
        Outcome::Failed(message) => {
            slot.form.status = DataExportStatus::Form;
            slot.form.error = Some(message);
            true
        }
    };
    tx.return_focus(if error { FOOTER_EXPORT } else { FOOTER_CLOSE }, true);
    true
}
