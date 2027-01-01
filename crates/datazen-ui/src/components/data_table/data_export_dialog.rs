//! T132: grid data-export dialog — port of
//! `packages/frontend/src/components/DataTable/DataExportDialog.tsx`.
//!
//! What the header menu's "Export data" opens: the format, the range, the
//! columns, and the run. The widget renders a [`DataExportVm`] and executes
//! nothing: the two React execution roads (the streaming `exportSingleTableViaRust`
//! for entire/filtered scopes, the provided-rows `resolveDataFetcher` for
//! page/selected scopes) are host concerns here — a press on **Export** hands
//! the host a complete [`DataExportRequest`] through
//! [`DataExportDialog::on_export`], and the host writes the run's outcome back
//! into the VM (`status` / `error` / `cancelling` / `partial_deleted`), the
//! same projection the batch export dialog uses. The filtered-statement
//! builder and the cancel handle are likewise the host's: the request carries
//! the scope, and the host answers a filtered run without a statement by
//! writing `t("export.filteredScopeUnavailable")` into `vm.error`.
//!
//! Structure follows React's JSX top to bottom: the three body states
//! (`success` / `aborted` / the form, which also stays mounted while
//! `exporting`) and the matching footer. The form paints, in order: the
//! locked warning, the format select with the disabled reasons under it, the
//! range select, the shared [`ExportColumnPicker`], the "will export" summary
//! and the copyable error.
//!
//! ## Keys
//!
//! | part | key |
//! |------|-----|
//! | panel / title / close / body / footer / scrim / layer | `<key>`, `<key>-title`, `<key>-close`, `<key>-body`, `<key>-footer`, `<key>-scrim`, `<key>-layer` (from [`Dialog`]) |
//! | locked warning | `<key>-locked-warning` |
//! | format | `<key>-format-field` (kit trigger `<key>-format-field-trigger`) |
//! | format disabled reason | `<key>-format-reason-<i>` (React `data-testid="export-format-disabled-reason"`) |
//! | range | `<key>-range-field` (kit trigger `<key>-range-field-trigger`) |
//! | column picker | `export-column-picker-*` ([`ExportColumnPicker`]; two pickers need distinct keys, so this port re-keys it `<key>-columns`) |
//! | summary | `<key>-summary`, `<key>-summary-format` |
//! | aborted | `<key>-aborted`, `<key>-aborted-text` (React `data-testid="export-aborted-panel"`) |
//! | success | `<key>-success-*` ([`ExportSuccessPanel`]) |
//! | error | `<key>-error`, `-error-text`, `-error-copy` (from [`CopyableError`]) |
//! | footer | `<key>-footer-close`, `<key>-footer-cancel-export`, `<key>-footer-cancel`, `<key>-footer-export` |
//!
//! All colours, type and radii come from the kit palette; there are no raw
//! colour literals here.
//!
//! ## Deliberate deviations from the React source
//!
//! * **The kit `Select` has no per-option disabled state**, so a disabled
//!   format or the zero-selection "selected rows" scope cannot be greyed out
//!   inside the listbox. The pick is refused instead (React's own defensive
//!   rule for disabled formats arriving from keyboard input on the raw
//!   select), and the disabled formats' reasons stay on screen below the
//!   select the whole time the range makes them unavailable — the DBR-06
//!   behaviour that matters is the reason, not the grey-out.
//! * **Reset-on-open keeps the format.** React's `useEffect` on `open` resets
//!   status, error, cancelling, partial-file state, scope and columns — the
//!   format survives a close/reopen cycle in React, so it survives here.
//! * **The row projection is the host's.** The request carries both names
//!   and display column ordinals; the host owns the rows (in its `S`).
//!   Result aliases may repeat without making the chosen positions ambiguous.
//! * **Escape during a run closes the dialog**, exactly as React's `onClose`
//!   does (only the footer's secondary button is disabled while exporting);
//!   the batch export dialog guards this, the grid dialog does not.
//! * The summary counts render as plain numbers (React interpolates JS
//!   numbers with no grouping into `export.willExport`).

