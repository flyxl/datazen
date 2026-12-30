//! Panel geometry and keyboard activation shared by the three report editors.
use crate::ui::button::KeyedButton;
use crate::{
    i18n::t,
    state_def::AppState,
    ui::{button, dialog::focused_enter},
};
use rune::{col, el, row, Color, El, Tx};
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
        .h_full()
        .min_h(0.0)
        .fill(k.c.bg_base)
}

pub(super) fn overlay(k: &Kit, key: Option<&str>, pane: El) -> El {
    let mut drawer = row();
    if let Some(key) = key {
        drawer = drawer.key(key);
    }
    drawer
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .justify_end()
        .child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .a11y_hidden()
                .fill(Color::BLACK.alpha(0.4)),
        )
        .child(k.elevate(pane, &k.elevation.overlay))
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
        .on_press_tx(save)
        .build_keyed(k, save_key);
    let submit = if enabled {
        focused_enter(submit, save_key.into(), save)
    } else {
        submit
    };
    let dismiss = button::regular(t("common.cancel"), ButtonVariant::Ghost)
        .on_press_tx(cancel)
        .build_keyed(k, cancel_key);
    (focused_enter(dismiss, cancel_key.into(), cancel), submit)
}
