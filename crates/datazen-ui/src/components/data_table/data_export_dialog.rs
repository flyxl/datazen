use crate::ui::prelude::*;
use std::rc::Rc;

use rune::el;

use crate::components::connection::batch_export_dialog::{DataExportCapability, DataFormat};
use crate::components::data_table::data_export_dialog_options::{
    build_format_options, build_scope_options, disabled_reason_keys, format_availability,
    format_option, ExportScope,
};
use crate::components::export::export_column_picker::{
    ExportColumnPicker, ExportColumnPickerColumn, IsSelectedFn, PickerActionFn, ToggleColumnFn,
};
use crate::components::export::export_success_panel::ExportSuccessPanel;
use crate::ui::copyable::CopyableError;
use crate::ui::dialog::{focused_enter, Dialog};
use crate::ui::select::Select;

pub use crate::components::export::ExportFormStatus as DataExportStatus;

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

#[derive(Clone, Debug)]
pub struct DataExportVm {
    pub open: bool,
    pub open_epoch: u64,
    pub table_name: String,
    pub database_type: Option<String>,
    pub db_session_id: Option<String>,
    pub total_rows: Option<u64>,
    pub primary_key_columns: Vec<String>,
    pub verified_sql_update_available: bool,
    pub columns: Vec<DataExportColumn>,
    pub rows_len: usize,
    pub selected_rows_len: usize,
    pub initial_scope: Option<ExportScope>,
    pub has_filtered_builder: bool,
    pub capability: DataExportCapability,
    pub is_desktop: bool,
    pub format: DataFormat,
    pub scope: ExportScope,
    pub selected_cols: Vec<String>,
    pub status: DataExportStatus,
    pub cancelling: bool,
    pub partial_deleted: bool,
    pub error: Option<String>,
    pub format_open: bool,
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
            verified_sql_update_available: false,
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

    pub fn export_locked(&self) -> bool {
        self.capability == DataExportCapability::None
    }

    pub fn allow_entire(&self) -> bool {
        !self.export_locked()
            && self.capability.supports_full_table()
            && self.db_session_id.is_some()
            && self.table_name != "data"
    }

    pub fn allow_filtered(&self) -> bool {
        !self.export_locked() && self.db_session_id.is_some() && self.has_filtered_builder
    }

    pub fn settled_scope(&self) -> ExportScope {
        match self.scope {
            ExportScope::EntireTable if !self.allow_entire() => ExportScope::CurrentPage,
            ExportScope::FilteredTable if !self.allow_filtered() => ExportScope::CurrentPage,
            scope => scope,
        }
    }

    pub fn settled_format(&self) -> DataFormat {
        if self.format == DataFormat::SqlUpdate
            && self.verified_sql_update_available
            && !self.primary_key_columns.is_empty()
        {
            return self.format;
        }
        if format_availability(
            self.format,
            self.settled_scope().is_streaming(),
            self.is_desktop,
            self.has_key_column(),
        )
        .disabled
        {
            DataFormat::Csv
        } else {
            self.format
        }
    }

    pub fn has_key_column(&self) -> bool {
        self.verified_sql_update_available
            && !self.primary_key_columns.is_empty()
            && self.primary_key_columns.iter().all(|key| {
                self.columns.iter().any(|column| {
                    &column.name == key && self.is_column_selected(column.selection_key())
                })
            })
    }

