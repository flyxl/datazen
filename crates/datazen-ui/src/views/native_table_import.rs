use crate::ui::layout::Flexible;
use std::{path::PathBuf, rc::Rc, time::Duration};

use datazen_ui_api::{
    native_csv_import::{CsvImportChoice, CsvImportReview, ImportControl, ImportWrite},
    AdapterJob, CsvParseOptions, ImportColumnPair, ImportCommitMode, ImportEmptyFieldPolicy,
    ImportErrorStrategy, ImportFinalStatus, NativeStructureTarget,
};
use rune::{El, FileDialogOptions, Key, Mods, Tx};
use rune_kit::{Combobox, ComboboxEvent, ComboboxOption, ComboboxState};

use super::import_dialog::{
    self, CellValue, EmptyUnquotedAs, ImportAction, ImportDialogVm, ImportParseResult,
    ImportRunResult, LoadedFile, OpenSelect, RunStatus, StopInfo, TableOption, TargetColumn,
    TargetColumnsState, WizardPhase, ROOT,
};
use crate::{data_grid::freeze, i18n::t, types::Section, ui::menu::Item, AppState};

#[derive(Default)]
pub(crate) struct TableImport {
    open: Option<Open>,
    target_search: ComboboxState,
}

struct Open {
    ticket: u32,
    target: NativeStructureTarget,
    opener: String,
    source: Option<PathBuf>,
    vm: ImportDialogVm,
    review: Option<CsvImportReview>,
    pending: Option<u32>,
    picker: Option<String>,
    control: Option<ImportControl>,
}

pub(crate) fn active(state: &AppState) -> bool {
    state.table.table_csv_import.open.is_some()
}

fn grid_import_target(state: &AppState) -> Option<NativeStructureTarget> {
    import_target(state, freeze::writable_table(state)?)
}

pub(crate) fn grid_item(state: &AppState, nonce: u64) -> Option<Item<AppState>> {
    let target = grid_import_target(state)?;
    Some(
        Item::new(t("common.importData")).on_select_tx(move |state: &mut AppState, tx| {
            if !freeze::menu_is_current(state, nonce)
                || grid_import_target(state).as_ref() != Some(&target)
            {
                return;
            }
            state.table.table_freeze.dismiss();
            open(state, target.clone(), "data-grid-scroll".into(), tx);
        }),
    )
}

fn import_target(state: &AppState, table: &str) -> Option<NativeStructureTarget> {
    if state.active != Section::Workspace || state.connection.connect_loading.is_some() {
        return None;
    }
    let owner = state.connection.navigator_objects.current(state)?;
    if !owner.file_csv_import {
        return None;
    }
    let target = super::navigator_object_structure::file_table_target(state, table, None)?;
    (owner.connection == target.connection && owner.generation == target.session).then_some(target)
}

pub(crate) fn available(state: &AppState, target: &NativeStructureTarget) -> bool {
    import_target(state, &target.table).as_ref() == Some(target)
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
    let ticket = state.tools.next_csv_epoch();
    let catalog = state.connection.desktop_catalog.as_ref();
    let table_options = catalog
        .into_iter()
        .flat_map(|catalog| {
            super::navigator_object_structure::file_table_names(catalog, &target.database)
        })
        .map(|table| TableOption {
            value: table.into(),
            label: table.into(),
        })
        .collect();
    let vm = ImportDialogVm {
        native_table_import: true,
        target_table: target.table.clone(),
        table_options,
        ..Default::default()
    };
    state.table.table_csv_import.open = Some(Open {
        ticket,
        target,
        opener,
        source: None,
        vm,
        review: None,
        pending: None,
        picker: None,
        control: None,
    });
    tx.instant();
    tx.focus(format!("{ROOT}-select-file"), tx.by_keys());
}

