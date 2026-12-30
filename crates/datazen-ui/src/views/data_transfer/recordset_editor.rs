//! Source range fields in the transfer wizard.
//!
//! Use [`RecordsetEditor::build_inner`] when embedding the editor. It returns
//! the fields and the order dropdown separately so the wizard can mount both
//! under one kit root. Standalone callers use [`RecordsetEditor::build`].
//!
//! Text edits commit on Enter. An unbound field displays its stored value,
//! and disabled controls reject commits even if an event reaches a handler.
//! Scalar and composite bounds use the same host-owned text buffers as sync.
//! Transfer drops whitespace-only bounds when committing a patch.

use crate::ui::layout;
use crate::ui::layout::Flexible;
use crate::ui::typography;
use crate::ui::typography::KitText;
use std::rc::Rc;

use rune::{col, row, text, El, TextEdit, TextStyle, Tx};

use super::column_mapping_row::TargetOption;
use crate::i18n::t;
use crate::ui::field::TextField;
use crate::ui::kit::{kit, KitBorder};
use crate::ui::select::Select;
use crate::ui::toggle::Checkbox;

pub use crate::components::migration::recordset::{
    default_order, enable_recordset, format_limit, BoundName, RecordsetHost, TransferRecordset,
    TransferRecordsetBound, TransferRecordsetTupleBound, TransferRecordsetTupleRange,
};

mod changes;
pub use changes::{
    apply_bound_update, apply_tuple_bound_update, effective_order, parse_limit,
    RecordsetBoundPatch, RecordsetPatch, RecordsetTupleBoundPatch,
};

/// React `orderOptions` (lines 217–226): the empty "order required"
/// option first, then one option per source column, labelled
/// `column (TYPE)` when the column type is known, plain `column`
/// otherwise. `required_label` is the resolved
/// `transfer.mapping.recordsetOrderRequired` text; the caller owns the
/// key, as in `ExportSuccessPanel`.
pub fn order_options(
    columns: &[String],
    source_column_types: &[(String, String)],
    required_label: &str,
) -> Vec<TargetOption> {
    let mut options = vec![TargetOption::new(String::new(), required_label)];
    for column in columns {
        let label = match source_column_types.iter().find(|(name, _)| name == column) {
            Some((_, ty)) => format!("{column} ({ty})"),
            None => column.clone(),
        };
        options.push(TargetOption::new(column.clone(), label));
    }
    options
}

/// The controlled state of the editor. Fields mirror
/// `RecordsetEditor`'s props (`table.sourceColumns`,
/// `table.sourceColumnTypes`, `table.sourcePrimaryKeys`,
/// `table.recordset`, `disabled`); `order_select_open` is the kit
/// `Select` open flag the host owns, as in `ColumnMappingRowVm`.
#[derive(Clone, Debug)]
pub struct RecordsetEditorVm {
    pub columns: Vec<String>,
    pub source_column_types: Vec<(String, String)>,
    pub primary_keys: Vec<String>,
    pub recordset: Option<TransferRecordset>,
    pub order_select_open: bool,
    pub disabled: bool,
}

impl RecordsetEditorVm {
    pub fn source_type(&self, column: &str) -> Option<&str> {
        self.source_column_types
            .iter()
            .find(|(name, _)| name == column)
            .map(|(_, ty)| ty.as_str())
    }

    /// Whether the tuple editor renders: React renders it whenever
    /// `recordset.tupleRange` is present.
    pub fn is_tuple(&self) -> bool {
        self.recordset
            .as_ref()
            .is_some_and(|recordset| recordset.tuple_range.is_some())
    }
}

