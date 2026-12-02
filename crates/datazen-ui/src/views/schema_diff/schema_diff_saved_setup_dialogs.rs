//! Port of `packages/frontend/src/windows/schema-diff/
//! SchemaDiffSavedSetupDialogs.tsx` (T229) — the two saved-setup
//! dialogs.
//!
//! The import-config dialog (paste a shared diff setup's JSON; the
//! confirm is disabled until the text trims non-empty, and any error
//! from the apply is a copyable line under the field) and the
//! profile-save dialog (name the current setup; the confirm is disabled
//! until the name trims non-empty). Closing either dialog clears its
//! text and its error (a stale error must not greet the next open).
//!
//! ## What maps where
//!
//! - `useSchemaDiffSavedSetups` (the state machine both dialogs read
//!   and drive) is T411's hook; this component takes the projection
//!   ([`SavedSetupDialogsVm`]) plus callbacks, the component-store
//!   split every schema-diff port uses.
//! - `Dialog`/`Button`/`CopyableError` map to the engine's
//!   `ui/dialog.rs`, kit buttons and `ui/copyable.rs`.
//! - The textarea/input edits land in host-owned `TextEdit`s (the
//!   slots), and every edit clears a present error (React's onChange
//!   half).
//! - React testids stay verbatim: `schema-diff-import-config-dialog`,
//!   `schema-diff-import-config-text`, `schema-diff-import-config-
//!   confirm`, `schema-diff-import-config-error`,
//!   `schema-diff-profile-dialog`, `schema-diff-profile-name`,
//!   `schema-diff-profile-save-confirm`.
//!
use std::rc::Rc;

use rune::{
    Cursor, El, Icon, Phase, ScrollSpec, TextEdit, TextStyle, Tx, col, el, icon, text_input,
};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::i18n::t;
use crate::ui::copyable::CopyableError;
use crate::ui::dialog::{Dialog, focused_enter};
use crate::ui::field::TextField;
use crate::ui::kit::kit;

/// The dialogs' projection of `useSchemaDiffSavedSetups` (T411's hook).
pub struct SavedSetupDialogsVm<'a> {
    /// `importConfigOpen`.
    pub import_config_open: bool,
    /// `importConfigText`'s edit (the pasted JSON).
    pub import_config_text: &'a TextEdit,
    /// `importConfigError`.
    pub import_config_error: Option<&'a str>,
    /// `profileDialogOpen`.
    pub profile_dialog_open: bool,
    /// `profileName`'s edit.
    pub profile_name: &'a TextEdit,
    /// `profileError`.
    pub profile_error: Option<&'a str>,
}

/// The two saved-setup dialogs, built per frame over the host's `S`.
pub struct SchemaDiffSavedSetupDialogs<'a, S: 'static> {
    vm: SavedSetupDialogsVm<'a>,
    viewport_height: f32,
    importing: bool,
    import_height: f32,
    on_resize_import: Option<Resize<S>>,
    saving: bool,
    // The import dialog's callbacks.
    on_close_import: Option<ActTx<S>>,
    on_import_text_edit: Option<EditSlot<S>>,
    on_apply_import: Option<Act<S>>,
    // The profile dialog's callbacks.
    on_close_profile: Option<ActTx<S>>,
    on_profile_name_edit: Option<EditSlot<S>>,
    on_save_profile: Option<Act<S>>,
}

type Act<S> = Rc<dyn Fn(&mut S)>;
type ActTx<S> = Rc<dyn Fn(&mut S, &mut Tx)>;
type EditSlot<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>;
type Resize<S> = Rc<dyn Fn(&mut S, f32)>;

const DEFAULT_IMPORT_HEIGHT: f32 = 192.0;
static RESIZE_GRIP: Icon = Icon {
    name: "schema-config-resize-grip",
    view: 12.0,
    body: r#"<path d="M2 10L10 2M6 10L10 6" fill="none" stroke="currentColor" stroke-width="1"/>"#,
};

struct Actions<'a, S> {
    dialog_key: &'static str,
    confirm_key: &'static str,
    caption: &'a str,
    confirm_enabled: bool,
    dismiss_enabled: bool,
    close: &'a Option<ActTx<S>>,
    confirm: &'a Option<Act<S>>,
}