use crate::ui::prelude::*;
use std::rc::Rc;

use rune::el;

use crate::components::connection::batch_export_dialog::{DataExportCapability, DataFormat};
use crate::components::data_table::data_export_dialog_options::{
    build_format_options, build_scope_options, disabled_reason_keys, format_availability, format_option, ExportScope,
};
use crate::components::export::export_column_picker::{
    ExportColumnPicker, ExportColumnPickerColumn, IsSelectedFn, PickerActionFn, ToggleColumnFn,
};
use crate::components::export::export_success_panel::ExportSuccessPanel;
use crate::ui::copyable::CopyableError;
use crate::ui::dialog::{focused_enter, Dialog};
use crate::ui::select::Select;

pub use crate::components::export::ExportFormStatus as DataExportStatus;

/// The `ColumnDef` slice the dialog needs: a name, its optional data-type
/// label, in display order (the export writes the picked columns in exactly
/// this order).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataExportColumn {
    pub name: String,
    pub col_type: Option<String>,
    picker_identity: Option<(String, usize)>,
}

impl DataExportColumn {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            col_type: None,
            picker_identity: None,
        }
    }

    pub(crate) fn with_picker_identity(mut self, key: String, display_position: usize) -> Self {
        self.picker_identity = Some((key, display_position));
        self
    }

    pub(crate) fn selection_key(&self) -> &str {
        self.picker_identity
            .as_ref()
            .map_or(self.name.as_str(), |(key, _)| key.as_str())
    }

    pub fn with_type(mut self, col_type: impl Into<String>) -> Self {
        self.col_type = Some(col_type.into());
        self
    }
}

/// Everything the dialog renders. The host keeps this in the app state `S`
/// and projects it here; every interaction is a callback that mutates `S`.
#[derive(Clone, Debug)]
pub struct DataExportVm {
    pub open: bool,
    /// Bumped on each open so the body's scroll viewport resets (from [`Dialog`]).
    pub open_epoch: u64,
    /// The table being exported; React's default `'data'` is the "no table"
    /// placeholder (it suppresses the description and the entire-table scope).
    pub table_name: String,
    pub database_type: Option<String>,
    /// The connection the streaming scopes run through; `None` on the
    /// provided-only paths.
    pub db_session_id: Option<String>,
    /// The server's row count for the entire-table scope's label; unknown
    /// renders the plain label (React's `total == null`).
    pub total_rows: Option<u64>,
    /// The table's primary-key column names, when the caller knows them.
    pub primary_key_columns: Vec<String>,
    /// The grid's columns, in display order.
    pub columns: Vec<DataExportColumn>,
    /// How many rows the grid has loaded (the page scope's count).
    pub rows_len: usize,
    /// How many rows the grid has marked selected (the selected scope's
    /// count; the row set itself stays in the host's `S`).
    pub selected_rows_len: usize,
    /// The scope the dialog opens with (DB-15: the filter panel's "Export…"
    /// exit preselects `filtered_table`); `None` opens on the page scope.
    pub initial_scope: Option<ExportScope>,
    /// Whether the host can build the filtered statement (DB-15: the filtered
    /// scope exists exactly when its builder does).
    pub has_filtered_builder: bool,
    /// Driver data-export capability; `none` locks the dialog entirely.
    pub capability: DataExportCapability,
    /// React's `IS_DESKTOP_BUILD`: the native build is the desktop one, so
    /// the default is `true` (tests flip it to check the web option sets).
    pub is_desktop: bool,
    pub format: DataFormat,
    pub scope: ExportScope,
    /// The picked column identities (the name by default, or a host key);
    /// the export writes them in `columns`' display order.
    pub selected_cols: Vec<String>,
    pub status: DataExportStatus,
    /// The cancel was asked for; the run is winding down (DBR-06, restored).
    pub cancelling: bool,
    /// Whether the aborted run's partial file was deleted (reported honestly).
    pub partial_deleted: bool,
    pub error: Option<String>,
    /// Whether the kit format listbox is open (React's `Select` owns this
    /// internally).
    pub format_open: bool,
    /// Whether the kit range listbox is open.
    pub scope_open: bool,
}

