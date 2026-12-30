//! Source range fields in the sync wizard.
//!
//! The wizard owns the draft buffers, the order dropdown and the limit error.
//! Text edits commit on Enter. Only an empty string clears a bound. Composite
//! values are padded to the number of primary keys, and clearing their last
//! nonempty component removes that bound. Invalid limits leave the model
//! unchanged so the user can correct the input.

use crate::ui::button::{self, KeyedButton};
use crate::ui::layout;
use crate::ui::typography;
use crate::ui::typography::KitText;

use rune::{col, row, El, TextEdit, Tx};
use rune_kit::{ButtonVariant, Kit};

use crate::components::migration::recordset::{
    self, TransferRecordset, TransferRecordsetTupleBound,
};
pub use crate::components::migration::recordset::{BoundName, RecordsetHost};
use crate::i18n::t;
use crate::ui::field::TextField;
use crate::ui::kit::{kit, KitBorder};
use crate::ui::select::Select;
use crate::ui::toggle::Checkbox;

mod changes;
pub use changes::{
    default_order, set_bound_inclusive, set_bound_value, set_limit, set_order_by, set_tuple_bound,
    set_tuple_component, toggle_recordset, tuple_mode,
};

/// The controlled view model of the editor.
#[derive(Clone, Debug, Default)]
pub struct SyncRecordsetEditorVm {
    pub primary_keys: Vec<String>,
    pub recordset: Option<TransferRecordset>,
    /// The kit `Select` open flag the host owns.
    pub order_select_open: bool,
    /// React's `limitError` `useState`, owned by the host here: the flag
    /// the limit validation raises and the error paragraph renders.
    pub limit_error: bool,
}

/// The editor builder. `S` is the host state that owns the recordset, the
/// input buffers ([`RecordsetHost`]), the limit-error flag, and the order
/// select's open flag.
pub struct SyncRecordsetEditor<S: 'static> {
    vm: SyncRecordsetEditorVm,
    edits: Option<RecordsetHost>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for SyncRecordsetEditor<S> {
        /// React `onChange`.
        on_change(&mut S, Option<TransferRecordset>);
        /// The host records the order select opening.
        on_toggle_order(&mut S);
        /// The host closes the order select.
        on_close_order(&mut S);
        /// Where the start-bound input's buffer lives in the host.
        bind_start<'b>(&'b mut S) -> &'b mut TextEdit;
        /// Where the end-bound input's buffer lives in the host.
        bind_end<'b>(&'b mut S) -> &'b mut TextEdit;
        /// Where the limit input's buffer lives in the host.
        bind_limit<'b>(&'b mut S) -> &'b mut TextEdit;
        /// Where one tuple component's buffer lives in the host.
        bind_tuple(&mut S, BoundName, usize) -> &mut TextEdit;
    }
}