impl<S: 'static> Actions<'_, S> {
    fn attach(self, mut dialog: Dialog, k: &Kit) -> Dialog {
        let cancel_key = format!("{}-cancel", self.dialog_key);
        let mut secondary = k.clone();
        secondary.c.text_base = k.c.text_muted;
        let cancel = Button::new(t("common.cancel"))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::ExtraLarge)
            .disabled(!self.dismiss_enabled)
            .build(&secondary)
            .key(cancel_key.clone())
            .h(36.0);
        let cancel = if let Some(close) = self.close {
            let dismiss = Rc::clone(close);
            dialog =
                dialog.on_close_tx_with_focused_enter(move |state: &mut S, tx| dismiss(state, tx));
            if self.dismiss_enabled {
                let on_press = Rc::clone(close);
                let enter = Rc::clone(close);
                focused_enter(
                    cancel.on_press_tx(move |state: &mut S, tx| on_press(state, tx)),
                    cancel_key,
                    move |state: &mut S, tx| enter(state, tx),
                )
            } else {
                cancel
            }
        } else {
            cancel
        };
        let mut primary = k.clone();
        primary.c.bg_button_neutral = k.c.bg_accent;
        primary.c.text_base = k.c.submit_fg;
        primary.c.hover = k.c.submit_hover;
        let submit = Button::new(self.caption)
            .control_size(ControlSize::ExtraLarge)
            .disabled(!self.confirm_enabled)
            .build(&primary)
            .key(self.confirm_key)
            .h(36.0);
        let submit = if let Some(confirm) = self.confirm.as_ref().filter(|_| self.confirm_enabled) {
            let on_press = Rc::clone(confirm);
            let enter = Rc::clone(confirm);
            focused_enter(
                submit.on_press(move |state: &mut S| on_press(state)),
                self.confirm_key.to_owned(),
                move |state: &mut S, _| enter(state),
            )
        } else {
            submit
        };
        dialog.footer(cancel).footer(submit)
    }
}

