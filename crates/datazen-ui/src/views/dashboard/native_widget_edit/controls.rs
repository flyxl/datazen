//! Panel geometry and keyboard activation shared by the three report editors.
use crate::ui::button::KeyedButton;
use crate::ui::layout::Flexible;
use crate::{
    i18n::t,
    state_def::AppState,
    ui::{button, dialog::focused_enter},
};
use rune::{col, row, El, Tx};
use rune_kit::{Button, ButtonVariant, Kit};

pub(super) fn panel(
    k: &Kit,
    key: &str,
    label: &str,
    width: f32,
    cancel: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    col()
        .key(key)
        .role("dialog")
        .label(label)
        .modal_tx(false, cancel)
        .w_full()
        .max_w(width)
        .fit_height()
        .fill(k.c.bg_base)
}

pub(super) fn action_row(cancel: El, save: El) -> El {
    row()
        .w_full()
        .justify_end()
        .gap(8.0)
        .child(cancel)
        .child(save)
}

pub(super) fn actions(
    k: &Kit,
    enabled: bool,
    save_key: &str,
    save: impl Fn(&mut AppState, &mut Tx) + Copy + 'static,
    cancel_key: &str,
    cancel: impl Fn(&mut AppState, &mut Tx) + Copy + 'static,
) -> (El, El) {
    let submit = Button::new(t("common.save"))
        .disabled(!enabled)
        .on_press(save)
        .build_keyed(k, save_key);
    let submit = if enabled {
        focused_enter(submit, save_key.into(), save)
    } else {
        submit
    };
    let dismiss = button::regular(t("common.cancel"), ButtonVariant::Ghost);
    (button::activated(dismiss, k, cancel_key, cancel), submit)
}