impl Default for DataExportVm {
    fn default() -> Self {
        Self {
            open: false,
            open_epoch: 0,
            table_name: "data".to_owned(),
            database_type: None,
            db_session_id: None,
            total_rows: None,
            primary_key_columns: Vec::new(),
            columns: Vec::new(),
            rows_len: 0,
            selected_rows_len: 0,
            initial_scope: None,
            has_filtered_builder: false,
            capability: DataExportCapability::default(),
            is_desktop: true,
            format: DataFormat::Csv,
            scope: ExportScope::default(),
            selected_cols: Vec::new(),
            status: DataExportStatus::default(),
            cancelling: false,
            partial_deleted: false,
            error: None,
            format_open: false,
            scope_open: false,
        }
    }
}

impl DataExportVm {
    /// React's `useEffect` on open: clear all run state, take the caller's
    /// preferred scope, and re-pick every column (DBR-06). The format
    /// deliberately survives, as in React — the effect does not touch it.
    pub fn reset_on_open(&mut self) {
        self.status = DataExportStatus::Form;
        self.error = None;
        self.cancelling = false;
        self.partial_deleted = false;
        self.scope = self.initial_scope.unwrap_or_default();
        self.select_all_columns();
        self.format_open = false;
        self.scope_open = false;
    }

    /// Shared selector state; each real owner still owns the dialog lease
    /// and validates the export request against the loaded data or artifact.
    pub(crate) fn pick_scope(&mut self, scope: ExportScope) {
        self.scope = scope;
        self.scope_open = false;
    }

    pub(crate) fn toggle_scope_menu(&mut self) {
        self.scope_open = !self.scope_open;
        self.format_open = false;
    }

    pub(crate) fn pick_format(&mut self, format: DataFormat) {
        self.format = format;
        self.format_open = false;
    }

    pub(crate) fn toggle_format_menu(&mut self) {
        self.format_open = !self.format_open;
        self.scope_open = false;
    }

    pub(crate) fn is_column_selected(&self, key: &str) -> bool {
        self.selected_cols.iter().any(|column| column == key)
    }

    pub(crate) fn toggle_column(&mut self, key: String) {
        if let Some(index) = self.selected_cols.iter().position(|column| column == &key) {
            self.selected_cols.remove(index);
        } else {
            self.selected_cols.push(key);
        }
    }

    pub(crate) fn select_all_columns(&mut self) {
        self.selected_cols = self
            .columns
            .iter()
            .map(|column| column.selection_key().to_owned())
            .collect();
    }

    /// React's `exportLocked`: the driver allows no data export at all.
    pub fn export_locked(&self) -> bool {
        self.capability == DataExportCapability::None
    }

    /// React's `allowEntire`: an unlocked driver that can pull whole tables,
    /// over a live session, on a real table (not the `'data'` placeholder).
    pub fn allow_entire(&self) -> bool {
        !self.export_locked()
            && self.capability.supports_full_table()
            && self.db_session_id.is_some()
            && self.table_name != "data"
    }

    /// React's `allowFiltered`: the filtered scope exists exactly when its
    /// statement builder does (DB-15).
    pub fn allow_filtered(&self) -> bool {
        !self.export_locked() && self.db_session_id.is_some() && self.has_filtered_builder
    }

    /// The scope the dialog settles on: React's effect drops an impossible
    /// preferred value back to the page scope, which every driver serves.
    /// Derived, so it also covers a capability/session flip mid-dialog.
    pub fn settled_scope(&self) -> ExportScope {
        match self.scope {
            ExportScope::EntireTable if !self.allow_entire() => ExportScope::CurrentPage,
            ExportScope::FilteredTable if !self.allow_filtered() => ExportScope::CurrentPage,
            scope => scope,
        }
    }