    fn valid_update_projection(&self) -> bool {
        self.has_key_column()
            && self.columns.iter().any(|column| {
                self.is_column_selected(column.selection_key())
                    && !self.primary_key_columns.contains(&column.name)
            })
    }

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
                self.is_column_selected(column.selection_key())
                    .then_some(index)
            })
            .collect()
    }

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

    pub fn export_disabled(&self) -> bool {
        let scope = self.settled_scope();
        self.status == DataExportStatus::Exporting
            || self.export_locked()
            || (!scope.is_streaming() && self.rows_len == 0)
            || (scope == ExportScope::Selected && self.selected_rows_len == 0)
            || self.selected_column_indices().is_empty()
            || (self.format == DataFormat::SqlUpdate && !self.valid_update_projection())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataExportRequest {
    pub scope: ExportScope,
    pub format: DataFormat,
    pub columns: Vec<String>,
    pub column_indices: Vec<usize>,
    pub primary_key: Option<String>,
    pub table_name: String,
    pub database_type: Option<String>,
    pub db_session_id: Option<String>,
}

pub type CloseFn<S> = Rc<dyn Fn(&mut S) + 'static>;
pub type ScopeFn<S> = Rc<dyn Fn(&mut S, ExportScope) + 'static>;
pub type FormatFn<S> = Rc<dyn Fn(&mut S, DataFormat) + 'static>;
pub type CopyFn<S> = Rc<dyn Fn(&mut S, &mut Tx) + 'static>;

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
        on_scope_change(&mut S, ExportScope);
        on_scope_open(&mut S);
        on_scope_close(&mut S);
        on_format_change(&mut S, DataFormat);
        on_format_open(&mut S);
        on_format_close(&mut S);
        on_export_tx(&mut S, &mut Tx, DataExportRequest);
        on_cancel_export(&mut S);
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

    pub fn on_export(mut self, f: impl Fn(&mut S, DataExportRequest) + 'static) -> Self {
        self.callbacks.on_export_tx = Some(Rc::new(move |state, _, request| f(state, request)));
        self
    }

    crate::ui::setters! {
        pub picker_is_selected: IsSelectedFn<S> => Some;
    }

    pub fn picker_on_toggle(mut self, f: ToggleColumnFn<S>) -> Self {
        self.picker_toggle = Some(f);
        self
    }

    pub fn picker_on_select_all(mut self, f: PickerActionFn<S>) -> Self {
        self.picker_select_all = Some(f);
        self
    }

    pub fn picker_on_clear_all(mut self, f: PickerActionFn<S>) -> Self {
        self.picker_clear_all = Some(f);
        self
    }

    pub fn picker_on_reset_default(mut self, f: PickerActionFn<S>) -> Self {
        self.picker_reset_default = Some(f);
        self
    }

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
            .width(576.0)
            .fit()
            .body_max_height(440.0)
            .footer_height(60.0);
        if vm.table_name != "data" {
            dialog = dialog.description(t("export.description").replace("{table}", &vm.table_name));
        }

        for footer in self.footer(&appearance, settled, exporting) {
            dialog = dialog.footer(footer);
        }
        for child in self.body(s, k, dark, settled, layer) {
            dialog = dialog.child(child);
        }

        let close = self.callbacks.on_close_tx.clone();
        dialog = dialog.on_close_tx_with_focused_enter(move |state: &mut S, tx| {
            if let Some(close) = &close {
                close(state, tx);
            }
        });
        dialog.build(&appearance, layer);
    }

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

    fn body(&self, s: &S, k: &Kit, dark: bool, settled: bool, layer: &mut Vec<El>) -> Vec<El> {
        let key = self.key;
        let vm = self.vm;

        if settled {
            let mut body = Vec::new();
            if vm.status == DataExportStatus::Success {
                body.push(
                    ExportSuccessPanel::new(format!("{key}-success"), t("export.success"))
                        .build(dark),
                );
            } else {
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

        let mut form = layout::flexible_stack(format!("{key}-form"), 16.0);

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

        form = form.child(self.format_block(k, layer));

        form = form.child(self.range_block(k, layer));

        form.extend_children(self.picker(s, dark));

        form = form.child(self.summary(k));

        if let Some(message) = vm.error.clone() {
            let mut error = CopyableError::new(format!("{key}-error"), message).copy_button(true);
            if let Some(cb) = self.callbacks.on_copy_error.clone() {
                error = error.on_copy_tx(move |state: &mut S, tx: &mut Tx| cb(state, tx));
            }
            form = form.child(error.build::<S>(k));
        }

        vec![form]
    }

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
                if format_option(&refused, format).is_some_and(|o| o.disabled) {
                    return;
                }
                cb(s, format);
            });
        }
        let mut block = layout::flexible_stack(format!("{key}-format"), 4.0)
            .child(typography::caption(k, t("export.format")))
            .child(select.build(k, layer));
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
