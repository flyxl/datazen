//! Keyboard and pointer actions shared by the chat composer, messages and header.
use crate::i18n::t;
use crate::icons::{ICON_ARROW_UP, ICON_SQUARE};
use crate::ui::button::KeyedButton;
use rune::{El, Key, Tx};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit};
use std::rc::Rc;

type Action<S> = Option<Rc<dyn Fn(&mut S)>>;

/// Rune's press handles pointer and Space. Chat also accepts Enter on the
/// focused control, including when the action needs a transaction.
pub(super) fn activate<S: 'static>(
    el: El,
    action: impl Fn(&mut S, &mut Tx) + Clone + 'static,
) -> El {
    el.on_press_tx(action.clone()).on_key(move |s, event, tx| {
        if event.key != Key::Enter {
            return false;
        }
        action(s, tx);
        true
    })
}

pub(super) fn wire_button<S: 'static>(el: El, action: &Action<S>) -> El {
    let Some(action) = action.clone() else {
        return el;
    };
    activate(el, move |s, _| action(s))
}

/// Both composers expose the same control. Without a stop callback,
/// streaming keeps the send control and the composer's normal enablement.
pub(super) fn send_or_stop<S: 'static>(
    k: &Kit,
    streaming: bool,
    stop: &Action<S>,
    submit: &Action<S>,
    can_send: impl FnOnce() -> bool,
) -> El {
    if streaming && stop.is_some() {
        let button = IconButton::new(&ICON_SQUARE)
            .variant(IconButtonVariant::Neutral)
            .control_size(ControlSize::Small)
            .help(t("chat.stop"))
            .build_keyed(k, "ai-input-stop");
        return wire_button(button, stop);
    }
    let button = IconButton::new(&ICON_ARROW_UP)
        .variant(IconButtonVariant::Submit)
        .control_size(ControlSize::Small)
        .disabled(!can_send())
        .build_keyed(k, "ai-input-submit");
    wire_button(button, submit)
}
