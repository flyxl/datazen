//! Loading and retry surfaces for a saved connection's live open request.
//!
//! React uses the full content lane for a connecting status and splits a
//! failed-open action pane from the saved Connections home.

use crate::ui::button;
use crate::ui::layout;
use crate::ui::typography::KitText;
use rune::{col, text, El, Tx};
use rune_kit::ButtonVariant;

use crate::{
    i18n::t,
    state_def::AppState,
    ui::{
        dialog::on_activate,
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
                kit.muted_text(label, kit.ty.text_small)
                    .key("connection-open-label"),
            ),
    )
}

pub(super) fn compose_home(state: &AppState, dark: bool, body: El) -> El {
    if !matches!(state.active, crate::types::Section::Connections) {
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
    let home_lane = layout::pane("connection-open-home-lane").child(body);
    layout::pane("connection-open-composition")
        .child(open_status.min_h(0.0).grow(1.0))
        .child(home_lane)
}

pub(super) fn shows_connecting_open(state: &AppState) -> bool {
    matches!(state.active, crate::types::Section::Connections) && state.connect_loading.is_some()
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
    let actions = layout::control_group("connection-open-error-actions", 8.0)
        .flex_wrap()
        .child(on_activate(
            button::large(t("common.retry"), ButtonVariant::Submit)
                .build(&button_kit)
                .w(59.0)
                .h(32.0)
                .key("connection-open-retry"),
            "connection-open-retry".to_owned(),
            retry,
        ))
        .child(on_activate(
            button::large(t("common.close"), ButtonVariant::Neutral)
                .build(&button_kit)
                .w(59.0)
                .h(32.0)
                .key("connection-open-close"),
            "connection-open-close".to_owned(),
            close,
        ));

    Some(
        layout::full_column("connection-open-error")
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
                    .font(crate::ui::typography::BODY)
                    .color(palette::danger_text(dark)),
            )
            .child(actions),
    )
}
