//! Navigator's qualified, whole-table export uses the same worker as batch export.

use std::rc::Rc;
use std::sync::{atomic::Ordering, mpsc::TryRecvError};

use datazen_ui_api::{
    native_batch_export::{
        BatchExportMode, DataFormat, Job, Outcome, OutputMode, Relation, Request, Spec,
    },
    native_navigator_objects::Attachment,
    AdapterJob, NativeStructureTarget, TableStructure,
};
use rune::{El, FileDialogOptions, FileDialogResult, Tx};

use crate::{
    components::connection::batch_export_dialog::DataExportCapability,
    components::export::export_column_picker::{ExportColumnPicker, ExportColumnPickerColumn},
    i18n::t,
    views::export_dialog::{
        self as dialog, ExportAction, ExportColumn, ExportResult, ExportScope, ExportVm,
    },
    AppState,
};

const CLOSE: &str = "content-view-export-dialog-close";
const CONFIRM: &str = "content-view-export-dialog-confirm";
const CANCEL_EXPORT: &str = "content-view-export-dialog-cancel-export";

#[derive(Default)]
pub(crate) struct SingleExport {
    form: ExportVm,
    origin: Option<Origin>,
    job: Option<Job>,
}

struct Origin {
    target: NativeStructureTarget,
    owner: Attachment,
    generation: u32,
    opener: String,
    keyboard: bool,
}

fn label(state: &AppState, key: &'static str) -> String {
    crate::i18n::with_language(state.builtin_language(), || t(key).to_owned())
}

fn attached(state: &AppState, target: &NativeStructureTarget) -> Option<Attachment> {
    let owner = super::owner(state)?;
    (owner.connection == target.connection
        && owner.generation == target.session
        && state
            .desktop_catalog
            .as_ref()
            .is_some_and(|catalog| target.is_present_in(catalog))
        && crate::views::navigator_saved_object_filter::shows_relation(
            state,
            &target.database,
            &target.schema,
            &target.table,
        ))
    .then_some(owner)
}

pub(crate) fn available(state: &AppState, target: &NativeStructureTarget) -> bool {
    attached(state, target).is_some()
}

pub(crate) fn active(state: &AppState) -> bool {
    state.navigator_single_export.origin.is_some()
}

pub(crate) fn open(
    state: &mut AppState,
    target: NativeStructureTarget,
    opener: String,
    tx: &mut Tx,
) {
    if active(state) || super::active(state) {
        return;
    }
    let Some(owner) = attached(state, &target) else {
        return;
    };
    let generation = state.next_structure_generation();
    let table_name = target.table.clone();
    let started = state.desktop.begin_job(AdapterJob::ReadBoundStructure {
        generation,
        target: target.clone(),
    });
    let keyboard = tx.by_keys() || tx.focus_visible();
    state.navigator_single_export = SingleExport {
        form: ExportVm {
            table_name,
            db_session_id: Some(owner.attachment_token.clone()),
            is_desktop: true,
            navigator: true,
            capability: DataExportCapability::FullTable,
            scope: ExportScope::EntireTable,
            error: if started {
                String::new()
            } else {
                label(state, "common.loadTableStructureFailed")
            },
            ..Default::default()
        },
        origin: Some(Origin {
            target,
            owner,
            generation,
            opener,
            keyboard,
        }),
        job: None,
    };
    tx.focus(CLOSE, keyboard);
}

pub(crate) fn receive_structure(
    state: &mut AppState,
    generation: u32,
    target: &NativeStructureTarget,
    result: &Result<TableStructure, String>,
) -> bool {
    let Some(origin) = state
        .navigator_single_export
        .origin
        .as_ref()
        .filter(|origin| origin.generation == generation && &origin.target == target)
    else {
        return false;
    };
    if attached(state, target).as_ref() != Some(&origin.owner) {
        return true;
    }
    let error = label(state, "common.loadTableStructureFailed");
    let form = &mut state.navigator_single_export.form;
    match result {
        Ok(structure) if !structure.columns.is_empty() && structure.column_error.is_none() => {
            form.columns = structure
                .columns
                .iter()
                .map(|column| ExportColumn {
                    name: column.name.clone(),
                    data_type: column.sql_type.clone(),
                    is_primary_key: structure.primary_keys.contains(&column.name),
                })
                .collect();
            form.reset_on_open();
        }
        _ => form.error = error,
    }
    true
}

fn open_path(state: &mut AppState, tx: &mut Tx) {
    let slot = &state.navigator_single_export;
    let Some(origin) = &slot.origin else { return };
    if slot.form.export_disabled()
        || attached(state, &origin.target).as_ref() != Some(&origin.owner)
    {
        return;
    }
    let form = &slot.form;
    let spec = Spec {
        owner: origin.owner.clone(),
        database: origin.target.database.clone(),
        tables: vec![Relation {
            schema: origin.target.schema.clone(),
            name: origin.target.table.clone(),
        }],
        columns: Some(
            form.columns
                .iter()
                .filter(|c| form.selected_cols.contains(&c.name))
                .map(|c| c.name.clone())
                .collect(),
        ),
        mode: BatchExportMode::DataOnly,
        format: form.format,
        output: OutputMode::Single,
    };
    let destination = match state.desktop.native_batch_export_destination(&spec) {
        Ok(value) => value,
        Err(error) => {
            finish(state, ExportResult::Failed(error), tx);
            return;
        }
    };
    let generation = origin.generation;
    state.navigator_single_export.form.begin_export();
    tx.save_file(
        FileDialogOptions {
            title: label(state, "common.exportData"),
            file_name: Some(destination.file_name),
            ..Default::default()
        }
        .filter(spec.format.label(), &[destination.extension]),
        move |state, result, tx| picked(state, generation, spec, result, tx),
    );
}

