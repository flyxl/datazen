
use crate::ui::prelude::*;
use std::rc::Rc;

use rune::TextEdit;

use crate::icons::ICON_LOADER2;
use crate::ui::bind_action as emit;
use crate::ui::copyable::CopyableError;
use crate::ui::dialog::Dialog;

mod mapping;
mod preview;
mod steps;

pub use mapping::{mapping_is_executable, plan_import_mapping};

pub const PREVIEW_ROWS: usize = 100;
pub const SAMPLE_ROWS: usize = 5;
pub const DIALOG_WIDTH: f32 = 720.0;
pub const ROOT: &str = "content-view-import-dialog";

crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum ImportFormat {
        #[default]
        Csv => "csv",
        Json => "json",
        Xlsx => "xlsx",
    }
    pub fn as_str;
}

impl ImportFormat {
    pub fn detect(name: &str) -> Option<Self> {
        let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
        let ext = base
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase())?;
        match ext.as_str() {
            "csv" => Some(Self::Csv),
            "json" => Some(Self::Json),
            "xlsx" => Some(Self::Xlsx),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CellValue {
    Null,
    Text(String),
    Json(String),
}

impl CellValue {
    pub fn display(&self) -> String {
        match self {
            Self::Null => "NULL".to_owned(),
            Self::Text(value) | Self::Json(value) => value.clone(),
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportDiagnostic {
    pub kind: DiagnosticKind,
    pub column: String,
    pub line: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagnosticKind {
    DuplicateColumn,
    RaggedRow,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportParseResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<CellValue>>,
    pub row_origins: Vec<usize>,
    pub diagnostics: Vec<ImportDiagnostic>,
    pub sheet_names: Vec<String>,
}

impl ImportParseResult {
    pub fn sample(&self, column: usize) -> String {
        self.rows
            .iter()
            .take(SAMPLE_ROWS)
            .filter_map(|row| row.get(column))
            .find(|cell| !cell.is_null())
            .map(|cell| cell.display())
            .unwrap_or_else(|| "—".to_owned())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TargetColumnsState {
    pub columns: Option<Vec<TargetColumn>>,
    pub loading: bool,
    pub error: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetColumn {
    pub name: String,
    pub data_type: String,
}

macro_rules! import_choices {
    ($name:ident, $size:literal, { $($options:tt)* }) => {
        impl $name {
            crate::ui::choice_labels! {
                pub(crate) fn value;
                fn label_key;
                { $($options)* }
                const ALL: [Self; $size];
            }

            fn choices() -> impl Iterator<Item = (&'static str, &'static str)> {
                Self::ALL.into_iter().map(|item| (item.value(), crate::i18n::t(item.label_key())))
            }

            fn from_value(value: &str) -> Self {
                Self::ALL.into_iter().find(|item| item.value() == value).unwrap_or_default()
            }
        }
    };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MappingMode {
    #[default]
    Auto,
    Name,
    Position,
}

import_choices!(MappingMode, 3, {
    Auto => ("auto", "import.matchMode.auto"),
    Name => ("name", "import.matchMode.name"),
    Position => ("position", "import.matchMode.position"),
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingEntry {
    pub source: String,
    pub target: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingConflict {
    pub target: String,
    pub sources: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MappingPlan {
    pub entries: Vec<MappingEntry>,
    pub conflicts: Vec<MappingConflict>,
    pub unmapped: Vec<String>,
    pub untargeted: Vec<String>,
}

impl MappingPlan {
    pub fn mapped_count(&self) -> usize {
        self.entries.iter().filter(|e| e.target.is_some()).count()
    }

    pub fn skipped_count(&self) -> usize {
        self.entries.len() - self.mapped_count()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableOption {
    pub value: String,
    pub label: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Delimiter {
    #[default]
    Auto,
    Comma,
    Semicolon,
    Tab,
}

import_choices!(Delimiter, 4, {
    Auto => ("auto", "import.delimiter.auto"),
    Comma => (",", "import.delimiter.comma"),
    Semicolon => (";", "import.delimiter.semicolon"),
    Tab => ("\t", "import.delimiter.tab"),
});

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EmptyUnquotedAs {
    #[default]
    Null,
    Empty,
}

import_choices!(EmptyUnquotedAs, 2, {
    Null => ("null", "import.emptyUnquotedAs.null"),
    Empty => ("empty", "import.emptyUnquotedAs.empty"),
});

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OnError {
    #[default]
    Stop,
    Skip,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CommitMode {
    #[default]
    Transaction,
    Autocommit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WizardPhase {
    #[default]
    Config,
    Running,
    Done,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoadedFile {
    pub name: String,
    pub data_base64: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportProgressMsg {
    pub processed_rows: usize,
    pub committed_rows: usize,
    pub failed_rows: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowFailure {
    pub row_index: usize,
    pub source_line: Option<usize>,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StopInfo {
    pub row_index: usize,
    pub source_line: Option<usize>,
    pub message: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RunStatus {
    #[default]
    Completed,
    Stopped,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportRunResult {
    pub status: RunStatus,
    pub committed_rows: usize,
    pub failed_rows: Vec<RowFailure>,
    pub stopped_by: Option<StopInfo>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum OpenSelect {
    #[default]
    None,
    Encoding,
    Delimiter,
    Quote,
    Empty,
    Sheet,
    TargetTable,
    MatchMode,
    Override(String),
}

crate::state_macros::state_with_defaults! {
    #[derive(Clone, Debug, PartialEq)]
    pub struct ImportDialogVm {
        pub native_table_import: bool,
        pub total_rows: Option<usize>,
        pub cancelling: bool,
        pub body_height_limit: Option<f32>,
        pub file: Option<LoadedFile>,
        pub encoding: String = "utf-8".to_owned(),
        pub delimiter: Delimiter = Delimiter::Auto,
        pub quote_char: String = "\"".to_owned(),
        pub first_row_is_header: bool = true,
        pub empty_unquoted_as: EmptyUnquotedAs = EmptyUnquotedAs::Null,
        pub sheet_name: Option<String>,
        pub parsed: Option<ImportParseResult>,
        pub parse_error_message: String,
        pub local_error: String,
        pub targets: TargetColumnsState = TargetColumnsState::default(),
        pub target_table: String,
        pub target_table_edit: TextEdit = TextEdit::new(String::new()),
        pub table_options: Vec<TableOption>,
        pub mapping_mode: MappingMode = MappingMode::Auto,
        pub overrides: Vec<(String, Option<String>)>,
        pub on_error: OnError = OnError::Stop,
        pub commit_mode: CommitMode = CommitMode::Transaction,
        pub phase: WizardPhase = WizardPhase::Config,
        pub progress: Option<ImportProgressMsg>,
        pub result: Option<ImportRunResult>,
        pub refresh_failed: bool,
        pub open_select: OpenSelect = OpenSelect::None,
    }
}

impl ImportDialogVm {
    pub fn format(&self) -> Option<ImportFormat> {
        self.file
            .as_ref()
            .and_then(|file| ImportFormat::detect(&file.name))
    }

    pub fn duplicates(&self) -> Vec<&ImportDiagnostic> {
        self.parsed
            .iter()
            .flat_map(|parsed| parsed.diagnostics.iter())
            .filter(|d| d.kind == DiagnosticKind::DuplicateColumn)
            .collect()
    }

    pub fn ragged(&self) -> Vec<&ImportDiagnostic> {
        self.parsed
            .iter()
            .flat_map(|parsed| parsed.diagnostics.iter())
            .filter(|d| d.kind == DiagnosticKind::RaggedRow)
            .collect()
    }

    pub fn blocked_by_duplicates(&self) -> bool {
        !self.duplicates().is_empty()
    }

    pub fn mapping_plan(&self) -> Option<MappingPlan> {
        let parsed = self.parsed.as_ref()?;
        if parsed.columns.is_empty() {
            return None;
        }
        let targets = self.targets.columns.as_ref()?;
        let target_names: Vec<String> = targets.iter().map(|column| column.name.clone()).collect();
        Some(plan_import_mapping(
            &parsed.columns,
            &target_names,
            self.mapping_mode,
            &self.overrides,
        ))
    }

    pub fn mapped_pairs(&self) -> Vec<(String, String)> {
        self.mapping_plan()
            .map(|plan| {
                plan.entries
                    .into_iter()
                    .filter_map(|entry| entry.target.map(|target| (entry.source, target)))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn override_target(&self, source: &str) -> Option<Option<String>> {
        self.overrides
            .iter()
            .find(|(name, _)| name == source)
            .map(|(_, target)| target.clone())
    }

    pub(crate) fn row_count(&self) -> usize {
        self.total_rows
            .unwrap_or_else(|| self.parsed.as_ref().map_or(0, |parsed| parsed.rows.len()))
    }

    pub fn can_start(&self) -> bool {
        let plan = self.mapping_plan();
        self.phase == WizardPhase::Config
            && self
                .parsed
                .as_ref()
                .is_some_and(|parsed| !parsed.rows.is_empty())
            && self.parse_error_message.is_empty()
            && !self.blocked_by_duplicates()
            && self.targets.columns.is_some()
            && self.targets.error.is_empty()
            && plan
                .as_ref()
                .is_some_and(|plan| mapping_is_executable(plan))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportAction {
    Close,
    PickFile,
    SetEncoding(String),
    SetDelimiter(Delimiter),
    SetQuoteChar(String),
    SetFirstRowIsHeader(bool),
    SetEmptyUnquotedAs(EmptyUnquotedAs),
    SetSheetName(String),
    SetTargetTable(String),
    SetMappingMode(MappingMode),
    SetOverride {
        source: String,
        target: Option<String>,
    },
    SetOnError(OnError),
    SetCommitMode(CommitMode),
    Start,
    CancelImport,
    ResetForAnother,
    SetOpenSelect(OpenSelect),
}

pub type ImportActionFn<S> = Rc<dyn Fn(&mut S, ImportAction) + 'static>;
pub type ImportVmFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut ImportDialogVm + 'static>;

pub fn make_select<S: 'static>(
    key: &str,
    labels: &[String],
    values: &[String],
    current: &str,
    label: &str,
    width: f32,
    open: bool,
    open_kind: OpenSelect,
    on_action: &Option<ImportActionFn<S>>,
    choose: impl Fn(&str) -> ImportAction + Clone + 'static,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    let mut select = crate::ui::select::Select::new(key, labels)
        .values(values)
        .selected(current)
        .label(label)
        .width(width)
        .disabled(on_action.is_none())
        .open(open);
    if let Some(callback) = on_action.clone() {
        let toggle = callback.clone();
        let kind = open_kind.clone();
        select = select.on_toggle(move |s: &mut S| {
            toggle(
                s,
                ImportAction::SetOpenSelect(if open { OpenSelect::None } else { kind.clone() }),
            )
        });
        let close = callback.clone();
        select = select
            .on_close(move |s: &mut S| close(s, ImportAction::SetOpenSelect(OpenSelect::None)));
        let chosen = callback;
        select = select.on_choose(move |s: &mut S, value: &str, _tx: &mut rune::Tx| {
            chosen(s, choose(value));
            chosen(s, ImportAction::SetOpenSelect(OpenSelect::None));
        });
    }
    select.build(kit(dark), layer)
}

pub fn build<S: 'static>(
    vm: &ImportDialogVm,
    on_action: Option<ImportActionFn<S>>,
    vm_edit: Option<ImportVmFn<S>>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    let close = emit(&on_action, ImportAction::Close);
    build_with_close(
        vm,
        on_action,
        vm_edit,
        None,
        move |state, _| close(state),
        dark,
        layer,
    );
}

pub(crate) fn build_with_close<S: 'static>(
    vm: &ImportDialogVm,
    on_action: Option<ImportActionFn<S>>,
    vm_edit: Option<ImportVmFn<S>>,
    target_field: Option<El>,
    close: impl Fn(&mut S, &mut rune::Tx) + Clone + 'static,
    dark: bool,
    layer: &mut Vec<El>,
) {
    let k = kit(dark);
    let phase = vm.phase;
    let dismiss = move |s: &mut S, tx: &mut rune::Tx| {
        if phase != WizardPhase::Running {
            close(s, tx);
        }
    };

    let row_count = vm.row_count();
    let plan_for_footer = vm.mapping_plan();
    let needs_mapping = !vm.can_start()
        && row_count > 0
        && plan_for_footer
            .as_ref()
            .is_some_and(|plan| !mapping_is_executable(plan));

    let config_actions = if phase == WizardPhase::Running {
        None
    } else {
        on_action.clone()
    };
    let mut popovers = Vec::new();
    let mut body = crate::ui::layout::flexible_column(format!("{ROOT}-wizard"))
        .px(20.0)
        .py(16.0)
        .gap(if phase == WizardPhase::Done {
            14.0
        } else {
            16.0
        })
        .child(steps::build_file_and_format(
            vm,
            &config_actions,
            dark,
            &mut popovers,
        ));
    body.push_if(needs_mapping, || {
        text(t("import.needsMapping"))
            .key(format!("{ROOT}-needs-mapping"))
            .a11y_hidden()
    });

    body.push_if(!vm.parse_error_message.is_empty(), || {
        CopyableError::new(
            format!("{ROOT}-parse-error"),
            vm.parse_error_message.clone(),
        )
        .build::<S>(k)
    });
    body.push_if(
        (vm.file.is_none() || vm.native_table_import) && !vm.local_error.is_empty(),
        || CopyableError::new(format!("{ROOT}-pick-error"), vm.local_error.clone()).build::<S>(k),
    );
    if vm.native_table_import && vm.targets.loading {
        body = body.child(text(t("import.loadingTargets")).key(format!("{ROOT}-reviewing")));
    }

    if let Some(parsed) = &vm.parsed {
        body.push_if(!parsed.columns.is_empty(), || {
            steps::build_target_and_mapping(
                vm,
                &config_actions,
                &vm_edit,
                target_field,
                dark,
                &mut popovers,
            )
        });
        if !parsed.rows.is_empty() {
            body = body.child(preview::build_preview(vm, dark));
            if vm.phase == WizardPhase::Config && vm.targets.columns.is_some() {
                body = body.child(steps::build_execution(vm, &on_action, dark));
            }
        }
    }
    body.extend_children(preview::build_progress(vm, dark));
    body.extend_children(preview::build_result::<S>(vm, dark));

    let mut dialog = Dialog::new(ROOT, t("common.importData"))
        .open(true)
        .description(t("import.description"))
        .fit()
        .width(if vm.native_table_import {
            768.0
        } else {
            DIALOG_WIDTH
        })
        .body_max_height(vm.body_height_limit.unwrap_or(448.0))
        .body_pad((0.0, 0.0))
        .body_scrollbar::<S>(&format!("{ROOT}-wizard"))
        .child(body);

    let mut dialog_kit = k.clone();
    dialog_kit.c.bg_base = k.c.surface_weak;
    dialog_kit.c.bg_icon_button_contrast = k.c.bg_accent;
    let cancel = |label| {
        let key = format!("{ROOT}-cancel");
        let button = button::extra_large(label, ButtonVariant::Outline)
            .on_press(dismiss.clone())
            .build_keyed(k, key.clone());
        crate::ui::dialog::focused_enter(button, key, dismiss.clone())
    };
    let confirm = |button: Button, action: ImportAction, enabled| {
        let key = format!("{ROOT}-confirm");
        let button = button
            .on_press(emit(&on_action, action.clone()))
            .build_keyed(&dialog_kit, key.clone());
        if enabled {
            let activated = emit(&on_action, action);
            crate::ui::dialog::focused_enter(button, key, move |state, _| activated(state))
        } else {
            button
        }
    };

    match vm.phase {
        WizardPhase::Running => {
            let key = format!("{ROOT}-cancel");
            let button = button::extra_large(t("import.cancelImport"), ButtonVariant::Outline)
                .disabled(vm.cancelling)
                .on_press(emit(&on_action, ImportAction::CancelImport))
                .build_keyed(k, key.clone());
            let button = if vm.cancelling {
                button
            } else {
                let activate = emit(&on_action, ImportAction::CancelImport);
                crate::ui::dialog::focused_enter(button, key, move |state, _| activate(state))
            };
            dialog = dialog.footer(button).footer(
                button::extra_large(t("import.importing"), ButtonVariant::Submit)
                    .icon(&ICON_LOADER2)
                    .disabled(true)
                    .build_keyed(&dialog_kit, format!("{ROOT}-confirm")),
            );
        }
        WizardPhase::Done => {
            dialog = dialog.footer(cancel(t("common.close"))).footer(confirm(
                button::extra_large(t("import.importAnother"), ButtonVariant::Submit),
                ImportAction::ResetForAnother,
                true,
            ));
        }
        WizardPhase::Config => {
            let label = if row_count > 0 {
                t("import.start").replace("{count}", &row_count.to_string())
            } else {
                t("import.import").to_owned()
            };
            let mut primary =
                button::extra_large(label, ButtonVariant::Submit).disabled(!vm.can_start());
            if needs_mapping {
                primary = primary.help(t("import.needsMapping"));
            }
            dialog = dialog.footer(cancel(t("common.cancel"))).footer(confirm(
                primary,
                ImportAction::Start,
                vm.can_start(),
            ));
        }
    }
    dialog
        .on_close_tx_with_focused_enter::<S>(dismiss)
        .build(&dialog_kit, layer);
    layer.extend(popovers);
}
