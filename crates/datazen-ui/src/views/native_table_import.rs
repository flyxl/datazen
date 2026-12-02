//! Navigator-scoped SQLite CSV import using the production CSV worker.
use std::{path::PathBuf, rc::Rc, time::Duration};

use datazen_ui_api::{
    native_csv_import::{CsvImportChoice, CsvImportReview},
    AdapterJob, CsvParseOptions, ImportEmptyFieldPolicy, NativeStructureTarget,
};
use rune::{El, FileDialogOptions, Tx};

use super::import_dialog::{
    self, CellValue, Delimiter, EmptyUnquotedAs, ImportAction, ImportDialogVm, ImportParseResult,
    ImportRunResult, LoadedFile, MappingMode, OpenSelect, RunStatus, StopInfo, TableOption,
    TargetColumn, TargetColumnsState, WizardPhase, ROOT,
};
use crate::{i18n::t, types::Section, AppState};

#[derive(Default)]
pub(crate) struct TableImport {
    open: Option<Open>,
}

struct Open {
    ticket: u32,
    target: NativeStructureTarget,
    opener: String,
    source: Option<PathBuf>,
    vm: ImportDialogVm,
    // A re-parse or a replaced file revokes the prior review immediately.
    review: Option<CsvImportReview>,
    pending: Option<u32>,
    picker: Option<String>,
}

pub(crate) fn active(state: &AppState) -> bool {
    state.table_csv_import.open.is_some()
}

pub(crate) fn available(state: &AppState, target: &NativeStructureTarget) -> bool {
    state.active == Section::Workspace
        && state.connect_loading.is_none()
        && target.database == "main"
        && target.schema == "main"
        && state.navigator_objects.current(state).is_some_and(|owner| {
            owner.sqlite_csv_import
                && owner.connection == target.connection
                && owner.generation == target.session
        })
        && super::navigation::object_structure::sqlite_table_target(
            state,
            &target.database,
            &target.schema,
            &target.table,
        )
        .as_ref()
            == Some(target)
}

pub(crate) fn open(
    state: &mut AppState,
    target: NativeStructureTarget,
    opener: String,
    tx: &mut Tx,
) {
    if active(state) || !available(state, &target) {
        return;
    }
    let ticket = state.next_csv_epoch();
    let vm = ImportDialogVm {
        sqlite_csv_only: true,
        mapping_mode: MappingMode::Name,
        target_table: target.table.clone(),
        table_options: vec![TableOption {
            value: target.table.clone(),
            label: target.table.clone(),
        }],
        ..Default::default()
    };
    state.table_csv_import.open = Some(Open {
        ticket,
        target,
        opener,
        source: None,
        vm,
        review: None,
        pending: None,
        picker: None,
    });
    tx.instant();
    tx.focus(format!("{ROOT}-select-file"), tx.by_keys());
}

fn close(state: &mut AppState, tx: &mut Tx) {
    if !state
        .table_csv_import
        .open
        .as_ref()
        .is_some_and(|draft| draft.vm.phase != WizardPhase::Running)
    {
        return;
    }
    if let Some(draft) = state.table_csv_import.open.take() {
        tx.instant();
        tx.return_focus(draft.opener, tx.by_keys() || tx.focus_visible());
    }
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let Some(draft) = &state.table_csv_import.open else {
        return false;
    };
    if draft.vm.phase != WizardPhase::Running && !available(state, &draft.target) {
        close(state, tx);
        return true;
    }
    if draft.pending.is_some() {
        tx.wake_after(Duration::from_millis(25));
    }
    let ticket = draft.ticket;
    let Some(mut picker) = state
        .table_csv_import
        .open
        .as_mut()
        .and_then(|draft| draft.picker.take())
    else {
        return false;
    };
    let replace = format!("{ROOT}-replace-file");
    if tx.focused() == Some(replace.as_str()) {
        picker = replace;
    }
    let options = FileDialogOptions {
        title: t("import.selectFile").into(),
        ..Default::default()
    }
    .filter("CSV", &["csv"]);
    tx.open_file(options, move |state: &mut AppState, outcome, tx| {
        let Some(draft) = state
            .table_csv_import
            .open
            .as_mut()
            .filter(|draft| draft.ticket == ticket)
        else {
            return;
        };
        tx.return_focus(picker, tx.by_keys() || tx.focus_visible());
        match outcome {
            Ok(Some(path)) => {
                let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                    draft.vm.local_error = t("import.nativeCsvFileError").into();
                    return;
                };
                draft.vm.file = Some(LoadedFile {
                    name: name.to_owned(),
                    data_base64: String::new(),
                });
                draft.source = Some(path);
                draft.vm.local_error.clear();
                start_review(state);
            }
            Ok(None) => {}
            Err(_) => draft.vm.local_error = t("import.nativeCsvFileError").into(),
        }
    });
    false
}

fn start_review(state: &mut AppState) {
    let Some(draft) = &state.table_csv_import.open else {
        return;
    };
    let Some(path) = draft.source.as_ref().and_then(|path| path.to_str()) else {
        return;
    };
    if !available(state, &draft.target) {
        return;
    }
    let choice = CsvImportChoice {
        source_path: path.into(),
        connection_id: draft.target.connection.clone(),
        table: draft.target.table.clone(),
        bound_table: Some(draft.target.clone()),
        options: CsvParseOptions {
            delimiter: match draft.vm.delimiter {
                Delimiter::Auto => "auto",
                Delimiter::Comma => ",",
                Delimiter::Semicolon => ";",
                Delimiter::Tab => "\t",
            }
            .into(),
            quote_char: draft.vm.quote_char.clone(),
            empty_unquoted_as: match draft.vm.empty_unquoted_as {
                EmptyUnquotedAs::Null => ImportEmptyFieldPolicy::Null,
                EmptyUnquotedAs::Empty => ImportEmptyFieldPolicy::Empty,
            },
            ..Default::default()
        },
    };
    let epoch = state.next_csv_epoch();
    let Some(draft) = state.table_csv_import.open.as_mut() else {
        return;
    };
    draft.vm.parsed = None;
    draft.vm.parse_error_message.clear();
    draft.vm.targets = TargetColumnsState {
        loading: true,
        ..Default::default()
    };
    draft.review = None;
    draft.pending = Some(epoch);
    if !state
        .desktop
        .begin_job(AdapterJob::ReviewNativeCsv { epoch, choice })
    {
        reviewed(state, Err(t("import.nativeCsvPreviewError").into()));
    }
}

