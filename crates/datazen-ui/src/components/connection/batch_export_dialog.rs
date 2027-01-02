use crate::ui::prelude::*;
use std::rc::Rc;

use rune::el;

use crate::components::connection::batch_export_parts::{
    FormatSelector, ModeOptions, OutputOptions, TableSelection,
};
use crate::icons::ICON_CHECK;
use crate::ui::copyable::CopyableError;
use crate::ui::dialog::Dialog;
use crate::ui::spinner::{Spinner, SpinnerSize, SpinnerTone, SpinnerVariant};

pub use crate::components::export::ExportFormStatus as BatchExportStatus;

pub use datazen_ui_api::native_batch_export::{BatchExportMode, DataFormat, OutputMode};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DataExportCapability {
    None,
    LoadedOnly,
    #[default]
    FullTable,
}

impl DataExportCapability {
    pub fn supports_full_table(self) -> bool {
        matches!(self, Self::FullTable)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportProgress {
    pub current: usize,
    pub total: usize,
    pub table_name: Option<String>,
    pub rows_written: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportRequest {
    pub selected_tables: Vec<String>,
    pub mode: BatchExportMode,
    pub data_format: DataFormat,
    pub output_mode: OutputMode,
}

#[derive(Clone, Debug)]
pub struct BatchExportVm {
    pub open: bool,
    pub open_epoch: u64,
    pub db_session_id: String,
    pub database_type: Option<String>,
    pub database: Option<String>,
    pub schema: Option<String>,
    pub tables: Vec<String>,
    pub initial_selected: Vec<String>,
    pub selected: Vec<String>,
    pub mode: BatchExportMode,
    pub data_format: DataFormat,
    pub output_mode: OutputMode,
    pub status: BatchExportStatus,
    pub cancelling: bool,
    pub partial_deleted: bool,
    pub progress: Option<ExportProgress>,
    pub error: Option<String>,
    pub capability: DataExportCapability,
    pub is_desktop: bool,
    pub verified_sql_update_available: bool,
    pub has_export_override: bool,
    pub format_open: bool,
}

impl Default for BatchExportVm {
    fn default() -> Self {
        Self {
            open: false,
            open_epoch: 0,
            db_session_id: String::new(),
            database_type: None,
            database: None,
            schema: None,
            tables: Vec::new(),
            initial_selected: Vec::new(),
            selected: Vec::new(),
            mode: BatchExportMode::default(),
            data_format: DataFormat::default(),
            output_mode: OutputMode::Zip,
            status: BatchExportStatus::default(),
            cancelling: false,
            partial_deleted: false,
            progress: None,
            error: None,
            capability: DataExportCapability::default(),
            is_desktop: true,
            verified_sql_update_available: false,
            has_export_override: false,
            format_open: false,
        }
    }
}

impl BatchExportVm {
    pub fn reset_on_open(&mut self) {
        self.selected = self.initial_selected.clone();
        self.mode = BatchExportMode::DataAndStructure;
        self.data_format = DataFormat::Csv;
        self.output_mode = if self.is_desktop {
            OutputMode::Zip
        } else {
            OutputMode::Single
        };
        self.status = BatchExportStatus::Form;
        self.progress = None;
        self.error = None;
        self.cancelling = false;
        self.partial_deleted = false;
        self.format_open = false;
    }

    pub fn all_selected(&self) -> bool {
        !self.tables.is_empty()
            && self
                .tables
                .iter()
                .all(|t| self.selected.iter().any(|s| s == t))
    }

    pub fn format_disabled(&self) -> bool {
        self.mode == BatchExportMode::StructureOnly
    }

    pub fn locked(&self) -> bool {
        !self.capability.supports_full_table()
    }
}

pub type CloseFn<S> = Rc<dyn Fn(&mut S) + 'static>;
type CloseTxFn<S> = Rc<dyn Fn(&mut S, &mut Tx) + 'static>;
pub type TableFn<S> = Rc<dyn Fn(&mut S, String) + 'static>;
pub type ModeFn<S> = Rc<dyn Fn(&mut S, BatchExportMode) + 'static>;
pub type FormatFn<S> = Rc<dyn Fn(&mut S, DataFormat) + 'static>;
pub type OutputFn<S> = Rc<dyn Fn(&mut S, OutputMode) + 'static>;
pub type ExportFn<S> = Rc<dyn Fn(&mut S, ExportRequest, &mut Tx) + 'static>;
pub type CopyFn<S> = Rc<dyn Fn(&mut S, &mut Tx) + 'static>;

pub struct BatchExportDialog<'a, S: 'static> {
    key: &'a str,
    vm: &'a BatchExportVm,
    close: Option<CloseTxFn<S>>,
    export: Option<ExportFn<S>>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for BatchExportDialog<'_, S> {
        on_toggle_table(&mut S, String);
        on_select_all(&mut S);
        on_clear_all(&mut S);
        on_mode(&mut S, BatchExportMode);
        on_data_format(&mut S, DataFormat);
        on_format_open(&mut S);
        on_format_close(&mut S);
        on_output_mode(&mut S, OutputMode);
        on_cancel_export(&mut S);
        on_copy(&mut S, &mut Tx);
    }
}

impl<'a, S: 'static> BatchExportDialog<'a, S> {
    pub fn new(key: &'a str, vm: &'a BatchExportVm) -> Self {
        Self {
            callbacks: Callbacks::default(),
            key,
            vm,
            close: None,
            export: None,
        }
    }

    pub fn on_close(self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_close_tx(move |state, _| f(state))
    }

    pub(crate) fn on_close_tx(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.close = Some(Rc::new(f));
        self
    }

    pub fn on_export(self, f: impl Fn(&mut S, ExportRequest) + 'static) -> Self {
        self.on_export_tx(move |state, request, _| f(state, request))
    }

    pub(crate) fn on_export_tx(
        mut self,
        f: impl Fn(&mut S, ExportRequest, &mut Tx) + 'static,
    ) -> Self {
        self.export = Some(Rc::new(f));
        self
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) {
        if !self.vm.open {
            return;
        }
        let mut palette = kit(dark).clone();
        palette.c.bg_contrast = palette.c.bg_accent;
        palette.c.bg_base = palette.c.layer_02;
        let k = &palette;
        let key = self.key;
        let vm = self.vm;
        let exporting = vm.status == BatchExportStatus::Exporting;
        let settled = matches!(
            vm.status,
            BatchExportStatus::Success | BatchExportStatus::Aborted
        );

        let body_limit = rune::memo::window_layout(&format!("{key}-layer"))
            .map_or(448.0, |[_, _, _, height]| {
                (height * 0.7).min((height - 136.0).max(0.0))
            });
        let mut dialog = Dialog::new(key, t("batchExport.title"))
            .open_at(vm.open_epoch)
            .width(512.0)
            .fit_body(body_limit)
            .header_pad((18.0, 14.0))
            .body_pad((18.0, 14.0))
            .footer_pad((16.0, 10.0))
            .footer_height(56.0);

        for footer in self.footer(k, settled, exporting) {
            dialog = dialog.footer(footer);
        }
        let mut popovers = Vec::new();
        for child in self.body(k, dark, settled, exporting, &mut popovers) {
            dialog = dialog.child(child);
        }

        let close = self.close.clone();
        dialog = dialog.on_close_tx_with_focused_enter(move |s: &mut S, tx| {
            if !exporting {
                if let Some(close) = &close {
                    close(s, tx);
                }
            }
        });
        dialog.build(k, layer);
        layer.extend(popovers);
    }

    fn footer(&self, k: &Kit, settled: bool, exporting: bool) -> Vec<El> {
        use crate::ui::dialog::focused_enter;

        let key = self.key;
        let vm = self.vm;

        if settled {
            let button_key = format!("{key}-footer-close");
            let close = button::regular(t("common.close"), ButtonVariant::Contrast);
            let close = close.build_keyed(k, button_key.clone());
            return vec![match self.close.clone() {
                Some(cb) => {
                    let press = cb.clone();
                    focused_enter(
                        close.on_press(move |s: &mut _, tx: &mut rune::Tx| press(s, tx)),
                        button_key,
                        move |s, tx| cb(s, tx),
                    )
                }
                None => close,
            }];
        }

        let mut buttons = Vec::new();
        if vm.is_desktop && !vm.has_export_override {
            let label = if vm.cancelling {
                t("export.cancelling")
            } else {
                t("export.cancelExport")
            };
            let cancel = button::regular(label, ButtonVariant::Neutral)
                .disabled(!exporting || vm.cancelling)
                .on_optional_press(&self.callbacks.on_cancel_export);
            buttons.push(cancel.build_keyed(k, format!("{key}-footer-cancel-export")));
        }

        let cancel_key = format!("{key}-footer-cancel");
        let cancel = button::regular(t("common.cancel"), ButtonVariant::Neutral)
            .disabled(exporting)
            .build_keyed(k, cancel_key.clone());
        buttons.push(match self.close.clone().filter(|_| !exporting) {
            Some(cb) => {
                let press = cb.clone();
                focused_enter(
                    cancel.on_press(move |s: &mut _, tx: &mut rune::Tx| press(s, tx)),
                    cancel_key,
                    move |s, tx| cb(s, tx),
                )
            }
            None => cancel,
        });

        let label = if exporting {
            t("batchExport.exporting")
        } else {
            t("batchExport.export")
        };
        let export_key = format!("{key}-footer-export");
        let disabled = exporting || vm.locked() || vm.selected.is_empty();
        let export = button::regular(label, ButtonVariant::Contrast)
            .disabled(disabled)
            .build_keyed(k, export_key.clone());
        buttons.push(
            if let Some(cb) = self.export.clone().filter(|_| !disabled) {
                let request = ExportRequest {
                    selected_tables: vm
                        .tables
                        .iter()
                        .filter(|name| vm.selected.iter().any(|s| s == *name))
                        .cloned()
                        .collect(),
                    mode: vm.mode,
                    data_format: vm.data_format,
                    output_mode: vm.output_mode,
                };
                let press = cb.clone();
                let click_request = request.clone();
                focused_enter(
                    export.on_press(move |s: &mut _, tx: &mut rune::Tx| {
                        press(s, click_request.clone(), tx)
                    }),
                    export_key,
                    move |s, tx| cb(s, request.clone(), tx),
                )
            } else {
                export
            },
        );
        buttons
    }

    fn body(
        &self,
        k: &Kit,
        dark: bool,
        settled: bool,
        exporting: bool,
        layer: &mut Vec<El>,
    ) -> Vec<El> {
        if !settled && !exporting {
            return self.form(k, layer);
        }
        let key = self.key;
        let vm = self.vm;
        match vm.status {
            BatchExportStatus::Success => vec![col()
                .key(format!("{key}-success"))
                .w_full()
                .py(24.0)
                .items_center()
                .gap(8.0)
                .child(
                    el().key(format!("{key}-success-icon"))
                        .size(48.0, 48.0)
                        .radius(24.0)
                        .center()
                        .fill(k.alpha(k.c.success.fg, 0.15))
                        .child(icon(&ICON_CHECK, 24.0).color(k.c.success.fg).a11y_hidden()),
                )
                .child(
                    text(t("batchExport.success"))
                        .key(format!("{key}-success-text"))
                        .font(k.ty.text_small)
                        .color(k.c.text_base),
                )],
            BatchExportStatus::Aborted => {
                let message = if vm.partial_deleted {
                    t("export.cancelledPartialDeleted")
                } else {
                    t("export.cancelledPartialKept")
                };
                vec![row()
                    .key(format!("{key}-aborted"))
                    .w_full()
                    .radius(k.radius.md)
                    .border(1.0, k.c.border_base)
                    .fill(k.c.surface_base)
                    .px(12.0)
                    .py(8.0)
                    .child(
                        text(message)
                            .key(format!("{key}-aborted-text"))
                            .font(k.ty.text_xsmall)
                            .color(k.c.text_muted)
                            .min_w(0.0)
                            .wrap(),
                    )]
            }
            BatchExportStatus::Exporting => {
                let mut status = text(t("batchExport.exporting"));
                let mut track = None;
                if let Some(progress) = vm.progress.as_ref().filter(|p| p.total > 0) {
                    let mut label = format!(
                        "{} {}/{}",
                        t("batchExport.exporting"),
                        progress.current,
                        progress.total
                    );
                    if let Some(table) = progress.table_name.as_deref() {
                        label.push_str(" · ");
                        label.push_str(table);
                    }
                    status = text(label);
                    let ratio = (progress.current as f32 / progress.total as f32).clamp(0.0, 1.0);
                    track = Some(
                        row()
                            .key(format!("{key}-progress-track"))
                            .w(224.0)
                            .h(6.0)
                            .radius(3.0)
                            .fill(k.c.surface_raised)
                            .child(
                                el().key(format!("{key}-progress-fill"))
                                    .h(6.0)
                                    .w(224.0 * ratio)
                                    .radius(3.0)
                                    .fill(k.c.bg_accent),
                            ),
                    );
                }
                let mut col = layout::full_column(format!("{key}-exporting"))
                    .py(24.0)
                    .items_center()
                    .gap(12.0)
                    .child(
                        Spinner::new(format!("{key}-spinner"))
                            .size(SpinnerSize::Lg)
                            .tone(SpinnerTone::Accent)
                            .variant(SpinnerVariant::Ring)
                            .build(dark),
                    )
                    .child(
                        status
                            .key(format!("{key}-exporting-text"))
                            .font(k.ty.text_small)
                            .color(k.c.text_base),
                    );
                col.extend_children(track);
                vec![col]
            }
            BatchExportStatus::Form => Vec::new(),
        }
    }

    fn form(&self, k: &Kit, layer: &mut Vec<El>) -> Vec<El> {
        let key = self.key;
        let vm = self.vm;
        let mut form = layout::flexible_stack(format!("{key}-form"), 16.0);

        if vm.locked() {
            form = form.child(
                layout::flexible_row(format!("{key}-locked-warning"))
                    .radius(k.radius.md)
                    .border(1.0, k.c.warning.border)
                    .fill(k.alpha(k.c.warning.bg, 0.1))
                    .px(12.0)
                    .py(8.0)
                    .child(
                        crate::ui::typography::warning_caption(
                            k,
                            t("batchExport.disabledByDriver"),
                        )
                        .min_w(0.0)
                        .wrap(),
                    ),
            );
        }

        form = form.child(
            TableSelection {
                key,
                vm,
                toggle_table: self.callbacks.on_toggle_table.clone(),
                select_all: self.callbacks.on_select_all.clone(),
                clear_all: self.callbacks.on_clear_all.clone(),
            }
            .build(k),
        );
        form = form.child(
            ModeOptions {
                key,
                vm,
                mode: self.callbacks.on_mode.clone(),
            }
            .build(k),
        );
        if !vm.format_disabled() {
            form = form.child(
                FormatSelector {
                    key,
                    vm,
                    format: self.callbacks.on_data_format.clone(),
                    format_open: self.callbacks.on_format_open.clone(),
                    format_close: self.callbacks.on_format_close.clone(),
                }
                .build(k, layer),
            );
        }
        form = form.child(
            OutputOptions {
                key,
                vm,
                output: self.callbacks.on_output_mode.clone(),
            }
            .build(k),
        );

        if let Some(message) = vm.error.as_deref() {
            let mut error = CopyableError::new(format!("{key}-error"), message).copy_button(true);
            if let Some(cb) = self.callbacks.on_copy.clone() {
                error = error.on_copy_tx(move |s: &mut S, tx: &mut Tx| cb(s, tx));
            }
            form = form.child(error.build::<S>(k));
        }

        vec![form]
    }
}
