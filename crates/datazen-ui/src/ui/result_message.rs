//! The compact result dialog shared by connection and query actions.

use std::{rc::Rc, time::Duration};

use rune::{El, Tx, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::{
    i18n::t,
    icons::{ICON_ALERT_TRIANGLE, ICON_CHECK, ICON_CIRCLE_CHECK, ICON_COPY},
    ui::{
        dialog::{Dialog, focused_enter},
        kit::kit,
    },
};

pub const MESSAGE_DIALOG_KEY: &str = "result-message-dialog";
pub const MESSAGE_OK_KEY: &str = "result-message-ok";
const COPY_KEY: &str = "result-message-copy";
pub(crate) const COPY_FEEDBACK: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MessageKind {
    #[default]
    Error,
    Success,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MessageDialogState {
    pub open: bool,
    pub kind: MessageKind,
    pub text: String,
}

type Close<S> = Rc<dyn Fn(&mut S, &mut Tx)>;
type Copy<S> = Rc<dyn Fn(&mut S, &mut Tx, &str)>;

pub(crate) struct ResultMessageDialog<'a, S> {
    pub message: &'a MessageDialogState,
    pub epoch: u64,
    pub copied: bool,
    pub on_close: Close<S>,
    pub on_copy: Option<Copy<S>>,
}

impl<S: 'static> ResultMessageDialog<'_, S> {
    pub(crate) fn mount(self, dark: bool, layer: &mut Vec<El>) {
        if !self.message.open {
            return;
        }
        let k = kit(dark);
        let is_error = self.message.kind == MessageKind::Error;
        let (title, glyph, tint) = if is_error {
            (t("common.error"), &ICON_ALERT_TRIANGLE, k.c.danger.fg)
        } else {
            (t("common.success"), &ICON_CIRCLE_CHECK, k.c.success.fg)
        };
        let body = row()
            .w_full()
            .min_w(0.0)
            .items_start()
            .gap(12.0)
            .child(icon(glyph, 20.0).mt(2.0).color(tint).a11y_hidden())
            .child(
                text(self.message.text.clone())
                    .key("result-message-text")
                    .grow(1.0)
                    .min_w(0.0)
                    .font(k.ty.body)
                    .color(k.c.text_muted)
                    .selectable(true)
                    .wrap_anywhere(),
            );

        let mut footer = row()
            .w_full()
            .min_w(0.0)
            .items_center()
            .justify_between()
            .gap(8.0);
        if is_error {
            let (label, glyph) = if self.copied {
                (t("common.copied"), &ICON_CHECK)
            } else {
                (t("common.copy"), &ICON_COPY)
            };
            let message = self.message.text.clone();
            let on_copy = self.on_copy;
            let copy = move |s: &mut S, tx: &mut Tx| {
                tx.copy(message.clone());
                tx.wake_after(COPY_FEEDBACK);
                if let Some(handler) = &on_copy {
                    handler(s, tx, &message);
                }
            };
            let control = Button::new(label)
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .icon(glyph)
                .build(k)
                .key(COPY_KEY)
                .on_press_tx(copy.clone());
            footer = footer.child(focused_enter(control, COPY_KEY.to_owned(), copy));
        } else {
            footer = footer.child(col());
        }
        let close = self.on_close.clone();
        let ok = Button::new(t("common.ok"))
            .variant(ButtonVariant::Contrast)
            .control_size(ControlSize::Large)
            .build(k)
            .key(MESSAGE_OK_KEY)
            .on_press_tx(move |state, tx| close(state, tx));
        let close = self.on_close.clone();
        footer = footer.child(focused_enter(
            ok,
            MESSAGE_OK_KEY.to_owned(),
            move |state, tx| {
                close(state, tx);
            },
        ));
        let on_close = self.on_close;
        Dialog::new(MESSAGE_DIALOG_KEY, title)
            .open(true)
            .open_epoch(self.epoch)
            .width(384.0)
            .fit()
            .body_max_height(280.0)
            .child(body)
            .footer(footer)
            .on_close_tx_with_focused_enter(move |state, tx| on_close(state, tx))
            .build(k, layer);
    }
}