fn close(state: &mut AppState, tx: &mut Tx) {
    if !state
        .table.table_csv_import
        .open
        .as_ref()
        .is_some_and(|draft| draft.vm.phase != WizardPhase::Running)
    {
        return;
    }
    if let Some(draft) = state.table.table_csv_import.open.take() {
        state.table.table_csv_import.target_search.close();
        tx.instant();
        tx.return_focus(draft.opener, tx.by_keys() || tx.focus_visible());
    }
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let Some(draft) = &state.table.table_csv_import.open else {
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
    let progress = draft
        .control
        .as_ref()
        .and_then(ImportControl::progress)
        .map(|progress| import_dialog::ImportProgressMsg {
            processed_rows: progress.processed_rows,
            committed_rows: progress.committed_rows,
            failed_rows: progress.failed_rows,
        });
    let mut dirty = false;
    if let Some(draft) = state.table.table_csv_import.open.as_mut() {
        if draft.vm.progress != progress {
            draft.vm.progress = progress;
            dirty = true;
        }
    }
    let Some(mut picker) = state
        .table.table_csv_import
        .open
        .as_mut()
        .and_then(|draft| draft.picker.take())
    else {
        return dirty;
    };
    let replace = format!("{ROOT}-replace-file");
    if tx.focused() == Some(replace.as_str()) {
        picker = replace;
    }
    let options = FileDialogOptions {
        title: t("import.selectFile").into(),
        ..Default::default()
    }
    .filter("CSV, JSON, XLSX", &["csv", "json", "xlsx"]);
    tx.open_file(options, move |state: &mut AppState, outcome, tx| {
        let Some(draft) = state
            .table.table_csv_import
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
                    draft.vm.local_error = t("import.nativeTableFileError").into();
                    return;
                };
                draft.vm.file = Some(LoadedFile {
                    name: name.to_owned(),
                    data_base64: String::new(),
                });
                draft.source = Some(path);
                draft.vm.sheet_name = None;
                draft.vm.overrides.clear();
                draft.vm.parsed = None;
                draft.vm.total_rows = None;
                draft.vm.local_error.clear();
                start_review(state);
            }
            Ok(None) => {}
            Err(_) => draft.vm.local_error = t("import.nativeTableFileError").into(),
        }
    });
    dirty
}

fn start_review(state: &mut AppState) {
    let Some(draft) = &state.table.table_csv_import.open else {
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
        encoding: draft.vm.encoding.clone(),
        sheet: draft.vm.sheet_name.clone(),
        options: CsvParseOptions {
            delimiter: draft.vm.delimiter.value().into(),
            quote_char: draft.vm.quote_char.clone(),
            empty_unquoted_as: match draft.vm.empty_unquoted_as {
                EmptyUnquotedAs::Null => ImportEmptyFieldPolicy::Null,
                EmptyUnquotedAs::Empty => ImportEmptyFieldPolicy::Empty,
            },
            first_row_is_header: draft.vm.first_row_is_header,
        },
    };
    let epoch = state.tools.next_csv_epoch();
    let Some(draft) = state.table.table_csv_import.open.as_mut() else {
        return;
    };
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
        reviewed(state, Err(t("import.nativeTablePreviewError").into()));
    }
}

pub(crate) fn owns_delivery(state: &AppState, epoch: u32) -> bool {
    state
        .table.table_csv_import
        .open
        .as_ref()
        .is_some_and(|draft| draft.pending == Some(epoch))
}

pub(crate) fn reviewed(state: &mut AppState, outcome: Result<CsvImportReview, String>) {
    let Some(draft) = state.table.table_csv_import.open.as_mut() else {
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
                            .map(|value| match value {
                                serde_json::Value::Null => CellValue::Null,
                                serde_json::Value::String(text) => CellValue::Text(text.clone()),
                                serde_json::Value::Object(_) | serde_json::Value::Array(_) => {
                                    CellValue::Json(value.to_string())
                                }
                                _ => CellValue::Text(value.to_string()),
                            })
                            .collect()
                    })
                    .collect(),
                diagnostics: review
                    .diagnostics
                    .iter()
                    .map(|item| match item {
                        datazen_ui_api::ImportDiagnostic::DuplicateColumn { column } => {
                            import_dialog::ImportDiagnostic {
                                kind: import_dialog::DiagnosticKind::DuplicateColumn,
                                column: column.clone(),
                                line: 0,
                            }
                        }
                        datazen_ui_api::ImportDiagnostic::RaggedRow { line, .. } => {
                            import_dialog::ImportDiagnostic {
                                kind: import_dialog::DiagnosticKind::RaggedRow,
                                column: String::new(),
                                line: *line,
                            }
                        }
                    })
                    .collect(),
                sheet_names: review.sheet_names.clone(),
                ..Default::default()
            });
            draft.vm.total_rows = Some(review.row_count);
            draft.vm.sheet_name = review.selected_sheet.clone();
            draft
                .vm
                .overrides
                .retain(|(name, _)| review.columns.contains(name));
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
        Err(error) => {
            draft.vm.parse_error_message = error;
            draft.vm.parsed = None;
            draft.vm.total_rows = None;
        }
    }
}