    /// The format the dialog settles on: an unavailable format (the scope
    /// became streaming, or no key column) falls back to CSV instead of
    /// keeping a disabled selection (DBR-06).
    pub fn settled_format(&self) -> DataFormat {
        if format_availability(
            self.format,
            self.settled_scope().is_streaming(),
            self.is_desktop,
            self.has_key_column(),
        ).disabled {
            DataFormat::Csv
        } else {
            self.format
        }
    }

    /// React's `hasKeyColumn`: SQL UPDATE needs one for its WHERE.
    pub fn has_key_column(&self) -> bool {
        !self.primary_key_columns.is_empty()
    }

    /// The picked columns, in display order — the order the export writes
    /// (DBR-06, restored).
    pub fn selected_column_names(&self) -> Vec<String> {
        self.selected_column_indices()
            .into_iter()
            .map(|index| self.columns[index].name.clone())
            .collect()
    }

    pub fn selected_column_indices(&self) -> Vec<usize> {
        self.columns
            .iter()
            .enumerate()
            .filter_map(|(index, column)| {
                self.is_column_selected(column.selection_key()).then_some(index)
            })
            .collect()
    }

    /// React's `rowCount` summary: streaming scopes report the server's total
    /// (or the loaded rows until it answers); the selected scope reports the
    /// selection; everything else reports the loaded rows.
    pub fn row_count(&self) -> usize {
        let scope = self.settled_scope();
        if scope.is_streaming() {
            return self.total_rows.unwrap_or(self.rows_len as u64) as usize;
        }
        if scope == ExportScope::Selected && self.selected_rows_len > 0 {
            return self.selected_rows_len;
        }
        self.rows_len
    }

    /// React's export-button `disabled`: no double runs, no locked exports, no
    /// empty row sets on the provided scopes, no empty column selection (an
    /// empty selection exports nothing; the button says so instead of
    /// writing a header-only file, DBR-06).
    pub fn export_disabled(&self) -> bool {
        let scope = self.settled_scope();
        self.status == DataExportStatus::Exporting
            || self.export_locked()
            || (!scope.is_streaming() && self.rows_len == 0)
            || (scope == ExportScope::Selected && self.selected_rows_len == 0)
            || self.selected_column_indices().is_empty()
    }
}

/// The complete argument both React export paths build from: what to export,
/// in what format, and which columns in which order. The host owns the rows,
/// the connection state and the save target; it answers the run by writing
/// the VM's `status` / `error` / `cancelling` / `partial_deleted`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataExportRequest {
    pub scope: ExportScope,
    pub format: DataFormat,
    /// The picked column names, in display order — what the export writes and
    /// the host projects the rows onto.
    pub columns: Vec<String>,
    /// Chosen display ordinals, independent of duplicate result headers.
    pub column_indices: Vec<usize>,
    /// React's `primaryKeyColumns?.[0]`: the SQL UPDATE key (None falls back to
    /// the first column, the old frontend rule).
    pub primary_key: Option<String>,
    pub table_name: String,
    pub database_type: Option<String>,
    pub db_session_id: Option<String>,
}

pub type CloseFn<S> = Rc<dyn Fn(&mut S) + 'static>;
pub type ScopeFn<S> = Rc<dyn Fn(&mut S, ExportScope) + 'static>;
pub type FormatFn<S> = Rc<dyn Fn(&mut S, DataFormat) + 'static>;
pub type CopyFn<S> = Rc<dyn Fn(&mut S, &mut Tx) + 'static>;

