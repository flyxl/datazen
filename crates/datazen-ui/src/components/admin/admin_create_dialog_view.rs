

use crate::ui::prelude::*;
use std::rc::Rc;

use rune::tok::Family;
use rune::TextEdit;
use rune::{Key, KeyEvent};

use super::admin_create_dialog::AdminCreateDialogState;
use crate::ui::copyable::CopyableError;
use crate::ui::dialog::Dialog;
use crate::ui::kit::primary_kit;
use crate::ui::spinner::{Spinner, SpinnerSize};

const PANEL_WIDTH: f32 = 448.0;
const BODY_MAX_HEIGHT: f32 = 400.0;
const FIELD_HEIGHT: f32 = 40.0;
const FIELD_TEXT: TextStyle = TextStyle::new(13.0, 400.0)
    .lh(20.0)
    .family(Family::SystemMono);

pub struct AdminCreateDialog<'a, S: 'static> {
    state: &'a AdminCreateDialogState,
    host: Option<Rc<dyn Fn(&mut S) -> &mut AdminCreateDialogState>>,
}

impl<'a, S: 'static> AdminCreateDialog<'a, S> {
    pub fn new(state: &'a AdminCreateDialogState) -> Self {
        Self { state, host: None }
    }

    pub fn host_mut(mut self, f: impl Fn(&mut S) -> &mut AdminCreateDialogState + 'static) -> Self {
        self.host = Some(Rc::new(f));
        self
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) {
        let state = self.state;
        if !state.is_open() {
            return;
        }
        let Some(host) = &self.host else {
            return;
        };
        let k = kit(dark);
        let title = t(&state.config().title_key).to_string();

        let mut body = col().w_full().gap(16.0).child(self.name_block(dark, host));
        for field in state.visible_fields() {
            body = body.child(self.schema_field(dark, host, field));
        }
        if let Some(error) = state.error() {
            let copy_host = Rc::clone(host);
            let copyable = CopyableError::new("admin-create-error", error)
                .copy_button(true)
                .copied(state.error_copied())
                .on_copy_tx(move |state: &mut S, _tx: &mut Tx| {
                    copy_host(state).set_error_copied(true);
                });
            body = body.child(copyable.build::<S>(k));
        }

        let close_host = Rc::clone(host);
        Dialog::new("admin-create-dialog", title.clone())
            .open_at(state.open_epoch())
            .width(PANEL_WIDTH)
            .fit_body(BODY_MAX_HEIGHT)
            .footer_height(61.0)
            .on_close(move |state: &mut S| close_host(state).close())
            .child(body)
            .footer(self.cancel_button(dark, host))
            .footer(self.submit_button(dark, host, &title))
            .build(k, layer);
    }

    fn name_block(
        &self,
        dark: bool,
        host: &Rc<dyn Fn(&mut S) -> &mut AdminCreateDialogState>,
    ) -> El {
        let k = kit(dark);
        let state = self.state;
        let edit_host = Rc::clone(host);
        let submit_host = Rc::clone(host);
        let focus_host = Rc::clone(host);
        let field = TextField::standard("admin-create-name-input", state.name_edit_ref())
            .text_style(FIELD_TEXT)
            .height(FIELD_HEIGHT)
            .pad_x(12.0)
            .placeholder(state.config().name_placeholder.clone())
            .on_edit(move |state: &mut S| edit_host(state).name_edit())
            .on_submit(move |state: &mut S, _tx: &mut Tx| {
                submit_host(state).create();
            })
            .build(dark)
            .on_layout_tx(move |state: &mut S, _rect: [f32; 4], tx: &mut Tx| {
                if focus_host(state).take_focus_name_request() {
                    tx.focus("admin-create-name-input", true);
                }
            });
        col()
            .w_full()
            .gap(4.0)
            .child(
                typography::caption(k, t(&state.config().name_label_key))
                    .key("admin-create-name-label"),
            )
            .child(field)
    }

    fn schema_field(
        &self,
        dark: bool,
        host: &Rc<dyn Fn(&mut S) -> &mut AdminCreateDialogState>,
        field: &super::admin_create_dialog::AdminSchemaField,
    ) -> El {
        let k = kit(dark);
        let state = self.state;
        let edit_host = Rc::clone(host);
        let field_name = field.name.clone();
        let empty = TextEdit::new(String::new());
        let edit = state.optional_edit_ref(&field.name).unwrap_or(&empty);
        let mut input = TextField::standard(format!("admin-create-field-{field_name}"), edit)
            .text_style(FIELD_TEXT)
            .height(FIELD_HEIGHT)
            .pad_x(12.0)
            .on_edit(move |state: &mut S| edit_host(state).optional_edit(&field_name));
        if let Some(placeholder) = field.placeholder() {
            input = input.placeholder(placeholder.to_string());
        }
        col()
            .w_full()
            .gap(4.0)
            .child(
                typography::caption(k, state.field_label(field))
                    .key(format!("admin-create-field-{}-label", field.name)),
            )
            .child(input.build(dark))
    }

    fn cancel_button(
        &self,
        dark: bool,
        host: &Rc<dyn Fn(&mut S) -> &mut AdminCreateDialogState>,
    ) -> El {
        let k = kit(dark);
        let cancel_label = t("common.cancel").to_string();
        let mut cancel = button::extra_large(cancel_label.clone(), ButtonVariant::GhostMuted)
            .help(cancel_label)
            .disabled(self.state.running() && self.state.config().keep_open_while_running)
            .build_keyed(k, "admin-create-cancel");
        let press_host = Rc::clone(host);
        let key_host = Rc::clone(host);
        cancel = cancel
            .on_press(move |state: &mut S| press_host(state).close())
            .on_key(move |state: &mut S, event: &KeyEvent, _tx: &mut Tx| {
                if event.key == Key::Enter {
                    key_host(state).close();
                    true
                } else {
                    false
                }
            });
        cancel
    }

    fn submit_button(
        &self,
        dark: bool,
        host: &Rc<dyn Fn(&mut S) -> &mut AdminCreateDialogState>,
        title: &str,
    ) -> El {
        let state = self.state;
        let press_host = Rc::clone(host);
        let mut submit = button::extra_large(title.to_string(), ButtonVariant::Neutral)
            .help(title.to_string())
            .disabled(!state.can_create());
        if state.running() {
            let title = title.to_string();
            submit = submit.label_with(move |font, ink| {
                row()
                    .gap(4.0)
                    .child(
                        Spinner::new("admin-create-submit-spinner")
                            .size(SpinnerSize::Lg)
                            .build(dark),
                    )
                    .child(styled_text(title, font, ink))
            });
        }
        let primary = primary_kit(dark);
        let mut submit = submit.build_keyed(&primary, "admin-create-submit");
        let key_host = Rc::clone(host);
        submit = submit
            .on_press(move |state: &mut S| press_host(state).create())
            .on_key(move |state: &mut S, event: &KeyEvent, _tx: &mut Tx| {
                if event.key == Key::Enter {
                    key_host(state).create();
                    true
                } else {
                    false
                }
            });
        submit
    }
}
