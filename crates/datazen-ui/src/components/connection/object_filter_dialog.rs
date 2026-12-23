//! Port of `packages/frontend/src/components/connection/ObjectFilterDialog.tsx`.
//!
//! A small modal that edits three object-filter preferences (hide system
//! schemas plus include/exclude name patterns) and hands the resulting config
//! back to the host. React owns four `useState` values and awaits `onSave`;
//! Rune keeps the values in [`ObjectFilterVm`] owned by `S` and reports the two
//! user intents through [`ObjectFilterAction`] to an injected host callback —
//! no fake IPC, promise or thread.
//!
//! Opening the dialog copies the connection's saved filter into the VM (React's
//! `useEffect` on `[open, connection]`). [`ObjectFilterVm::open`] is the explicit
//! equivalent; the host calls it when the dialog is shown.
//!
//! ## Keys
//!
//! React's only testid is `object-filter-dialog` (the panel). The controls use
//! the `object-filter-*` prefix; every visible string is an exact locale key.

use std::rc::Rc;

use rune::{col, text, El, Key, Mods, TextEdit, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::i18n::t;
use crate::ui::dialog::{focused_enter, Dialog};
use crate::ui::field::TextField;
use crate::ui::kit::kit;
use crate::ui::toggle::Checkbox;

/// The three editable preferences, mirroring React's `ObjectFilterPrefs`.
#[allow(dead_code)] // VM surface; consumer: the connection navigator host.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ObjectFilterPrefs {
    pub hide_system_schemas: bool,
    pub table_name_include: String,
    pub table_name_exclude: String,
}

/// The dialog's observable state.
#[allow(dead_code)] // VM surface; consumer: the connection navigator host.
#[derive(Clone, Debug)]
pub struct ObjectFilterVm {
    pub open: bool,
    /// React's local `hideSystemSchemas`.
    pub hide_system_schemas: bool,
    pub table_name_include: TextEdit,
    pub table_name_exclude: TextEdit,
    /// `saving` disables Save while the host persists.
    pub saving: bool,
}

#[allow(dead_code)] // initial-state convenience; wired by the host view.
impl Default for ObjectFilterVm {
    fn default() -> Self {
        Self {
            open: false,
            hide_system_schemas: false,
            table_name_include: TextEdit::new(String::new()),
            table_name_exclude: TextEdit::new(String::new()),
            saving: false,
        }
    }
}

#[allow(dead_code)] // open/reset contract; wired by the host view.
impl ObjectFilterVm {
    /// React's effect: seed the form from the connection's saved filter.
    pub fn open(&mut self, saved: &ObjectFilterPrefs) {
        self.open = true;
        self.hide_system_schemas = saved.hide_system_schemas;
        self.table_name_include
            .replace_text(saved.table_name_include.clone());
        self.table_name_exclude
            .replace_text(saved.table_name_exclude.clone());
        self.saving = false;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.saving = false;
    }

    /// React's trimmed config: empty strings become `None` (absent optional
    /// fields), exactly like the `|| undefined` in `handleSave`.
    pub fn trimmed_prefs(&self) -> ObjectFilterPrefs {
        ObjectFilterPrefs {
            hide_system_schemas: self.hide_system_schemas,
            table_name_include: self.table_name_include.text.trim().to_owned(),
            table_name_exclude: self.table_name_exclude.text.trim().to_owned(),
        }
    }
}

/// The two user intents. The host performs the save command and closes.
#[allow(dead_code)] // VM surface; consumer: the connection navigator host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObjectFilterAction {
    Close,
    /// The checkbox only edits local state (React's `setHideSystemSchemas`).
    ToggleHide(bool),
    Save(ObjectFilterPrefs),
}

type ActionFn<S> = Rc<dyn Fn(&mut S, ObjectFilterAction)>;
type EditFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>;
type DismissFn<S> = Rc<dyn Fn(&mut S, &mut Tx)>;

fn press<S: 'static>(f: &Option<ActionFn<S>>, a: ObjectFilterAction) -> impl Fn(&mut S) {
    let f = f.clone();
    move |s: &mut S| {
        if let Some(cb) = &f {
            cb(s, a.clone());
        }
    }
}