/// Builder for the recordset editor. `S` is the host state that owns
/// the `TextEdit` buffers and the order select's open flag.
pub struct RecordsetEditor<'a, S: 'static> {
    vm: RecordsetEditorVm,
    dark: bool,
    start_edit: Option<&'a TextEdit>,
    end_edit: Option<&'a TextEdit>,
    tuple_start_edits: Option<&'a [TextEdit]>,
    tuple_end_edits: Option<&'a [TextEdit]>,
    limit_edit: Option<&'a TextEdit>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for RecordsetEditor<'_, S> {
        /// React `onChange`: receives the next recordset, or `None` when
        /// the enable toggle switches the recordset off.
        on_change(&mut S, Option<TransferRecordset>);
        /// Where the start-bound input writes its keystrokes.
        on_start_edit<'b>(&'b mut S) -> &'b mut TextEdit;
        /// Where the end-bound input writes its keystrokes.
        on_end_edit<'b>(&'b mut S) -> &'b mut TextEdit;
        /// Where the tuple start-bound cell `index` writes its keystrokes.
        on_tuple_start_edit(&mut S, usize) -> &mut TextEdit;
        /// Where the tuple end-bound cell `index` writes its keystrokes.
        on_tuple_end_edit(&mut S, usize) -> &mut TextEdit;
        /// Where the limit input writes its keystrokes.
        on_limit_edit<'b>(&'b mut S) -> &'b mut TextEdit;
        /// Route the order select's open/close to host state. Without it
        /// the select builds but never opens (see `ui/select.rs`).
        on_toggle_order(&mut S);
        on_close_order(&mut S);
    }
}