impl<S: 'static> SyncRecordsetEditor<S> {
    pub fn new(vm: SyncRecordsetEditorVm) -> Self {
        Self {
            vm,
            callbacks: Default::default(),
            edits: None,
        }
    }

    /// Render the live drafts so cursor, focus and uncommitted text survive redraws.
    pub fn draft_edits(mut self, edits: &RecordsetHost) -> Self {
        self.edits = Some(edits.clone());
        self
    }

    /// The editor on its own kit root.
    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let mut layer = Vec::new();
        let root = self.build_inner(dark, &k, &mut layer);
        rune_kit::root(root, layer)
    }

    /// The same editor without its kit root (for a parent that roots the
    /// overlay once).
    pub fn build_inner(self, dark: bool, k: &Kit, layer: &mut Vec<El>) -> El {
        let mut root = layout::stack("data-sync-recordset", 8.0)
            .framed(k, k.radius.lg, k.c.surface_weak)
            .padding(12.0)
            .child(self.header(k));
        if self.vm.recordset.is_some() {
            root = root.child(self.editor_body(dark, k, layer));
        }
        root
    }

    /// The header: the title + hint, and the toggle button.
    fn header(&self, k: &Kit) -> El {
        let recordset = self.vm.recordset.clone();
        let primary_keys = self.vm.primary_keys.clone();
        let key = "data-sync-recordset-toggle";
        let action = self
            .callbacks
            .on_change
            .clone()
            .filter(|_| !primary_keys.is_empty())
            .map(|on_change| {
                let next = toggle_recordset(&primary_keys, recordset.as_ref());
                move |state: &mut S, _: &mut Tx| on_change(state, next.clone())
            });
        let mut toggle = button::small(
            if recordset.is_some() {
                t("sync.recordsetDisable")
            } else {
                t("sync.recordsetEnable")
            },
            ButtonVariant::Ghost,
        )
        .disabled(primary_keys.is_empty());
        if let Some(action) = action.clone() {
            toggle = toggle.on_press_tx(action);
        }
        let toggle = toggle.build_keyed(k, key);
        let toggle = match action {
            Some(action) => crate::ui::dialog::focused_enter(toggle, key.to_owned(), action),
            None => toggle,
        };
        layout::full_row("data-sync-recordset-header")
            .items_center()
            .justify_between()
            .gap(8.0)
            .child(
                col()
                    .key("data-sync-recordset-title")
                    .child(typography::body(k, t("sync.recordset")))
                    .child(typography::caption(k, t("sync.recordsetHint")).wrap()),
            )
            .child(toggle)
    }

    /// The editor body: the tuple editor or the scalar editor, plus the
    /// limit row.
    fn editor_body(&self, dark: bool, k: &Kit, layer: &mut Vec<El>) -> El {
        let mut body = layout::stack("data-sync-recordset-editor", 8.0);
        if tuple_mode(&self.vm.primary_keys, self.vm.recordset.as_ref()) {
            body = body.child(self.tuple_editor(dark, k));
        } else {
            body = body.child(self.scalar_editor(dark, k, layer));
        }
        body = body.child(self.limit_row(dark, k));
        if self.vm.limit_error {
            body = body.child(
                typography::warning_caption(k, limit_error_text())
                    .key("data-sync-recordset-limit-error"),
            );
        }
        body
    }

    /// The tuple editor: the key chain line, then the start/end boxes.
    fn tuple_editor(&self, dark: bool, k: &Kit) -> El {
        let mut editor = layout::stack("data-sync-recordset-tuple-editor", 8.0).child(
            typography::caption(k, self.vm.primary_keys.join(" → "))
                .key("data-sync-recordset-tuple-order"),
        );
        for name in [BoundName::Start, BoundName::End] {
            editor = editor.child(self.tuple_bound_box(dark, k, name));
        }
        editor
    }

    /// One tuple bound box: a labelled input per key component, and the
    /// inclusive checkbox while the bound exists.
    fn tuple_bound_box(&self, dark: bool, k: &Kit, name: BoundName) -> El {
        let label = match name {
            BoundName::Start => t("sync.recordsetStart"),
            BoundName::End => t("sync.recordsetEnd"),
        };
        let bound = self.vm.recordset.as_ref().and_then(|r| r.tuple_bound(name));
        let mut box_el = layout::stack(
            format!(
                "data-sync-recordset-tuple-{}-box",
                match name {
                    BoundName::Start => "start",
                    BoundName::End => "end",
                }
            ),
            4.0,
        )
        .outlined(k, k.radius.sm)
        .padding(8.0)
        .child(typography::caption(k, label));
        for (index, column) in self.vm.primary_keys.iter().enumerate() {
            box_el = box_el.child(
                layout::control_group(
                    format!(
                        "data-sync-recordset-{}-{}-label",
                        match name {
                            BoundName::Start => "start",
                            BoundName::End => "end",
                        },
                        index
                    ),
                    8.0,
                )
                .child(k.muted_text(column.clone(), k.ty.text_xsmall).w(96.0))
                .child(self.tuple_component_input(dark, k, name, index, bound)),
            );
        }
        if bound.is_some() {
            box_el = box_el.child(self.tuple_inclusive_row(k, name));
        }
        box_el
    }

    /// One tuple component input.
    fn tuple_component_input(
        &self,
        dark: bool,
        k: &Kit,
        name: BoundName,
        index: usize,
        bound: Option<&TransferRecordsetTupleBound>,
    ) -> El {
        let key = format!(
            "data-sync-recordset-{}-{index}",
            match name {
                BoundName::Start => "start",
                BoundName::End => "end",
            }
        );
        if let Some(bind) = &self.callbacks.bind_tuple {
            let bind = bind.clone();
            let on_change = self.callbacks.on_change.clone();
            let recordset = self.vm.recordset.clone();
            let primary_keys = self.vm.primary_keys.clone();
            // The initial text: this component's current value (the host's
            // buffer is the live one; a missing buffer renders the model's
            // value as the stand-in, mirroring React's controlled text).
            let placeholder = t("sync.recordsetUnbounded");
            let initial = TextEdit::new(
                bound
                    .and_then(|bound| bound.values.get(index))
                    .cloned()
                    .unwrap_or_default(),
            );
            let edit = self
                .edits
                .as_ref()
                .and_then(|edits| {
                    name.pick(&edits.tuple_start_edits, &edits.tuple_end_edits)
                        .get(index)
                })
                .unwrap_or(&initial);
            let field = TextField::new(key.clone(), edit)
                .min_width(144.0)
                .grow()
                .text_style(k.ty.text_xsmall)
                .placeholder(placeholder)
                .on_edit({
                    let bind = bind.clone();
                    move |s: &mut S| bind(s, name, index)
                })
                .on_submit(move |s: &mut S, _tx: &mut Tx| {
                    let value = bind(s, name, index).text.clone();
                    if let Some(on_change) = &on_change {
                        let next = set_tuple_component(
                            &primary_keys,
                            recordset.as_ref(),
                            name,
                            index,
                            &value,
                        );
                        on_change(s, Some(next));
                    }
                })
                .build(dark);
            return field;
        }
        // Without a buffer binding the row still shows the model's value.
        TextField::new(
            key,
            &TextEdit::new(
                bound
                    .and_then(|bound| bound.values.get(index))
                    .cloned()
                    .unwrap_or_default(),
            ),
        )
        .min_width(144.0)
        .grow()
        .text_style(k.ty.text_xsmall)
        .placeholder(t("sync.recordsetUnbounded"))
        .build(dark)
    }

    /// The tuple inclusive row (a checkbox while the bound exists):
    /// `updateTupleBound(name, { inclusive })` — the values stay, the
    /// scalar trio is cleared by the same call in React.
    fn tuple_inclusive_row(&self, k: &Kit, name: BoundName) -> El {
        let key = format!(
            "data-sync-recordset-{}-inclusive",
            match name {
                BoundName::Start => "start",
                BoundName::End => "end",
            }
        );
        let bound = self.vm.recordset.as_ref().and_then(|r| r.tuple_bound(name));
        let inclusive = bound.map(|bound| bound.inclusive).unwrap_or(true);
        let mut checkbox = Checkbox::new(key, inclusive);
        if let Some(on_change) = &self.callbacks.on_change {
            let on_change = on_change.clone();
            let recordset = self.vm.recordset.clone();
            let primary_keys = self.vm.primary_keys.clone();
            let values = bound.map(|bound| bound.values.clone()).unwrap_or_default();
            checkbox = checkbox.on_toggle(move |s: &mut S| {
                let next = set_tuple_bound(
                    &primary_keys,
                    recordset.as_ref(),
                    name,
                    TransferRecordsetTupleBound {
                        values: values.clone(),
                        // The kit checkbox reports its next state; React's
                        // onChange receives `checked`.
                        inclusive: !inclusive,
                    },
                );
                on_change(s, Some(next));
            });
        }
        layout::control_group(
            format!(
                "data-sync-recordset-{}-inclusive-row",
                match name {
                    BoundName::Start => "start",
                    BoundName::End => "end",
                }
            ),
            4.0,
        )
        .child(typography::caption(k, t("sync.recordsetInclusive")))
        .child(checkbox.build(k))
    }

    /// The scalar editor: the order select, the start/end rows, and the
    /// limit row.
    fn scalar_editor(&self, dark: bool, k: &Kit, layer: &mut Vec<El>) -> El {
        let mut editor =
            layout::stack("data-sync-recordset-scalar-editor", 8.0).child(self.order_row(k, layer));
        for name in [BoundName::Start, BoundName::End] {
            editor = editor.child(self.bound_row(dark, k, name));
        }
        editor
    }

    /// The order row: `sync.recordsetOrder` + the select over the keys.
    fn order_row(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let key_refs: Vec<&str> = self.vm.primary_keys.iter().map(String::as_str).collect();
        let order_by = self
            .vm
            .recordset
            .as_ref()
            .and_then(|r| r.order_by.clone())
            .unwrap_or_else(|| default_order(&self.vm.primary_keys));
        let mut select = Select::new("data-sync-recordset-order", &key_refs)
            .label(t("sync.recordsetOrder"))
            .open(self.vm.order_select_open)
            .current(Some(order_by.as_str()));
        if let Some(on_toggle_order) = &self.callbacks.on_toggle_order {
            let on_toggle_order = on_toggle_order.clone();
            select = select.on_toggle(move |s: &mut S| on_toggle_order(s));
        }
        if let Some(on_close_order) = &self.callbacks.on_close_order {
            let on_close_order = on_close_order.clone();
            select = select.on_close(move |s: &mut S| on_close_order(s));
        }
        if let Some(on_change) = &self.callbacks.on_change {
            let recordset = self.vm.recordset.clone();
            let on_change = on_change.clone();
            let on_close = self.callbacks.on_close_order.clone();
            select = select.on_choose(move |s: &mut S, value: &str, _tx: &mut Tx| {
                let next = set_order_by(recordset.as_ref(), value);
                on_change(s, Some(next));
                if let Some(on_close) = &on_close {
                    on_close(s);
                }
            });
        }
        layout::control_group("data-sync-recordset-order-row", 8.0)
            .child(
                k.muted_text(t("sync.recordsetOrder"), k.ty.text_xsmall)
                    .w(48.0)
                    .wrap(),
            )
            .child(select.build(k, layer).w(0.0).min_w(144.0).grow(1.0).h(28.0))
    }

    /// One scalar bound row: the label, the input (empty deletes the
    /// bound on submit), and the inclusive flag while the bound exists.
    fn bound_row(&self, dark: bool, k: &Kit, name: BoundName) -> El {
        let (label, key) = match name {
            BoundName::Start => (t("sync.recordsetStart"), "data-sync-recordset-start"),
            BoundName::End => (t("sync.recordsetEnd"), "data-sync-recordset-end"),
        };
        let bound = self.vm.recordset.as_ref().and_then(|r| r.bound(name));
        let bind = name
            .pick(&self.callbacks.bind_start, &self.callbacks.bind_end)
            .clone();
        let mut row_el = row()
            .key(format!("{key}-row"))
            .flex_wrap()
            .items_center()
            .gap(8.0)
            .child(k.muted_text(label, k.ty.text_xsmall).w(64.0));
        if let Some(bind) = bind {
            let bind = bind;
            let on_change = self.callbacks.on_change.clone();
            let recordset = self.vm.recordset.clone();
            let initial = TextEdit::new(bound.map(|b| b.value.clone()).unwrap_or_default());
            let edit = self.edits.as_ref().map_or(&initial, |edits| {
                name.pick(&edits.start_edit, &edits.end_edit)
            });
            let field = TextField::new(key, edit)
                .pad_x(8.0)
                .framed(k, k.radius.md, k.c.surface_base)
                .min_width(144.0)
                .grow()
                .text_style(k.ty.text_xsmall)
                .placeholder(t("sync.recordsetUnbounded"))
                .on_edit({
                    let bind = bind.clone();
                    move |s: &mut S| bind(s)
                })
                .on_submit(move |s: &mut S, _tx: &mut Tx| {
                    let value = bind(s).text.clone();
                    if let Some(on_change) = &on_change {
                        let next = set_bound_value(recordset.as_ref(), name, &value);
                        on_change(s, Some(next));
                    }
                })
                .build(dark);
            row_el = row_el.child(field);
        }
        if bound.is_some() {
            // The inclusive flag: `updateBound(name, { inclusive })`.
            let inclusive = bound.map(|b| b.inclusive).unwrap_or(true);
            let mut checkbox = Checkbox::new(format!("{key}-inclusive"), inclusive)
                .label(t("sync.recordsetInclusive"));
            if let Some(on_change) = &self.callbacks.on_change {
                let on_change = on_change.clone();
                let recordset = self.vm.recordset.clone();
                checkbox = checkbox.on_toggle(move |s: &mut S| {
                    let next = set_bound_inclusive(recordset.as_ref(), name, !inclusive);
                    on_change(s, Some(next));
                });
            }
            row_el = row_el.child(checkbox.build(k));
        }
        row_el
    }

    /// The limit row: `sync.recordsetLimit` + the numeric input.
    fn limit_row(&self, dark: bool, k: &Kit) -> El {
        let limit = self.vm.recordset.as_ref().and_then(|r| r.limit);
        let mut row_el = layout::control_group("data-sync-recordset-limit-row", 8.0).child(
            k.muted_text(t("sync.recordsetLimit"), k.ty.text_xsmall)
                .w(64.0),
        );
        if let Some(bind) = &self.callbacks.bind_limit {
            let bind = bind.clone();
            let on_change = self.callbacks.on_change.clone();
            let recordset = self.vm.recordset.clone();
            let fallback = TextEdit::new(recordset::format_limit(limit));
            let edit = self
                .edits
                .as_ref()
                .map_or(&fallback, |edits| &edits.limit_edit);
            let field = TextField::new("data-sync-recordset-limit", edit)
                .pad_x(8.0)
                .framed(k, k.radius.md, k.c.surface_base)
                .width(144.0)
                .text_style(k.ty.text_xsmall)
                .placeholder(t("sync.recordsetUnbounded"))
                .on_edit({
                    let bind = bind.clone();
                    move |s: &mut S| bind(s)
                })
                .on_submit(move |s: &mut S, _tx: &mut Tx| {
                    let value = bind(s).text.clone();
                    if let Some(on_change) = &on_change {
                        let (next, invalid) = set_limit(recordset.as_ref(), &value);
                        if !invalid {
                            on_change(s, Some(next));
                        }
                    }
                })
                .build(dark);
            row_el = row_el.child(field);
        }
        row_el
    }
}

/// An Enter handler helper the tests reuse: nothing here — the limit error
/// paragraph renders from the host's flag, whose wiring the panel owns.
pub fn limit_error_text() -> &'static str {
    t("sync.recordsetLimitInvalid")
}