/// Builder for the dialog, generic over the app state `S` that owns the VM.
/// The picker's three actions and its selection probe are plain function
/// pointers into `S` (the picker's own API); the select and button callbacks
/// are `Rc` closures, the same split the batch export dialog uses.
pub struct DataExportDialog<'a, S: 'static> {
    key: &'a str,
    vm: &'a DataExportVm,
    picker_is_selected: Option<IsSelectedFn<S>>,
    picker_toggle: Option<ToggleColumnFn<S>>,
    picker_select_all: Option<PickerActionFn<S>>,
    picker_clear_all: Option<PickerActionFn<S>>,
    picker_reset_default: Option<PickerActionFn<S>>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for DataExportDialog<'_, S> {
        on_close_tx(&mut S, &mut Tx);
        /// React's `handleScopeChange` (minus the disabled pick, refused here).
        on_scope_change(&mut S, ExportScope);
        /// The range listbox's open state (the kit keeps it on the app's `S`).
        on_scope_open(&mut S);
        on_scope_close(&mut S);
        /// React's `handleFormatChange` (minus the disabled pick, refused here).
        on_format_change(&mut S, DataFormat);
        on_format_open(&mut S);
        on_format_close(&mut S);
        on_export_tx(&mut S, &mut Tx, DataExportRequest);
        /// React's `handleCancelExport`: the host sets `cancelling` and cancels
        /// its run handle.
        on_cancel_export(&mut S);
        /// The error text's copy button.
        on_copy_error(&mut S, &mut Tx);
    }
}