fn start_import(state: &mut AppState) {
    let Some(draft) = &state.table.table_csv_import.open else {
        return;
    };
    if !draft.vm.can_start() || draft.pending.is_some() || !available(state, &draft.target) {
        return;
    }
    let epoch = state.tools.next_csv_epoch();
    let Some(draft) = state.table.table_csv_import.open.as_mut() else {
        return;
    };
    let Some(review) = draft.review.take() else {
        return;
    };
    draft.pending = Some(epoch);
    draft.vm.open_select = OpenSelect::None;
    draft.vm.phase = WizardPhase::Running;
    draft.vm.progress = Some(import_dialog::ImportProgressMsg::default());
    let control = ImportControl::default();
    draft.control = Some(control.clone());
    let write = ImportWrite {
        control,
        pairs: draft
            .vm
            .mapped_pairs()
            .into_iter()
            .map(|(source, target)| ImportColumnPair { source, target })
            .collect(),
        commit: match draft.vm.commit_mode {
            import_dialog::CommitMode::Transaction => ImportCommitMode::Transaction,
            import_dialog::CommitMode::Autocommit => ImportCommitMode::Autocommit,
        },
        on_error: match draft.vm.on_error {
            import_dialog::OnError::Stop => ImportErrorStrategy::Stop,
            import_dialog::OnError::Skip => ImportErrorStrategy::Skip,
        },
    };
    if !state.desktop.begin_job(AdapterJob::AppendNativeCsv {
        epoch,
        review,
        write: Some(write),
    }) {
        appended(state, Err(t("import.nativeTableRunError").into()));
    }
}