pub(crate) fn owns_delivery(state: &AppState, epoch: u32) -> bool {
    state
        .table_csv_import
        .open
        .as_ref()
        .is_some_and(|draft| draft.pending == Some(epoch))
}

pub(crate) fn reviewed(state: &mut AppState, outcome: Result<CsvImportReview, String>) {
    let Some(draft) = state.table_csv_import.open.as_mut() else {
        return;
    };
    draft.pending = None;
    draft.vm.targets.loading = false;
    match outcome {
        Ok(review) => {
            draft.vm.parsed = Some(ImportParseResult {
                columns: review.columns.clone(),
                rows: review
                    .preview_rows
                    .iter()
                    .map(|row| {
                        row.iter()
                            .map(|value| value.clone().map_or(CellValue::Null, CellValue::Text))
                            .collect()
                    })
                    .collect(),
                ..Default::default()
            });
            draft.vm.targets.columns = Some(
                review
                    .target_columns
                    .iter()
                    .map(|(name, data_type)| TargetColumn {
                        name: name.clone(),
                        data_type: data_type.clone(),
                    })
                    .collect(),
            );
            draft.review = Some(review);
        }
        Err(error) => draft.vm.parse_error_message = error,
    }
}

fn start_import(state: &mut AppState) {
    let Some(draft) = &state.table_csv_import.open else {
        return;
    };
    if !draft.vm.can_start() || draft.pending.is_some() || !available(state, &draft.target) {
        return;
    }
    let epoch = state.next_csv_epoch();
    let Some(draft) = state.table_csv_import.open.as_mut() else {
        return;
    };
    let Some(review) = draft.review.take() else {
        return;
    };
    draft.pending = Some(epoch);
    draft.vm.open_select = OpenSelect::None;
    draft.vm.phase = WizardPhase::Running;
    if !state
        .desktop
        .begin_job(AdapterJob::AppendNativeCsv { epoch, review })
    {
        appended(state, Err(t("import.nativeCsvRunError").into()));
    }
}

pub(crate) fn appended(state: &mut AppState, outcome: Result<usize, String>) {
    let Some(draft) = state.table_csv_import.open.as_mut() else {
        return;
    };
    draft.pending = None;
    draft.vm.phase = WizardPhase::Done;
    let target = draft.target.clone();
    let succeeded = outcome.is_ok();
    draft.vm.result = Some(match outcome {
        Ok(committed_rows) => ImportRunResult {
            status: RunStatus::Completed,
            committed_rows,
            failed_rows: Vec::new(),
            stopped_by: None,
        },
        Err(message) => ImportRunResult {
            status: RunStatus::Stopped,
            committed_rows: 0,
            failed_rows: Vec::new(),
            stopped_by: Some(StopInfo {
                row_index: 0,
                source_line: None,
                message,
            }),
        },
    });
    if succeeded && state.selected_bound_table() == Some(&target) {
        let grid_has_edits = state.grid.dirty_cells() > 0
            || state.grid.is_editing()
            || state.commit_loading.is_some();
        let refreshed = !grid_has_edits && state.request_bound_table(target, state.table_page);
        if let Some(draft) = state.table_csv_import.open.as_mut() {
            draft.vm.refresh_failed = !refreshed;
        }
    }
}

fn action(state: &mut AppState, action: ImportAction) {
    let Some(draft) = state.table_csv_import.open.as_mut() else {
        return;
    };
    if draft.vm.phase == WizardPhase::Running {
        return;
    }
    match action {
        ImportAction::PickFile => {
            draft.picker = Some(format!("{ROOT}-select-file"));
            return;
        }
        ImportAction::Start => {
            start_import(state);
            return;
        }
        ImportAction::ResetForAnother => {
            draft.source = None;
            draft.vm = ImportDialogVm {
                sqlite_csv_only: true,
                mapping_mode: MappingMode::Name,
                body_height_limit: draft.vm.body_height_limit,
                target_table: draft.vm.target_table.clone(),
                table_options: draft.vm.table_options.clone(),
                ..Default::default()
            };
            return;
        }
        ImportAction::SetOpenSelect(select) => {
            draft.vm.open_select = select;
            return;
        }
        ImportAction::SetDelimiter(delimiter) => draft.vm.delimiter = delimiter,
        ImportAction::SetQuoteChar(quote) => draft.vm.quote_char = quote,
        ImportAction::SetEmptyUnquotedAs(empty) => draft.vm.empty_unquoted_as = empty,
        _ => return,
    }
    start_review(state);
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    if let Some(draft) = &state.table_csv_import.open {
        layer.push(
            rune::el()
                .key("table-import-viewport")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .a11y_hidden()
                .on_layout(|state: &mut AppState, [_, _, _, height]| {
                    if let Some(draft) = state.table_csv_import.open.as_mut() {
                        draft.vm.body_height_limit = Some(height * 0.7);
                    }
                }),
        );
        import_dialog::build_with_close(&draft.vm, Some(Rc::new(action)), None, close, dark, layer);
    }
}
