//! `SetValueDateDialog`, ported from
//! `packages/frontend/src/windows/connection/SetValueDateDialog.tsx` (DBR-05).
//!
//! The dialog only *chooses* a value; applying hands the canonical temporal
//! string to the host through [`SetValueDateAction::Apply`]. No command runs
//! here, and a cleared picker applies SQL NULL exactly as React does.
//!
//! The live table owns the draft and applies it through the same staging
//! path as an in-place temporal edit.

use std::rc::Rc;

use rune::{row, El, TextEdit, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, Popover};

use crate::i18n::t;
use crate::ui::dialog::Dialog;
use crate::ui::kit::kit;
use crate::ui::temporal_input::{validation_error, TemporalKind, TemporalValueInput};

const ROOT: &str = "set-value-date-dialog";

/// React's `kind: 'date' | 'datetime'` union.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickerKind {
    #[default]
    Date,
    DateTime,
}

impl PickerKind {
    /// React passes the literal kind to `TemporalValueInput`.
    pub fn from_str(value: &str) -> Self {
        if value.eq_ignore_ascii_case("datetime") {
            Self::DateTime
        } else {
            Self::Date
        }
    }

    fn temporal(self) -> TemporalKind {
        match self {
            Self::Date => TemporalKind::Date,
            Self::DateTime => TemporalKind::DateTime,
        }
    }
}

/// Host-owned projection of the dialog props plus its draft.
#[derive(Clone, Debug, Default)]
pub struct SetValueDateDialogVm {
    pub open: bool,
    pub column_name: String,
    pub column_type: Option<String>,
    pub kind: PickerKind,
    pub draft: TextEdit,
}

impl SetValueDateDialogVm {
    /// React's description: `pickDate` plus ` · columnType` when present.
    pub fn description(&self) -> String {
        match self.column_type.as_deref() {
            Some(column_type) if !column_type.is_empty() => {
                format!("{} · {}", t("dataTable.pickDate"), column_type)
            }
            _ => t("dataTable.pickDate").to_owned(),
        }
    }
}

/// What the dialog asks the host to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetValueDateAction {
    Apply(String),
    Close,
}

type ActionFn<S> = Rc<dyn Fn(&mut S, SetValueDateAction) + 'static>;
type EditFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>;

type ActionTx<S> = Rc<dyn Fn(&mut S, SetValueDateAction, &mut Tx) + 'static>;

pub(crate) struct Controls {
    pub nullable: bool,
    pub calendar: Option<(Popover, El)>,
}

/// Build the dialog into the workspace overlay layer.
pub fn build<S: 'static>(
    vm: &SetValueDateDialogVm,
    edit: Option<EditFn<S>>,
    on_action: Option<ActionFn<S>>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    let on_action = on_action.map(|callback| {
        Rc::new(move |state: &mut S, action, _: &mut Tx| {
            callback(state, action);
        }) as ActionTx<S>
    });
    build_with_controls(
        vm,
        edit,
        on_action,
        Controls {
            nullable: true,
            calendar: None,
        },
        dark,
        layer,
    );
}

pub(crate) fn build_with_controls<S: 'static>(
    vm: &SetValueDateDialogVm,
    edit: Option<EditFn<S>>,
    on_action: Option<ActionTx<S>>,
    controls: Controls,
    dark: bool,
    layer: &mut Vec<El>,
) {
    if !vm.open {
        return;
    }
    let k = kit(dark);
    let mut picker =
        TemporalValueInput::new("set-value-date-picker", &vm.draft, vm.kind.temporal())
            .label(&vm.column_name)
            .nullable(controls.nullable)
            .height(32.0);
    if let Some(edit) = edit {
        let edit_commit = edit.clone();
        picker = picker.on_actions(
            move |s: &mut S| edit(s),
            move |s: &mut S, value: &str| {
                edit_commit(s).replace_text(value.to_owned());
            },
            move |_s: &mut S| {},
        );
    }
    let has_calendar = controls.calendar.is_some();
    let mut calendar_layer = Vec::new();
    let field = picker.build(dark).grow(1.0).min_w(0.0);
    let field = match controls.calendar {
        Some((popover, button)) => {
            let mut calendar_kit = k.clone();
            calendar_kit.popover_escape = true;
            popover
                .trigger(
                    row()
                        .w_full()
                        .center_y()
                        .px(4.0)
                        .radius(8.0)
                        .fill(k.c.surface_base)
                        .border(1.0, k.c.border_base)
                        .child(field)
                        .child(button),
                )
                .build(&calendar_kit, &mut calendar_layer)
                .w_full()
        }
        None => field,
    };
    let body = row().key("set-value-date-body").w_full().child(field);
    let close = {
        let callback = on_action.clone();
        move |state: &mut S, tx: &mut Tx| {
            if let Some(callback) = &callback {
                callback(state, SetValueDateAction::Close, tx);
            }
        }
    };

    let cancel_key = "set-value-date-cancel";
    let cancel = crate::ui::dialog::focused_enter(
        Button::new(t("common.cancel"))
            .variant(ButtonVariant::Outline)
            .control_size(ControlSize::Large)
            .on_press_tx(close.clone())
            .build(k)
            .key(cancel_key),
        cancel_key.into(),
        close.clone(),
    );
    let apply_key = "set-value-date-apply";
    let mut accent = k.clone();
    accent.c.bg_icon_button_contrast = k.c.bg_accent;
    let value = vm.draft.text.clone();
    let invalid = validation_error(vm.kind.temporal(), &value, controls.nullable).is_some();
    let apply_action = move |state: &mut S, tx: &mut Tx| {
        if !invalid {
            if let Some(callback) = &on_action {
                callback(state, SetValueDateAction::Apply(value.clone()), tx);
                callback(state, SetValueDateAction::Close, tx);
            }
        }
    };
    let apply = crate::ui::dialog::focused_enter(
        Button::new(t("common.confirm"))
            .variant(ButtonVariant::Submit)
            .control_size(ControlSize::Large)
            .disabled(invalid)
            .on_press_tx(apply_action.clone())
            .build(&accent)
            .key(apply_key),
        apply_key.into(),
        apply_action,
    );

    let dialog = Dialog::new(ROOT, vm.column_name.clone())
        .open(true)
        .description(vm.description())
        .child(body)
        .footer(cancel)
        .footer(apply)
        .on_close_tx_with_focused_enter(close);
    let dialog = if has_calendar {
        dialog
            .width(448.0)
            .fit()
            .header_pad((20.0, 18.0))
            .body_pad((37.0, 32.0))
            .footer_height(62.0)
    } else {
        dialog
    };
    dialog.build(k, layer);
    layer.extend(calendar_layer);
}
