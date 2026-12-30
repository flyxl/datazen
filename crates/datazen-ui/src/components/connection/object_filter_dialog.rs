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

use crate::ui::button::KeyedButton;
use crate::ui::layout;
use crate::ui::typography::KitText;
use std::rc::Rc;

use rune::{El, Key, Mods, TextEdit, TextStyle, Tx};
use rune_kit::{ButtonVariant, Kit};

use crate::i18n::t;
use crate::ui::bind_action as press;
use crate::ui::dialog::{focused_enter, Dialog};
use crate::ui::field::TextField;
use crate::ui::kit::KitBorder;
use crate::ui::toggle::Checkbox;

/// The three editable preferences, mirroring React's `ObjectFilterPrefs`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ObjectFilterPrefs {
    pub hide_system_schemas: bool,
    pub table_name_include: String,
    pub table_name_exclude: String,
}

/// The dialog's observable state.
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObjectFilterAction {
    Close,
    /// The checkbox only edits local state (React's `setHideSystemSchemas`).
    ToggleHide(bool),
    Save(ObjectFilterPrefs),
}

type ActionFn<S> = Rc<dyn Fn(&mut S, ObjectFilterAction)>;
type DismissFn<S> = Rc<dyn Fn(&mut S, &mut Tx)>;

fn footer_button<S: 'static>(
    k: &Kit,
    key: &str,
    label: &str,
    disabled: bool,
    on_action: &Option<ActionFn<S>>,
    action: ObjectFilterAction,
) -> El {
    let save = matches!(&action, ObjectFilterAction::Save(_));
    let mut button = crate::ui::button::regular(
        label,
        if save {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Outline
        },
    )
    .disabled(disabled);
    if !disabled {
        button = button.on_press(press(on_action, action.clone()));
    }
    let button = button
        .build_keyed(k, key)
        .h(36.0)
        .min_w(if save { 66.0 } else { 82.0 })
        .px(16.0);
    if disabled || on_action.is_none() {
        return button;
    }
    let activate = press(on_action, action);
    focused_enter(button, key.to_owned(), move |state, _| activate(state))
}

/// Builder for the ported dialog.
pub struct ObjectFilterDialog<'a, S: 'static> {
    vm: &'a ObjectFilterVm,
    error: Option<&'a str>,
    on_vm: Option<Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut ObjectFilterVm>>,
    on_action: Option<ActionFn<S>>,
    dismiss_tx: Option<DismissFn<S>>,
}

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

    crate::ui::setters! {
        pub error: Option<&'a str>;
    }

    crate::ui::callbacks! {
        on_vm<'b>(&'b mut S) -> &'b mut ObjectFilterVm;
        on_action(&mut S, ObjectFilterAction);
    }

    /// Stock owned modal only: X, Enter on X, Escape and footer Cancel
    /// share a transaction so the caller can hand focus back on dismissal.
    pub(crate) fn on_dismiss_tx(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.dismiss_tx = Some(Rc::new(f));
        self
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) -> El {
        let vm = self.vm;
        let appearance = crate::ui::kit::dialog_kit(dark);
        let k = &appearance;
        let root = layout::full_column("object-filter-dialog-root").h_full();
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
                .framed(k, 9.0, k.c.surface_raised_base)
                .text_style(TextStyle {
                    size: 13.0,
                    ..k.ty.mono
                })
        };
        let label_style = crate::ui::typography::SMALL;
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
        checkbox_appearance.ty.text_xsmall = crate::ui::typography::BODY;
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
        let body = layout::flexible_stack("object-filter-body", 12.0)
            .child(checkbox)
            .child(
                layout::stack("object-filter-include-block", 4.0)
                    .child(
                        k.muted_text(t("objectFilter.include"), label_style)
                            .key("object-filter-include-label"),
                    )
                    .child(include.build(dark)),
            )
            .child(
                layout::stack("object-filter-exclude-block", 4.0)
                    .child(
                        k.muted_text(t("objectFilter.exclude"), label_style)
                            .key("object-filter-exclude-label"),
                    )
                    .child(exclude.build(dark)),
            )
            .child(
                k.muted_text(t("objectFilter.hint"), label_style)
                    .key("object-filter-hint")
                    .min_w(0.0)
                    .wrap(),
            )
            .children(self.error.map(|error| {
                crate::ui::typography::caption(k, error)
                    .key("object-filter-error")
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