impl<'a, S: 'static> RecordsetEditor<'a, S> {
    pub fn new(vm: RecordsetEditorVm) -> Self {
        Self {
            vm,
            dark: true,
            start_edit: None,
            end_edit: None,
            tuple_start_edits: None,
            tuple_end_edits: None,
            limit_edit: None,
            callbacks: Default::default(),
        }
    }

    crate::ui::setters! {
        /// The `TextEdit` the start-bound input displays, seeded from
        /// `recordset.start.value`.
        pub start_edit: &'a TextEdit => Some;
        /// The `TextEdit` the end-bound input displays.
        pub end_edit: &'a TextEdit => Some;
        /// The per-key `TextEdit`s the tuple start-bound inputs display,
        /// one per primary key, in key order.
        pub tuple_start_edits: &'a [TextEdit] => Some;
        /// The per-key `TextEdit`s the tuple end-bound inputs display.
        pub tuple_end_edits: &'a [TextEdit] => Some;
        /// The `TextEdit` the limit input displays, seeded from
        /// `recordset.limit`.
        pub limit_edit: &'a TextEdit => Some;
    }

    /// The recordset editor on its own, exactly as the probes mount it.
    pub fn build(self, dark: bool) -> El {
        let (root, layer) = self.build_inner(dark);
        rune_kit::root(root, layer)
    }

    /// The same editor without its kit root: the editor element plus
    /// the overlay layer (the order select's listbox) the caller must
    /// mount alongside it. The wizard calls this once
    /// and roots the whole editor once.
    pub fn build_inner(mut self, dark: bool) -> (El, Vec<El>) {
        self.dark = dark;
        let k = kit(dark);
        let vm = &self.vm;
        let recordset = vm.recordset.clone();
        let mut layer = Vec::new();

        // React root: `space-y-2 rounded-lg border border-edge
        // bg-surface-alt p-3`.
        let mut root = layout::flexible_stack("data-transfer-recordset", 8.0)
            .px(12.0)
            .py(12.0)
            .framed(k, 8.0, k.c.surface_weak);
        root = root.child(self.header_row(k, recordset.is_some()));

        match &recordset {
            None => {
                root = root.child(
                    typography::caption(k, t("transfer.mapping.noRecordset"))
                        .key("data-transfer-recordset-empty")
                        .wrap(),
                );
            }
            Some(recordset) => {
                let mut body = layout::flexible_stack("data-transfer-recordset-editor", 8.0);
                if vm.is_tuple() {
                    body = body.child(self.tuple_editor(k, recordset));
                } else {
                    body = body.child(self.single_editor(k, recordset, &mut layer));
                }
                body = body.child(self.limit_row(k, recordset));
                root = root.child(body);
            }
        }

        (root, layer)
    }

    /// React 272–303: the title + hint on the left, the enable
    /// checkbox on the right.
    fn header_row(&self, k: &'static rune_kit::Kit, enabled: bool) -> El {
        let vm = &self.vm;
        let disabled = vm.disabled;
        let primary_keys = vm.primary_keys.clone();
        let change = self
            .callbacks
            .on_change
            .clone()
            .unwrap_or_else(|| Rc::new(|_, _| {}));
        let mut header = row()
            .key("data-transfer-recordset-header")
            .items_start()
            .gap(8.0)
            .fit_width();
        let mut title_col = col().flex_width().gap(2.0);
        title_col = title_col.child(k.base_text(t("transfer.mapping.recordset"), k.ty.ui_medium));
        title_col =
            title_col.child(typography::caption(k, t("transfer.mapping.recordsetHint")).wrap());
        header = header.child(title_col);
        let mut checkbox =
            Checkbox::new("data-transfer-recordset-enable", enabled).disabled(disabled);
        checkbox = checkbox.on_toggle(move |s: &mut S| {
            if disabled {
                return;
            }
            change(
                s,
                if enabled {
                    None
                } else {
                    Some(enable_recordset(&primary_keys))
                },
            );
        });
        header = header.child(checkbox.build(k));
        header
    }

    /// React 317–368: the tuple editor — the key order line, the
    /// collation hint, and the start/end bound boxes with one input per
    /// primary key.
    fn tuple_editor(&self, k: &'static rune_kit::Kit, recordset: &TransferRecordset) -> El {
        let vm = &self.vm;
        let tuple_range = recordset
            .tuple_range
            .clone()
            .unwrap_or(TransferRecordsetTupleRange {
                columns: vm.primary_keys.clone(),
                start: None,
                end: None,
            });
        let mut editor = layout::flexible_stack("data-transfer-recordset-tuple-editor", 8.0);
        editor = editor.child(
            typography::caption(
                k,
                format!(
                    "{}: {}",
                    t("transfer.mapping.recordsetOrder"),
                    vm.primary_keys.join(" → ")
                ),
            )
            .key("data-transfer-recordset-tuple-order")
            .wrap(),
        );
        editor = editor.child(
            typography::warning_caption(k, t("transfer.mapping.recordsetTextCollationHint"))
                .key("data-transfer-recordset-tuple-collation-hint")
                .wrap(),
        );
        let mut bounds = row().fit_width().gap(8.0);
        for name in [BoundName::Start, BoundName::End] {
            let bound = name.pick(&tuple_range.start, &tuple_range.end).clone();
            bounds = bounds.child(self.tuple_bound_box(k, recordset, name, bound));
        }
        editor = editor.child(bounds);
        editor
    }

    /// One tuple bound box: the start/end label, one labelled input per
    /// primary key, and the inclusive checkbox once the bound exists.
    fn tuple_bound_box(
        &self,
        k: &'static rune_kit::Kit,
        recordset: &TransferRecordset,
        name: BoundName,
        bound: Option<TransferRecordsetTupleBound>,
    ) -> El {
        let vm = &self.vm;
        let suffix = name.pick("start", "end");
        let mut box_el =
            layout::split_column(format!("data-transfer-recordset-tuple-{suffix}-box"))
                .gap(4.0)
                .px(8.0)
                .py(8.0)
                .outlined(k, 8.0);
        box_el = box_el.child(typography::caption(
            k,
            match name {
                BoundName::Start => t("transfer.mapping.recordsetStart"),
                BoundName::End => t("transfer.mapping.recordsetEnd"),
            },
        ));
        for (index, column) in vm.primary_keys.iter().enumerate() {
            let mut cell = row().items_center().gap(8.0).fit_width();
            cell = cell.child(
                text(column.clone())
                    .font(TextStyle {
                        size: 12.0,
                        ..k.ty.mono
                    })
                    .color(k.c.text_base)
                    .truncate()
                    .w(96.0),
            );
            let value = bound
                .as_ref()
                .and_then(|bound| bound.values.get(index))
                .cloned()
                .unwrap_or_default();
            cell = cell.child(self.tuple_cell_field(k, recordset, name, index, value));
            box_el = box_el.child(cell);
        }
        if let Some(bound) = &bound {
            box_el = box_el.child(self.inclusive_checkbox(
                k,
                format!("data-transfer-recordset-tuple-{suffix}-inclusive"),
                bound.inclusive,
                InclusiveTarget::Tuple(name),
                recordset,
            ));
        }
        box_el
    }

    /// One tuple cell input. React reads the edited cell from the event
    /// and the rest of the values from the stored bound, so the submit
    /// patch carries the stored values with only this cell replaced —
    /// the other cells' uncommitted drafts are never read.
    fn tuple_cell_field(
        &self,
        k: &'static rune_kit::Kit,
        recordset: &TransferRecordset,
        name: BoundName,
        index: usize,
        value: String,
    ) -> El {
        let vm = &self.vm;
        let suffix = name.pick("start", "end");
        let key = format!("data-transfer-recordset-tuple-{suffix}-{index}");
        let edits = name.pick(self.tuple_start_edits, self.tuple_end_edits);
        let edit_fn = name
            .pick(
                &self.callbacks.on_tuple_start_edit,
                &self.callbacks.on_tuple_end_edit,
            )
            .clone();
        let (Some(edit), Some(edit_fn)) = (edits.and_then(|edits| edits.get(index)), edit_fn)
        else {
            return col()
                .flex_width()
                .child(typography::compact(k, value).key(key).truncate());
        };
        let disabled = vm.disabled;
        let change = self
            .callbacks
            .on_change
            .clone()
            .unwrap_or_else(|| Rc::new(|_, _| {}));
        let recordset = recordset.clone();
        let primary_keys = vm.primary_keys.clone();
        let stored_values: Vec<String> = recordset
            .tuple_bound(name)
            .map(|bound| bound.values.clone())
            .unwrap_or_else(|| primary_keys.iter().map(|_| String::new()).collect());
        let mut field = TextField::new(key, edit)
            .text_style(k.ty.text_xsmall)
            .disabled(disabled)
            .placeholder(t("transfer.mapping.recordsetUnbounded"));
        let edit_for_key = Rc::clone(&edit_fn);
        field = field.on_edit(move |s: &mut S| edit_for_key(s, index));
        field = field.on_submit(move |s: &mut S, _tx: &mut Tx| {
            if disabled {
                return;
            }
            let mut values = stored_values.clone();
            if index < values.len() {
                values[index] = edit_fn(s, index).display().0.to_string();
            } else {
                values.push(edit_fn(s, index).display().0.to_string());
            }
            change(
                s,
                Some(apply_tuple_bound_update(
                    &recordset,
                    &primary_keys,
                    name,
                    RecordsetTupleBoundPatch {
                        values: Some(values),
                        inclusive: None,
                    },
                )),
            );
        });
        col().flex_width().child(field.build(self.dark))
    }

    /// React 370–413: the single-bound editor — the order select, the
    /// order-required error, and the start/end bound boxes.
    fn single_editor(
        &self,
        k: &'static rune_kit::Kit,
        recordset: &TransferRecordset,
        layer: &mut Vec<El>,
    ) -> El {
        let vm = &self.vm;
        let mut editor = col().fit_width().gap(8.0);
        editor = editor.child(self.order_row(k, recordset, layer));
        let order_by = effective_order(recordset, &vm.primary_keys);
        if order_by.is_empty() {
            editor = editor.child(
                typography::warning_caption(k, t("transfer.mapping.recordsetOrderRequired"))
                    .key("data-transfer-recordset-order-error")
                    .wrap(),
            );
        }
        let mut bounds = row().fit_width().gap(8.0);
        for name in [BoundName::Start, BoundName::End] {
            bounds = bounds.child(self.single_bound_box(k, recordset, name));
        }
        editor = editor.child(bounds);
        editor
    }

    /// React 371–383: the order label + select. The select's current
    /// value is the effective order; choosing the empty option clears
    /// `orderBy`.
    fn order_row(
        &self,
        k: &'static rune_kit::Kit,
        recordset: &TransferRecordset,
        layer: &mut Vec<El>,
    ) -> El {
        let vm = &self.vm;
        let disabled = vm.disabled;
        let order_by = effective_order(recordset, &vm.primary_keys);
        let options = order_options(
            &vm.columns,
            &vm.source_column_types,
            &t("transfer.mapping.recordsetOrderRequired"),
        );
        let mut select = Select::from_pairs(
            "data-transfer-recordset-order",
            options.iter().map(|o| (&o.value, &o.label)),
        )
        .selected_or(&order_by, None)
        .label(t("transfer.mapping.recordsetOrder"))
        .disabled(disabled)
        .open(vm.order_select_open)
        .width(192.0);
        let toggle = self
            .callbacks
            .on_toggle_order
            .clone()
            .unwrap_or_else(|| Rc::new(|_: &mut S| {}));
        select = select.on_toggle(move |s: &mut S| toggle(s));
        let close = self
            .callbacks
            .on_close_order
            .clone()
            .unwrap_or_else(|| Rc::new(|_: &mut S| {}));
        select = select.on_close(move |s: &mut S| close(s));
        let change = self
            .callbacks
            .on_change
            .clone()
            .unwrap_or_else(|| Rc::new(|_, _| {}));
        let close_on_choose = self
            .callbacks
            .on_close_order
            .clone()
            .unwrap_or_else(|| Rc::new(|_: &mut S| {}));
        let recordset = recordset.clone();
        select = select.on_choose(move |s: &mut S, value: &str, _tx: &mut Tx| {
            if disabled {
                return;
            }
            let mut next = recordset.clone();
            RecordsetPatch {
                order_by: Some(if value.is_empty() {
                    None
                } else {
                    Some(value.to_owned())
                }),
                ..RecordsetPatch::default()
            }
            .apply_to(&mut next);
            change(s, Some(next));
            close_on_choose(s);
        });
        let mut row_el = layout::flexible_aligned_row("data-transfer-recordset-order-row", 8.0);
        row_el = row_el.child(typography::caption(k, t("transfer.mapping.recordsetOrder")));
        row_el = row_el.child(select.build(k, layer));
        row_el
    }

    /// One single bound box: the start/end label and the input +
    /// inclusive checkbox row.
    fn single_bound_box(
        &self,
        k: &'static rune_kit::Kit,
        recordset: &TransferRecordset,
        name: BoundName,
    ) -> El {
        let suffix = name.pick("start", "end");
        let bound = name.pick(&recordset.start, &recordset.end).clone();
        let mut box_el = col().flex_width().gap(4.0);
        box_el = box_el.child(typography::caption(
            k,
            match name {
                BoundName::Start => t("transfer.mapping.recordsetStart"),
                BoundName::End => t("transfer.mapping.recordsetEnd"),
            },
        ));
        let mut input_row = row().items_center().gap(8.0).fit_width();
        input_row = input_row.child(self.single_bound_field(k, recordset, name));
        if let Some(bound) = &bound {
            input_row = input_row.child(self.inclusive_checkbox(
                k,
                format!("data-transfer-recordset-{suffix}-inclusive"),
                bound.inclusive,
                InclusiveTarget::Single(name),
                recordset,
            ));
        }
        box_el = box_el.child(input_row);
        box_el
    }

    /// One single bound input. Without an edit buffer the model value
    /// renders as plain text, the row's no-edit fallback shape.
    fn single_bound_field(
        &self,
        k: &'static rune_kit::Kit,
        recordset: &TransferRecordset,
        name: BoundName,
    ) -> El {
        let vm = &self.vm;
        let suffix = name.pick("start", "end");
        let key = format!("data-transfer-recordset-{suffix}");
        let value = recordset
            .bound(name)
            .map(|bound| bound.value.clone())
            .unwrap_or_default();
        let edit = name.pick(self.start_edit, self.end_edit);
        let edit_fn = name
            .pick(&self.callbacks.on_start_edit, &self.callbacks.on_end_edit)
            .clone();
        let (Some(edit), Some(edit_fn)) = (edit, edit_fn) else {
            return col()
                .flex_width()
                .child(typography::compact(k, value).key(key).truncate());
        };
        let disabled = vm.disabled;
        let change = self
            .callbacks
            .on_change
            .clone()
            .unwrap_or_else(|| Rc::new(|_, _| {}));
        let recordset = recordset.clone();
        let mut field = TextField::new(key, edit)
            .text_style(k.ty.text_xsmall)
            .disabled(disabled)
            .placeholder(t("transfer.mapping.recordsetUnbounded"));
        let edit_for_key = Rc::clone(&edit_fn);
        field = field.on_edit(move |s: &mut S| edit_for_key(s));
        field = field.on_submit(move |s: &mut S, _tx: &mut Tx| {
            if disabled {
                return;
            }
            let value = edit_fn(s).display().0.to_string();
            change(
                s,
                Some(apply_bound_update(
                    &recordset,
                    name,
                    RecordsetBoundPatch {
                        value: Some(value),
                        inclusive: None,
                    },
                )),
            );
        });
        col().flex_width().child(field.build(self.dark))
    }

    /// The inclusive checkbox for one bound. It only renders once the
    /// bound exists (React renders it under `{bound && ...}`), and
    /// toggling it re-commits the bound with the flipped flag — the
    /// blank-value rule in `apply_bound_update` cannot clear it here,
    /// because a bound with a value stays non-blank.
    fn inclusive_checkbox(
        &self,
        k: &'static rune_kit::Kit,
        key: String,
        checked: bool,
        target: InclusiveTarget,
        recordset: &TransferRecordset,
    ) -> El {
        let vm = &self.vm;
        let disabled = vm.disabled;
        let change = self
            .callbacks
            .on_change
            .clone()
            .unwrap_or_else(|| Rc::new(|_, _| {}));
        let recordset = recordset.clone();
        let primary_keys = vm.primary_keys.clone();
        let mut checkbox = Checkbox::new(key, checked)
            .label(t("transfer.mapping.recordsetInclusive"))
            .disabled(disabled);
        checkbox = checkbox.on_toggle(move |s: &mut S| {
            if disabled {
                return;
            }
            let next = match target {
                InclusiveTarget::Single(name) => Some(apply_bound_update(
                    &recordset,
                    name,
                    RecordsetBoundPatch {
                        value: None,
                        inclusive: Some(!checked),
                    },
                )),
                InclusiveTarget::Tuple(name) => Some(apply_tuple_bound_update(
                    &recordset,
                    &primary_keys,
                    name,
                    RecordsetTupleBoundPatch {
                        values: None,
                        inclusive: Some(!checked),
                    },
                )),
            };
            change(s, next);
        });
        checkbox.build(k)
    }

    /// React 415–433: the limit label + number input.
    fn limit_row(&self, k: &'static rune_kit::Kit, recordset: &TransferRecordset) -> El {
        let vm = &self.vm;
        let disabled = vm.disabled;
        let mut row_el = layout::flexible_aligned_row("data-transfer-recordset-limit-row", 8.0);
        row_el = row_el.child(typography::caption(k, t("transfer.mapping.recordsetLimit")));
        let value = format_limit(recordset.limit);
        let (Some(edit), Some(edit_fn)) = (self.limit_edit, self.callbacks.on_limit_edit.clone())
        else {
            row_el = row_el.child(
                col().w(128.0).child(
                    typography::compact(k, value)
                        .key("data-transfer-recordset-limit")
                        .truncate(),
                ),
            );
            return row_el;
        };
        let change = self
            .callbacks
            .on_change
            .clone()
            .unwrap_or_else(|| Rc::new(|_, _| {}));
        let recordset = recordset.clone();
        let mut field = TextField::new("data-transfer-recordset-limit", edit)
            .text_style(k.ty.text_xsmall)
            .disabled(disabled);
        let edit_for_key = Rc::clone(&edit_fn);
        field = field.on_edit(move |s: &mut S| edit_for_key(s));
        field = field.on_submit(move |s: &mut S, _tx: &mut Tx| {
            if disabled {
                return;
            }
            let raw = edit_fn(s).display().0.to_string();
            let mut next = recordset.clone();
            RecordsetPatch {
                limit: Some(parse_limit(&raw)),
                ..RecordsetPatch::default()
            }
            .apply_to(&mut next);
            change(s, Some(next));
        });
        row_el = row_el.child(col().w(128.0).child(field.build(self.dark)));
        row_el
    }
}

/// Which bound an inclusive checkbox belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InclusiveTarget {
    Single(BoundName),
    Tuple(BoundName),
}