impl<'a, S: 'static> SchemaDiffSavedSetupDialogs<'a, S> {
    /// Build over the projection (one frame's borrow).
    pub fn over(vm: SavedSetupDialogsVm<'a>) -> Self {
        Self {
            vm,
            viewport_height: 640.0,
            importing: false,
            import_height: DEFAULT_IMPORT_HEIGHT,
            on_resize_import: None,
            saving: false,
            on_close_import: None,
            on_import_text_edit: None,
            on_apply_import: None,
            on_close_profile: None,
            on_profile_name_edit: None,
            on_save_profile: None,
        }
    }

    pub fn viewport_height(mut self, height: f32) -> Self {
        self.viewport_height = height;
        self
    }

    pub fn resizable_import(
        mut self,
        height: Option<f32>,
        resize: impl Fn(&mut S, f32) + 'static,
    ) -> Self {
        self.import_height = height.unwrap_or(DEFAULT_IMPORT_HEIGHT);
        self.on_resize_import = Some(Rc::new(resize));
        self
    }

    pub fn pending(mut self, importing: bool, saving: bool) -> Self {
        self.importing = importing;
        self.saving = saving;
        self
    }

    /// The import dialog's close (cancel / Escape / X): close, clear the
    /// text and the error.
    pub fn on_close_import(self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_close_import_tx(move |state, _| f(state))
    }

    pub fn on_close_import_tx(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.on_close_import = Some(Rc::new(f));
        self
    }

    /// The pasted-JSON field's edit slot (the host also clears a present
    /// error on every edit).
    pub fn on_import_text_edit(
        mut self,
        f: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
    ) -> Self {
        self.on_import_text_edit = Some(Rc::new(f));
        self
    }

    /// The confirm press (disabled until the text trims non-empty): the
    /// host applies the pasted config.
    pub fn on_apply_import(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_apply_import = Some(Rc::new(f));
        self
    }

    /// The profile dialog's close: close and clear the error.
    pub fn on_close_profile(self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_close_profile_tx(move |state, _| f(state))
    }

    pub fn on_close_profile_tx(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.on_close_profile = Some(Rc::new(f));
        self
    }

    /// The name field's edit slot.
    pub fn on_profile_name_edit(
        mut self,
        f: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
    ) -> Self {
        self.on_profile_name_edit = Some(Rc::new(f));
        self
    }

    /// The save press (disabled until the name trims non-empty).
    pub fn on_save_profile(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_save_profile = Some(Rc::new(f));
        self
    }

    /// Paint both dialogs into `layer` (each only while open).
    pub fn build(self, dark: bool, layer: &mut Vec<El>) {
        if !self.vm.import_config_open && !self.vm.profile_dialog_open {
            return;
        }
        let mut k = kit(dark).clone();
        k.c.bg_base = k.c.layer_02;
        if self.vm.import_config_open {
            self.build_import_dialog(&k, layer);
        }
        if self.vm.profile_dialog_open {
            self.build_profile_dialog(dark, &k, layer);
        }
    }

    fn body_height(&self) -> f32 {
        (self.viewport_height - 180.0)
            .min(self.viewport_height * 0.7)
            .max(96.0)
    }

    fn build_import_dialog(&self, k: &Kit, layer: &mut Vec<El>) {
        const KEY: &str = "schema-diff-import-config-dialog";
        let placeholder = t("schemaDiff.importConfigPlaceholder");
        let max_height = (self.body_height() - 32.0).max(DEFAULT_IMPORT_HEIGHT);
        let field_height = self.import_height.clamp(64.0, max_height);
        let mut editor = text_input(
            self.vm.import_config_text,
            TextStyle::new(12.0, 400.0).mono().lh(16.0),
        )
        .key("input")
        .w_full()
        .min_h(field_height - 18.0)
        .color(k.c.text_base)
        .caret(k.c.text_base, k.selection())
        .label(placeholder)
        .placeholder(placeholder, k.c.text_faint)
        .wrap_anywhere()
        .disabled(self.importing);
        if let Some(edit) = &self.on_import_text_edit {
            let edit = Rc::clone(edit);
            editor = editor.on_edit(move |state: &mut S| edit(state));
        }
        let viewport = col()
            .key("schema-diff-import-config-scroll")
            .w_full()
            .h_full()
            .px(12.0)
            .py(8.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(editor.animate_edit_layout());
        let mut area = col()
            .key("schema-diff-import-config-text")
            .w_full()
            .h(field_height)
            .radius(6.0)
            .fill(k.c.surface_base)
            .border(1.0, k.c.border_base)
            .child(viewport);
        if let Some(resize) = self.on_resize_import.as_ref().filter(|_| !self.importing) {
            let resize = Rc::clone(resize);
            area = area.child(
                el().key("schema-diff-import-config-resize")
                    .size(14.0, 14.0)
                    .pin(None, None, Some(1.0), Some(1.0))
                    .center()
                    .a11y_hidden()
                    .cursor(Cursor::ResizeRow)
                    .preserve_focus_on_press(true)
                    .child(icon(&RESIZE_GRIP, 12.0).color(k.c.text_faint))
                    .on_drag(move |state: &mut S, drag, _| match drag.phase {
                        Phase::Down => drag.data = field_height,
                        Phase::Move => resize(state, (drag.data + drag.dy).clamp(64.0, max_height)),
                        Phase::Up if drag.cancelled() => resize(state, drag.data),
                        Phase::Up => {}
                    }),
            );
        }
        let dialog = Dialog::new(KEY, t("schemaDiff.importConfigTitle"))
            .open(true)
            .fit()
            .description(t("schemaDiff.importConfigHint"))
            .header_pad((20.0, 17.0))
            .body_max_height(self.body_height())
            .footer_height(60.0)
            .child(field_with_error::<S>(
                area,
                "schema-diff-import-config-error",
                self.vm.import_config_error,
                k,
            ));
        Actions {
            dialog_key: KEY,
            confirm_key: "schema-diff-import-config-confirm",
            caption: t("schemaDiff.importConfigConfirm"),
            confirm_enabled: !self.importing && !self.vm.import_config_text.text.trim().is_empty(),
            dismiss_enabled: true,
            close: &self.on_close_import,
            confirm: &self.on_apply_import,
        }
        .attach(dialog, k)
        .build(k, layer);
    }

    fn build_profile_dialog(&self, dark: bool, k: &Kit, layer: &mut Vec<El>) {
        const KEY: &str = "schema-diff-profile-dialog";
        let mut field = TextField::new("schema-diff-profile-name", self.vm.profile_name)
            .height(36.0)
            .pad_x(10.0)
            .fill(k.c.surface_base)
            .border(1.0, k.c.border_base)
            .radius(6.0)
            .text_style(TextStyle::new(14.0, 400.0).lh(20.0))
            .disabled(self.saving)
            .placeholder(t("schemaDiff.profileNamePlaceholder"));
        if let Some(edit) = &self.on_profile_name_edit {
            let edit = Rc::clone(edit);
            field = field.on_edit(move |state: &mut S| edit(state));
        }
        let dialog = Dialog::new(KEY, t("schemaDiff.profileSaveTitle"))
            .open(true)
            .fit()
            .description(t("schemaDiff.profileSaveHint"))
            .header_pad((20.0, 17.0))
            .body_max_height(self.body_height())
            .footer_height(60.0)
            .child(field_with_error::<S>(
                field.build(dark),
                "schema-diff-profile-error",
                self.vm.profile_error,
                k,
            ));
        Actions {
            dialog_key: KEY,
            confirm_key: "schema-diff-profile-save-confirm",
            caption: t("schemaDiff.profileSave"),
            confirm_enabled: !self.saving && !self.vm.profile_name.text.trim().is_empty(),
            dismiss_enabled: !self.saving,
            close: &self.on_close_profile,
            confirm: &self.on_save_profile,
        }
        .attach(dialog, k)
        .build(k, layer);
    }
}

fn field_with_error<S: 'static>(field: El, key: &str, error: Option<&str>, k: &Kit) -> El {
    col()
        .w_full()
        .gap(8.0)
        .child(field)
        .children(error.map(|error| {
            CopyableError::new(key, error)
                .text_style(TextStyle::new(16.0, 400.0).lh(24.0))
                .build::<S>(k)
        }))
}