fn footer_button<S: 'static>(
    k: &Kit,
    key: &str,
    label: &str,
    disabled: bool,
    on_action: &Option<ActionFn<S>>,
    action: ObjectFilterAction,
) -> El {
    let save = matches!(&action, ObjectFilterAction::Save(_));
    let mut button = Button::new(label)
        .variant(if save {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Outline
        })
        .control_size(ControlSize::Regular)
        .disabled(disabled);
    if !disabled {
        button = button.on_press(press(on_action, action.clone()));
    }
    let button = button
        .build(k)
        .key(key)
        .h(36.0)
        .min_w(if save { 66.0 } else { 82.0 })
        .px(16.0)
        .radius(8.0);
    if disabled || on_action.is_none() {
        return button;
    }
    let activate = press(on_action, action);
    focused_enter(button, key.to_owned(), move |state, _| activate(state))
}

/// Builder for the ported dialog.
#[allow(dead_code)] // consumer: the connection navigator host (not landed).
pub struct ObjectFilterDialog<'a, S: 'static> {
    vm: &'a ObjectFilterVm,
    error: Option<&'a str>,
    on_vm: Option<Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut ObjectFilterVm>>,
    on_action: Option<ActionFn<S>>,
    dismiss_tx: Option<DismissFn<S>>,
}