pub(crate) fn appended(
    state: &mut AppState,
    outcome: Result<datazen_ui_api::ImportRunResult, String>,
) {
    let Some(draft) = state.table.table_csv_import.open.as_mut() else {
        return;
    };
    draft.pending = None;
    draft.control = None;
    draft.vm.cancelling = false;
    draft.vm.phase = WizardPhase::Done;
    let target = draft.target.clone();
    let report = match outcome {
        Ok(report) => ImportRunResult {
            status: match report.status {
                ImportFinalStatus::Completed => RunStatus::Completed,
                ImportFinalStatus::Stopped => RunStatus::Stopped,
                ImportFinalStatus::Cancelled => RunStatus::Cancelled,
            },
            committed_rows: report.committed_rows,
            failed_rows: report
                .failed_rows
                .into_iter()
                .map(|error| import_dialog::RowFailure {
                    row_index: error.row_index,
                    source_line: error
                        .source_line
                        .and_then(|line| usize::try_from(line).ok()),
                    message: error.message,
                })
                .collect(),
            stopped_by: report.stopped_by.map(|error| StopInfo {
                row_index: error.row_index,
                source_line: error
                    .source_line
                    .and_then(|line| usize::try_from(line).ok()),
                message: error.message,
            }),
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
    };
    let succeeded = report.committed_rows > 0;
    draft.vm.result = Some(report);
    if succeeded
        && (state.selected_bound_table() == Some(&target)
            || grid_import_target(state).as_ref() == Some(&target))
    {
        let grid_has_edits = state.table.active.grid.dirty_cells() > 0
            || state.table.active.grid.is_editing()
            || state.table.commit_loading.is_some();
        let refreshed = if grid_has_edits {
            false
        } else if state.selected_bound_table().is_some() {
            state.request_bound_table(target, state.table.active.table_page)
        } else {
            state.reload_table_page();
            state.table.table_read_error.is_none()
        };
        if let Some(draft) = state.table.table_csv_import.open.as_mut() {
            draft.vm.refresh_failed = !refreshed;
        }
    }
}

fn action(state: &mut AppState, action: ImportAction) {
    let Some(draft) = state.table.table_csv_import.open.as_mut() else {
        return;
    };
    if draft.vm.phase == WizardPhase::Running {
        if action == ImportAction::CancelImport {
            if let Some(control) = &draft.control {
                control.cancel();
                draft.vm.cancelling = true;
            }
        }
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
            draft.review = None;
            draft.vm.file = None;
            draft.vm.parsed = None;
            draft.vm.total_rows = None;
            draft.vm.sheet_name = None;
            draft.vm.overrides.clear();
            draft.vm.parse_error_message.clear();
            draft.vm.local_error.clear();
            draft.vm.result = None;
            draft.vm.progress = None;
            draft.vm.refresh_failed = false;
            draft.vm.phase = WizardPhase::Config;
            return;
        }
        ImportAction::SetOpenSelect(select) => {
            draft.vm.open_select = select;
            return;
        }
        ImportAction::SetMappingMode(mode) => {
            draft.vm.mapping_mode = mode;
            return;
        }
        ImportAction::SetOverride { source, target } => {
            draft.vm.overrides.retain(|(name, _)| name != &source);
            draft.vm.overrides.push((source, target));
            return;
        }
        ImportAction::SetOnError(mode) => {
            draft.vm.on_error = mode;
            return;
        }
        ImportAction::SetCommitMode(mode) => {
            draft.vm.commit_mode = mode;
            return;
        }
        ImportAction::SetEncoding(encoding) => draft.vm.encoding = encoding,
        ImportAction::SetDelimiter(delimiter) => draft.vm.delimiter = delimiter,
        ImportAction::SetQuoteChar(quote) => draft.vm.quote_char = quote,
        ImportAction::SetFirstRowIsHeader(header) => draft.vm.first_row_is_header = header,
        ImportAction::SetEmptyUnquotedAs(empty) => draft.vm.empty_unquoted_as = empty,
        ImportAction::SetSheetName(sheet) => draft.vm.sheet_name = Some(sheet),
        ImportAction::SetTargetTable(table)
            if draft
                .vm
                .table_options
                .iter()
                .any(|option| option.value == table) =>
        {
            draft.target.table = table.clone();
            draft.vm.target_table = table;
            draft.vm.overrides.clear();
        }
        _ => return,
    }
    start_review(state);
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    if let Some(draft) = &state.table.table_csv_import.open {
        layer.push(
            rune::el()
                .key("table-import-viewport")
                .cover_parent()
                .a11y_hidden()
                .on_layout(|state: &mut AppState, [_, _, _, height]| {
                    if let Some(draft) = state.table.table_csv_import.open.as_mut() {
                        draft.vm.body_height_limit = Some(height * 0.7);
                    }
                }),
        );
        let mut target_popover = Vec::new();
        let target = draft
            .vm
            .parsed
            .as_ref()
            .filter(|parsed| !parsed.columns.is_empty())
            .map(|_| target_field(state, &draft.vm, dark, &mut target_popover));
        import_dialog::build_with_close(
            &draft.vm,
            Some(Rc::new(action)),
            None,
            target,
            close,
            dark,
            layer,
        );
        layer.extend(target_popover);
    }
}

fn target_field(state: &AppState, vm: &ImportDialogVm, dark: bool, layer: &mut Vec<El>) -> El {
    let key = format!("{ROOT}-target-table");
    let tables: Vec<_> = vm
        .table_options
        .iter()
        .map(|table| ComboboxOption::new(&table.value, &table.label))
        .collect();
    let disabled = vm.phase == WizardPhase::Running;
    let k = crate::ui::kit::kit(dark);
    let field = Combobox::new(
        &key,
        &state.table.table_csv_import.target_search,
        &tables,
        |state: &mut AppState| &mut state.table.table_csv_import.target_search,
    )
    .current(Some(&vm.target_table))
    .label(t("import.targetTable"))
    .search_placeholder(t("common.search"))
    .empty_message(t("objectSearch.noResults"))
    .width(224.0)
    .max_height(240.0)
    .disabled(disabled)
    .on_choose(|state, value, _| action(state, ImportAction::SetTargetTable(value.into())))
    .build(k, layer);
    if disabled {
        return field;
    }
    let current = vm.target_table.clone();
    let trigger = format!("{key}-value-trigger");
    field.on_key(move |state: &mut AppState, event, tx| {
        if !matches!(event.key, Key::Enter | Key::Down | Key::Up)
            || event.mods != Mods::default()
            || tx.focused() != Some(trigger.as_str())
        {
            return false;
        }
        if !tx.key_repeat() && !state.table.table_csv_import.target_search.is_open() {
            state
                .table.table_csv_import
                .target_search
                .step(ComboboxEvent::Toggle {
                    current: Some(&current),
                });
            tx.scroll_into_view(format!("{key}-option-{current}"));
        }
        true
    })
}