fn picked(
    state: &mut AppState,
    generation: u32,
    spec: Spec,
    result: FileDialogResult,
    tx: &mut Tx,
) {
    if !state
        .navigator_single_export
        .origin
        .as_ref()
        .is_some_and(|origin| {
            origin.generation == generation
                && attached(state, &origin.target).as_ref() == Some(&spec.owner)
        })
    {
        return;
    }
    let outcome = match result {
        Ok(None) => ExportResult::Cancelled,
        Err(_) => ExportResult::Failed(label(state, "common.exportFailed")),
        Ok(Some(path)) => match state
            .desktop
            .begin_native_batch_export(Request { spec, path })
        {
            Ok(job) => {
                state.navigator_single_export.job = Some(job);
                tx.return_focus(CANCEL_EXPORT, true);
                tx.wake_after(super::POLL_INTERVAL);
                return;
            }
            Err(error) => ExportResult::Failed(error),
        },
    };
    finish(state, outcome, tx);
}

fn finish(state: &mut AppState, result: ExportResult, tx: &mut Tx) {
    state.navigator_single_export.form.apply_result(result);
    tx.return_focus(CONFIRM, true);
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let slot = &state.navigator_single_export;
    let Some(origin) = &slot.origin else {
        return false;
    };
    if attached(state, &origin.target).as_ref() != Some(&origin.owner) {
        if let Some(job) = &slot.job {
            job.cancel.store(true, Ordering::SeqCst);
        }
        state.navigator_single_export = SingleExport::default();
        return true;
    }
    let Some(job) = &slot.job else { return false };
    while job.progress.try_recv().is_ok() {}
    let result = match job.result.try_recv() {
        Ok(Outcome::Saved) => ExportResult::Success,
        Ok(Outcome::Aborted) => ExportResult::Aborted {
            partial_deleted: true,
        },
        Ok(Outcome::Failed(error)) => ExportResult::Failed(error),
        Err(TryRecvError::Disconnected) => {
            ExportResult::Failed(label(state, "common.exportFailed"))
        }
        Err(TryRecvError::Empty) => {
            tx.wake_after(super::POLL_INTERVAL);
            return false;
        }
    };
    state.navigator_single_export.job = None;
    finish(state, result, tx);
    true
}

fn form_action(state: &mut AppState, action: ExportAction) {
    let form = &mut state.navigator_single_export.form;
    if form.exporting {
        return;
    }
    match action {
        ExportAction::SetFormat(format) => form.format = format,
        ExportAction::FormatSelectOpen(open) => form.format_select_open = open,
        ExportAction::ScopeSelectOpen(open) => form.scope_select_open = open,
        ExportAction::ToggleColumn(column) => toggle(state, column),
        ExportAction::SelectAll | ExportAction::ResetDefault => select_all(state),
        ExportAction::ClearAll => clear_all(state),
        _ => {}
    }
}

fn select_all(state: &mut AppState) {
    let form = &mut state.navigator_single_export.form;
    if !form.exporting {
        form.select_all();
    }
}

fn clear_all(state: &mut AppState) {
    let form = &mut state.navigator_single_export.form;
    if !form.exporting {
        form.clear_all();
    }
}

fn toggle(state: &mut AppState, column: String) {
    let form = &mut state.navigator_single_export.form;
    if !form.exporting
        && form
            .columns
            .iter()
            .any(|candidate| candidate.name == column)
    {
        form.toggle_column(&column);
        if form.format == DataFormat::SqlUpdate
            && !form
                .columns
                .iter()
                .any(|column| column.is_primary_key && form.selected_cols.contains(&column.name))
        {
            form.format = DataFormat::Csv;
        }
    }
}

fn footer_action(state: &mut AppState, action: ExportAction, tx: &mut Tx) {
    let slot = &mut state.navigator_single_export;
    match action {
        ExportAction::Close if !slot.form.exporting => {
            if let Some(origin) = slot.origin.take() {
                *slot = SingleExport::default();
                tx.return_focus(
                    origin.opener,
                    origin.keyboard || tx.by_keys() || tx.focus_visible(),
                );
            }
        }
        ExportAction::Export => open_path(state, tx),
        ExportAction::CancelExport => {
            if let Some(job) = &slot.job {
                job.cancel.store(true, Ordering::SeqCst);
                slot.form.cancelling = true;
            }
        }
        _ => {}
    }
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let form = &state.navigator_single_export.form;
    let columns = form
        .columns
        .iter()
        .map(|column| {
            let choice = ExportColumnPickerColumn::new(&column.name).with_type(&column.data_type);
            if column.is_primary_key {
                choice.primary_key()
            } else {
                choice
            }
        })
        .collect();
    let picker = ExportColumnPicker::new(
        columns,
        |state: &AppState, name| {
            state
                .navigator_single_export
                .form
                .selected_cols
                .iter()
                .any(|selected| selected == name)
        },
        toggle,
        select_all,
        clear_all,
        select_all,
    )
    .key(format!("{}-columns", dialog::ROOT))
    .build(state, dark);
    dialog::build_tx(
        form,
        Some(Rc::new(form_action)),
        Some(Rc::new(footer_action)),
        Some(picker),
        dark,
        layer,
    );
}