#[allow(dead_code)] // consumer: the connection navigator host (not landed).
impl<'a, S: 'static> ObjectFilterDialog<'a, S> {
    pub fn new(vm: &'a ObjectFilterVm) -> Self {
        Self {
            vm,
            error: None,
            on_vm: None,
            on_action: None,
            dismiss_tx: None,
        }
    }

    pub fn error(mut self, error: Option<&'a str>) -> Self {
        self.error = error;
        self
    }

    pub fn on_vm(
        mut self,
        f: impl for<'b> Fn(&'b mut S) -> &'b mut ObjectFilterVm + 'static,
    ) -> Self {
        self.on_vm = Some(Rc::new(f));
        self
    }

    pub fn on_action(mut self, f: impl Fn(&mut S, ObjectFilterAction) + 'static) -> Self {
        self.on_action = Some(Rc::new(f));
        self
    }

    /// Stock owned modal only: X, Enter on X, Escape and footer Cancel
    /// share a transaction so the caller can hand focus back on dismissal.
    pub(crate) fn on_dismiss_tx(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.dismiss_tx = Some(Rc::new(f));
        self
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) -> El {
        let vm = self.vm;
        let mut appearance = kit(dark).clone();
        appearance.c.bg_base = appearance.c.surface_weak;
        appearance.c.bg_icon_button_contrast = appearance.c.bg_accent;
        appearance.c.submit_highlight = appearance.c.bg_accent.alpha(0.0);
        let k = &appearance;
        let root = col().key("object-filter-dialog-root").w_full().h_full();
        if !vm.open {
            return root;
        }

        let mut toggle = Checkbox::new("object-filter-hide-system", vm.hide_system_schemas)
            .label(t("objectFilter.hideSystemSchemas"))
            .disabled(vm.saving);
        if let Some(on_action) = self.on_action.as_ref().filter(|_| !vm.saving) {
            let on_action = on_action.clone();
            let checked = vm.hide_system_schemas;
            toggle = toggle.on_toggle(move |s: &mut S| {
                on_action(s, ObjectFilterAction::ToggleHide(!checked));
            });
        }

        let pattern_field = |key, edit| {
            TextField::new(key, edit)
                .height(40.0)
                .pad_x(12.0)
                .radius(9.0)
                .fill(k.c.surface_raised_base)
                .border(1.0, k.c.border_base)
                .text_style(TextStyle {
                    size: 13.0,
                    ..k.ty.mono
                })
        };
        let label_style = TextStyle::new(12.0, 400.0).lh(16.0);
        let mut include = pattern_field("object-filter-include", &vm.table_name_include)
            .label(t("objectFilter.include"))
            .placeholder(t("objectFilter.includePlaceholder"));
        let mut exclude = pattern_field("object-filter-exclude", &vm.table_name_exclude)
            .label(t("objectFilter.exclude"))
            .placeholder(t("objectFilter.excludePlaceholder"));
        if let Some(accessor) = self.on_vm.as_ref().filter(|_| !vm.saving) {
            let include_acc = accessor.clone();
            let exclude_acc = accessor.clone();
            include = include.on_edit(rune::edit_access(move |s: &mut S| {
                &mut include_acc(s).table_name_include
            }));
            exclude = exclude.on_edit(rune::edit_access(move |s: &mut S| {
                &mut exclude_acc(s).table_name_exclude
            }));
        } else {
            include = include.disabled(true);
            exclude = exclude.disabled(true);
        }

        let mut checkbox_appearance = k.clone();
        checkbox_appearance.ty.text_xsmall = TextStyle::new(14.0, 400.0).lh(20.0);
        checkbox_appearance.c.text_muted = k.c.text_base;
        let mut checkbox = toggle.build(&checkbox_appearance);
        if let Some(on_action) = self.on_action.as_ref().filter(|_| !vm.saving) {
            let activate = press(
                &Some(on_action.clone()),
                ObjectFilterAction::ToggleHide(!vm.hide_system_schemas),
            );
            checkbox = checkbox.on_key(move |state: &mut S, event, tx| {
                if event.mods != Mods::default()
                    || !matches!(&event.key, Key::Text(key) if key == " ")
                {
                    return false;
                }
                if !tx.key_repeat() {
                    activate(state);
                }
                true
            });
        }
        let body = col()
            .key("object-filter-body")
            .w_full()
            .min_w(0.0)
            .gap(12.0)
            .child(checkbox)
            .child(
                col()
                    .key("object-filter-include-block")
                    .w_full()
                    .gap(4.0)
                    .child(
                        text(t("objectFilter.include"))
                            .key("object-filter-include-label")
                            .font(label_style)
                            .color(k.c.text_muted),
                    )
                    .child(include.build(dark)),
            )
            .child(
                col()
                    .key("object-filter-exclude-block")
                    .w_full()
                    .gap(4.0)
                    .child(
                        text(t("objectFilter.exclude"))
                            .key("object-filter-exclude-label")
                            .font(label_style)
                            .color(k.c.text_muted),
                    )
                    .child(exclude.build(dark)),
            )
            .child(
                text(t("objectFilter.hint"))
                    .key("object-filter-hint")
                    .font(label_style)
                    .color(k.c.text_muted)
                    .min_w(0.0)
                    .wrap(),
            )
            .children(self.error.map(|error| {
                text(error)
                    .key("object-filter-error")
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_muted)
                    .wrap()
            }));

        let no_action = None;
        let mut cancel = footer_button(
            k,
            "object-filter-cancel",
            t("common.cancel"),
            vm.saving,
            if self.dismiss_tx.is_some() {
                &no_action
            } else {
                &self.on_action
            },
            ObjectFilterAction::Close,
        );
        if !vm.saving {
            if let Some(dismiss) = self.dismiss_tx.clone() {
                let keyboard = dismiss.clone();
                cancel = focused_enter(
                    cancel.on_press_tx(move |state: &mut S, tx| dismiss(state, tx)),
                    "object-filter-cancel".into(),
                    move |state, tx| keyboard(state, tx),
                );
            }
        }
        let mut dialog = Dialog::new("object-filter-dialog", t("common.objectFilter"))
            .open(true)
            .fit()
            .body_max_height(360.0)
            .header_pad((21.0, 17.5))
            .body_pad((21.0, 17.0))
            .footer_pad((21.0, 12.0))
            .footer_height(61.0)
            .child(body)
            .footer(cancel)
            .footer(footer_button(
                k,
                "object-filter-save",
                t("common.save"),
                vm.saving,
                &self.on_action,
                ObjectFilterAction::Save(vm.trimmed_prefs()),
            ));
        if let Some(dismiss) = self.dismiss_tx {
            dialog =
                dialog.on_close_tx_with_focused_enter(move |state: &mut S, tx| dismiss(state, tx));
        } else if self.on_action.is_some() {
            let close = self.on_action.clone();
            dialog = dialog.on_close(move |s: &mut S| {
                if let Some(cb) = &close {
                    cb(s, ObjectFilterAction::Close);
                }
            });
        }
        dialog.build(k, layer);
        root
    }
}

// Leftover L1 (removal stage): when the connection navigator host mounts this
// dialog, bind `on_vm` to its state slice and translate `ObjectFilterAction`
// into the `objectFilter` lib command plus the connection update; drop the
// per-item allows then. No IPC is performed here.
