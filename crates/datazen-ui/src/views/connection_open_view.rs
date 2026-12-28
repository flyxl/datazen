//! Loading and retry surfaces for a saved connection's live open request.
//!
//! React uses the full content lane for a connecting status and splits a
//! failed-open action pane from the saved Connections home.

use rune::{col, row, text, El, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::{
    i18n::t,
    state_def::AppState,
    ui::{
        dialog::focused_enter,
        palette,
        spinner::{Spinner, SpinnerSize, SpinnerTone, SpinnerVariant},
    },
};

pub(super) fn connecting(state: &AppState, dark: bool) -> Option<El> {
    state.connect_loading?;
    let kit = crate::ui::kit::kit(dark);
    let label = t("conn.connecting").to_owned();
    Some(
        col()
            .key("connection-open-pending")
            .role("status")
            .label(label.clone())
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .items_center()
            .justify_center()
            .gap(16.0)
            .child(
                Spinner::new("connection-open-spinner")
                    .size(SpinnerSize::Xxl)
                    .tone(SpinnerTone::Accent)
                    .variant(SpinnerVariant::Ring)
                    .build(dark),
            )
            .child(
                text(label)
                    .key("connection-open-label")
                    .font(kit.ty.text_small)
                    .color(kit.c.text_muted),
            ),
    )
}

pub(super) fn compose_home(state: &AppState, dark: bool, body: El) -> El {
    if !matches!(
        state.active,
        crate::types::Section::Connections | crate::types::Section::Home
    ) {
        return body;
    }

    if state.connect_loading.is_some() {
        return connecting(state, dark).unwrap_or(body);
    }
    let open_status = failed_panel(state, dark);
    let Some(open_status) = open_status else {
        return body;
    };

    // React uses the full content lane while connecting, then keeps the saved
    // home visible beside its retry action after a failed open.
    let home_lane = col()
        .key("connection-open-home-lane")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(body);
    col()
        .key("connection-open-composition")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(open_status.min_h(0.0).grow(1.0))
        .child(home_lane)
}

pub(super) fn shows_connecting_open(state: &AppState) -> bool {
    matches!(
        state.active,
        crate::types::Section::Connections | crate::types::Section::Home
    ) && state.connect_loading.is_some()
}

fn failed_panel(state: &AppState, dark: bool) -> Option<El> {
    state.failed_connection_open.as_ref()?;
    let message = t("conn.failed");
    let mut button_kit = crate::ui::kit::kit(dark).clone();
    button_kit.c.bg_icon_button_contrast = button_kit.c.bg_accent;
    button_kit.c.submit_highlight = rune::Color::TRANSPARENT;
    button_kit.elevation.button_contrast.clear();
    let retry = |state: &mut AppState, _: &mut Tx| {
        if let Some((id, _)) = state.failed_connection_open.clone() {
            state.open_connection(&id);
        }
    };
    let close = |state: &mut AppState, _: &mut Tx| {
        state.failed_connection_open = None;
        state.desktop_error = None;
    };
    let actions = row()
        .key("connection-open-error-actions")
        .center_y()
        .gap(8.0)
        .flex_wrap()
        .child(focused_enter(
            Button::new(t("common.retry"))
                .variant(ButtonVariant::Submit)
                .control_size(ControlSize::Large)
                .build(&button_kit)
                .w(59.0)
                .h(32.0)
                .key("connection-open-retry")
                .on_press_tx(retry),
            "connection-open-retry".to_owned(),
            retry,
        ))
        .child(focused_enter(
            Button::new(t("common.close"))
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Large)
                .build(&button_kit)
                .w(59.0)
                .h(32.0)
                .key("connection-open-close")
                .on_press_tx(close),
            "connection-open-close".to_owned(),
            close,
        ));

    Some(
        col()
            .key("connection-open-error")
            .w_full()
            .min_h(0.0)
            .items_center()
            .justify_center()
            .gap(16.0)
            .child(
                text(message)
                    .key("connection-open-error-message")
                    .role("alert")
                    .selectable(true)
                    .max_w(640.0)
                    .wrap()
                    .font(TextStyle::new(14.0, 400.0).lh(20.0))
                    .color(palette::danger_text(dark)),
            )
            .child(actions),
    )
}