impl<'a, S: 'static> DataExportDialog<'a, S> {
    pub fn new(key: &'a str, vm: &'a DataExportVm) -> Self {
        Self {
            callbacks: Callbacks::default(),
            key,
            vm,
            picker_is_selected: None,
            picker_toggle: None,
            picker_select_all: None,
            picker_clear_all: None,
            picker_reset_default: None,
        }
    }

    pub fn on_close(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.callbacks.on_close_tx = Some(Rc::new(move |state, _| f(state)));
        self
    }

    /// React's `handleExport`, projected: the host receives the request and
    /// runs it (streaming or provided), writing the outcome into the VM.
    pub fn on_export(mut self, f: impl Fn(&mut S, DataExportRequest) + 'static) -> Self {
        self.callbacks.on_export_tx = Some(Rc::new(move |state, _, request| f(state, request)));
        self
    }

    crate::ui::setters! {
        /// The picker's `selected.has(name)` probe into `S`.
        pub picker_is_selected: IsSelectedFn<S> => Some;
    }

    /// The picker's `onToggle(name)`.
    pub fn picker_on_toggle(mut self, f: ToggleColumnFn<S>) -> Self {
        self.picker_toggle = Some(f);
        self
    }

    /// The picker's `onSelectAll`.
    pub fn picker_on_select_all(mut self, f: PickerActionFn<S>) -> Self {
        self.picker_select_all = Some(f);
        self
    }

    /// The picker's `onClearAll`.
    pub fn picker_on_clear_all(mut self, f: PickerActionFn<S>) -> Self {
        self.picker_clear_all = Some(f);
        self
    }

    /// The picker's `onResetDefault`.
    pub fn picker_on_reset_default(mut self, f: PickerActionFn<S>) -> Self {
        self.picker_reset_default = Some(f);
        self
    }

    /// Builds the dialog into the overlay `layer`, mirroring React's JSX.
    /// Needs `s` only for the picker's per-row selection probe.
    pub fn build(self, s: &S, dark: bool, layer: &mut Vec<El>) {
        let vm = self.vm;
        if !vm.open {
            return;
        }
        let k = kit(dark);
        let mut appearance = k.clone();
        appearance.c.bg_base = appearance.c.surface_weak;
        appearance.c.bg_icon_button_contrast = appearance.c.bg_accent;
        appearance.c.submit_highlight = rune::Color::TRANSPARENT;
        let key = self.key;
        let settled = matches!(
            vm.status,
            DataExportStatus::Success | DataExportStatus::Aborted
        );
        let exporting = vm.status == DataExportStatus::Exporting;

        let mut dialog = Dialog::new(key, t("common.exportData"))
            .open_at(vm.open_epoch)
            // React's dialog panel: `w-full max-w-xl`.
            .width(576.0)
            .fit()
            .body_max_height(440.0)
            .footer_height(60.0);
        // React shows the description only for a real table.
        if vm.table_name != "data" {
            dialog = dialog.description(t("export.description").replace("{table}", &vm.table_name));
        }

        for footer in self.footer(&appearance, settled, exporting) {
            dialog = dialog.footer(footer);
        }
        for child in self.body(s, k, dark, settled, layer) {
            dialog = dialog.child(child);
        }

        // React wires `onClose` straight through: Escape / scrim / header
        // close all close the dialog even mid-run (only the footer's
        // secondary button is disabled while exporting).
        let close = self.callbacks.on_close_tx.clone();
        dialog = dialog.on_close_tx_with_focused_enter(move |state: &mut S, tx| {
            if let Some(close) = &close {
                close(state, tx);
            }
        });
        dialog.build(&appearance, layer);
    }

    // ---- footer ---------------------------------------------------------------

    // reachable only through `build`
    fn footer(&self, k: &Kit, settled: bool, exporting: bool) -> Vec<El> {
        let key = self.key;
        let vm = self.vm;

        if settled {
            return vec![footer_button(
                k,
                format!("{key}-footer-close"),
                t("common.close"),
                ButtonVariant::Submit,
                false,
                self.callbacks.on_close_tx.clone(),
            )];
        }

        let mut buttons = Vec::new();
        // React offers cancellation of in-flight streaming exports on desktop.
        if vm.settled_scope().is_streaming() && vm.is_desktop {
            let label = if vm.cancelling {
                t("export.cancelling")
            } else {
                t("export.cancelExport")
            };
            let cancel =
                self.callbacks.on_cancel_export.clone().map(|cancel| {
                    Rc::new(move |state: &mut S, _: &mut Tx| cancel(state)) as CopyFn<S>
                });
            buttons.push(footer_button(
                k,
                format!("{key}-footer-cancel-export"),
                label,
                ButtonVariant::Outline,
                !exporting || vm.cancelling,
                cancel,
            ));
        }

        buttons.push(footer_button(
            k,
            format!("{key}-footer-cancel"),
            t("common.cancel"),
            ButtonVariant::Outline,
            exporting,
            self.callbacks.on_close_tx.clone(),
        ));

        let label = if exporting {
            t("export.exporting")
        } else {
            t("export.export")
        };
        let export = self.callbacks.on_export_tx.clone().map(|export| {
            let request = DataExportRequest {
                scope: vm.settled_scope(),
                format: vm.settled_format(),
                columns: vm.selected_column_names(),
                column_indices: vm.selected_column_indices(),
                primary_key: vm.primary_key_columns.first().cloned(),
                table_name: vm.table_name.clone(),
                database_type: vm.database_type.clone(),
                db_session_id: vm.db_session_id.clone(),
            };
            Rc::new(move |state: &mut S, tx: &mut Tx| export(state, tx, request.clone()))
                as CopyFn<S>
        });
        buttons.push(footer_button(
            k,
            format!("{key}-footer-export"),
            label,
            ButtonVariant::Submit,
            vm.export_disabled(),
            export,
        ));
        buttons
    }

    // ---- body ------------------------------------------------------------------

    // reachable only through `build`
    fn body(&self, s: &S, k: &Kit, dark: bool, settled: bool, layer: &mut Vec<El>) -> Vec<El> {
        let key = self.key;
        let vm = self.vm;

        if settled {
            let mut body = Vec::new();
            if vm.status == DataExportStatus::Success {
                // React: <ExportSuccessPanel message={t('export.success')} />
                body.push(
                    ExportSuccessPanel::new(format!("{key}-success"), t("export.success"))
                        .build(dark),
                );
            } else {
                // React: the aborted panel reports what happened to the
                // partial file, as the backend answered.
                body.push(
                    el().key(format!("{key}-aborted"))
                        .fit_width()
                        .framed(k, k.radius.md, k.c.surface_base)
                        .px(12.0)
                        .py(8.0)
                        .child(
                            typography::caption(
                                k,
                                if vm.partial_deleted {
                                    t("export.cancelledPartialDeleted")
                                } else {
                                    t("export.cancelledPartialKept")
                                },
                            )
                            .key(format!("{key}-aborted-text"))
                            .min_w(0.0)
                            .wrap(),
                        ),
                );
            }
            return body;
        }

        // The form (React's `space-y-4`); it stays mounted while exporting.
        let mut form = layout::flexible_stack(format!("{key}-form"), 16.0);

        // The locked warning (React's amber inline notice).
        if vm.export_locked() {
            form = form.child(
                el().key(format!("{key}-locked-warning"))
                    .fit_width()
                    .radius(k.radius.md)
                    .border(1.0, k.c.warning.border)
                    .fill(k.alpha(k.c.warning.bg, 0.1))
                    .px(12.0)
                    .py(8.0)
                    .child(
                        typography::warning_caption(k, t("export.disabledByDriver"))
                            .key(format!("{key}-locked-warning-text"))
                            .min_w(0.0)
                            .wrap(),
                    ),
            );
        }

        // The format select with the disabled reasons under it.
        form = form.child(self.format_block(k, layer));

        // The range select.
        form = form.child(self.range_block(k, layer));

        // The column picker (React shares one picker between both export
        // dialogs; its key sits under this dialog's prefix).
        form.extend_children(self.picker(s, dark));

        // The "will export" summary.
        form = form.child(self.summary(k));

        // The copyable error.
        if let Some(message) = vm.error.clone() {
            let mut error = CopyableError::new(format!("{key}-error"), message).copy_button(true);
            if let Some(cb) = self.callbacks.on_copy_error.clone() {
                error = error.on_copy_tx(move |state: &mut S, tx: &mut Tx| cb(state, tx));
            }
            form = form.child(error.build::<S>(k));
        }

        vec![form]
    }

    // reachable only through `build`
    fn format_block(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let key = self.key;
        let vm = self.vm;
        let options = build_format_options(vm.settled_scope(), vm.is_desktop, vm.has_key_column());
        let mut select = Select::from_pairs(
            format!("{key}-format-field"),
            options.iter().map(|o| (o.format.value(), o.format.label())),
        )
        .current(Some(vm.settled_format().label()))
        .label(t("export.format"))
        .open(vm.format_open);
        if let Some(cb) = self.callbacks.on_format_open.clone() {
            select = select.on_toggle(move |s: &mut S| cb(s));
        }
        if let Some(cb) = self.callbacks.on_format_close.clone() {
            select = select.on_close(move |s: &mut S| cb(s));
        }
        if let Some(cb) = self.callbacks.on_format_change.clone() {
            let refused = options.clone();
            select = select.on_choose(move |s: &mut S, value: &str, _tx: &mut Tx| {
                let format = DataFormat::from_value(value);
                // A disabled option can still arrive from keyboard input on
                // the raw select — ignore it (React's own guard).
                if format_option(&refused, format).is_some_and(|o| o.disabled) {
                    return;
                }
                cb(s, format);
            });
        }
        let mut block = layout::flexible_stack(format!("{key}-format"), 4.0)
            .child(typography::caption(k, t("export.format")))
            .child(select.build(k, layer));
        // The disabled formats' reasons, each shown once, on screen the
        // whole time the range makes them unavailable (DBR-06).
        for (i, reason) in disabled_reason_keys(&options).into_iter().enumerate() {
            block = block.child(
                typography::faint_caption(k, t(reason))
                    .key(format!("{key}-format-reason-{i}"))
                    .fit_width()
                    .wrap(),
            );
        }
        block
    }

    // reachable only through `build`
    fn range_block(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let key = self.key;
        let vm = self.vm;
        let options = build_scope_options(
            vm.rows_len,
            vm.selected_rows_len,
            vm.allow_entire().then(|| vm.total_rows),
            vm.allow_filtered(),
        );
        let mut select = Select::from_pairs(
            format!("{key}-range-field"),
            options.iter().map(|o| (o.scope.value(), &o.label)),
        )
        .selected_or(vm.settled_scope().value(), None)
        .label(t("export.range"))
        .open(vm.scope_open);
        if let Some(cb) = self.callbacks.on_scope_open.clone() {
            select = select.on_toggle(move |s: &mut S| cb(s));
        }
        if let Some(cb) = self.callbacks.on_scope_close.clone() {
            select = select.on_close(move |s: &mut S| cb(s));
        }
        if let Some(cb) = self.callbacks.on_scope_change.clone() {
            let refused = options.clone();
            select = select.on_choose(move |s: &mut S, value: &str, _tx: &mut Tx| {
                let scope = ExportScope::from_value(value);
                // The zero-selection "selected rows" option is refused, the
                // same way a disabled format is (see the module docs).
                if refused.iter().any(|o| o.scope == scope && o.disabled) {
                    return;
                }
                cb(s, scope);
            });
        }
        layout::flexible_stack(format!("{key}-range"), 4.0)
            .child(typography::caption(k, t("export.range")))
            .child(select.build(k, layer))
    }

    // reachable only through `build`
    fn picker(&self, s: &S, dark: bool) -> Option<El> {
        let vm = self.vm;
        let is_selected = self.picker_is_selected?;
        let toggle = self.picker_toggle?;
        let select_all = self.picker_select_all?;
        let clear_all = self.picker_clear_all?;
        let reset_default = self.picker_reset_default?;

        let mut seen = std::collections::HashSet::new();
        let columns: Vec<ExportColumnPickerColumn> = vm
            .columns
            .iter()
            .filter(|column| seen.insert(column.selection_key()))
            .map(|c| {
                let mut column = if let Some((key, position)) = &c.picker_identity {
                    ExportColumnPickerColumn::new(format!("{} ({position})", c.name))
                        .with_identity(key.clone())
                } else {
                    ExportColumnPickerColumn::new(c.name.clone())
                };
                if let Some(col_type) = &c.col_type {
                    column = column.with_type(col_type.clone());
                }
                if vm.primary_key_columns.iter().any(|pk| pk == &c.name) {
                    column = column.primary_key();
                }
                column
            })
            .collect();
        Some(
            ExportColumnPicker::new(
                columns,
                is_selected,
                toggle,
                select_all,
                clear_all,
                reset_default,
            )
            .key(format!("{}-columns", self.key))
            .build(s, dark),
        )
    }

    // reachable only through `build`
    fn summary(&self, k: &Kit) -> El {
        let key = self.key;
        let vm = self.vm;
        let cols = vm.selected_column_indices().len();
        let text_line = t("export.willExport")
            .replace("{rows}", &vm.row_count().to_string())
            .replace("{cols}", &cols.to_string());
        layout::flexible_row(format!("{key}-summary"))
            .items_center()
            .framed(k, k.radius.md, k.c.surface_base)
            .px(12.0)
            .py(8.0)
            .gap(6.0)
            .child(
                typography::caption(k, format!("{text_line}, {}", t("export.formatAs")))
                    .key(format!("{key}-summary-line"))
                    .min_w(0.0)
                    .wrap(),
            )
            .child(
                typography::strong_caption(k, vm.settled_format().label())
                    .key(format!("{key}-summary-format"))
                    .min_w(0.0),
            )
    }
}

fn footer_button<S: 'static>(
    kit: &Kit,
    key: String,
    label: &str,
    variant: ButtonVariant,
    disabled: bool,
    action: Option<CopyFn<S>>,
) -> El {
    let button = button::extra_large(label, variant).disabled(disabled);
    if let Some(action) = action.filter(|_| !disabled) {
        let press = action.clone();
        let button = button
            .on_press(move |state: &mut S, tx: &mut rune::Tx| press(state, tx))
            .build_keyed(kit, key.clone());
        focused_enter(button, key, move |state, tx| action(state, tx))
    } else {
        button.build_keyed(kit, key)
    }
}

#[cfg(test)]
mod form_actions_tests;
