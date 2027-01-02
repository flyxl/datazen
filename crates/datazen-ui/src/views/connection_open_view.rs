//! Loading and retry surfaces for a saved connection's live open request.
//!
//! React uses the full content lane for a connecting status and splits a
//! failed-open action pane from the saved Connections home.

use crate::ui::prelude::*;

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
            .flex_height()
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
        .child(open_status.flex_height())
        .child(home_lane)
}

pub(super) fn shows_connecting_open(state: &AppState) -> bool {
    matches!(state.active, crate::types::Section::Connections) && state.connect_loading.is_some()
}

/// A pending open that will REPLACE the workspace's session: the content
/// panes swap to the connecting spinner (React's per-tab connecting state).
/// A refresh of the live session keeps its content, like React's reload.
pub(super) fn workspace_switch_connecting(state: &AppState) -> bool {
    matches!(state.active, crate::types::Section::Workspace)
        && state.connect_loading.is_some()
        && state.connecting_connection_id.as_deref() != state.desktop_connection.as_deref()
}

/// The spinner pane the workspace's content column swaps to while a session
/// switch is in flight; `None` keeps the current panes.
pub(super) fn workspace_connecting_pane(state: &AppState, dark: bool) -> Option<El> {
    workspace_switch_connecting(state)
        .then(|| connecting(state, dark))
        .flatten()
}

/// The workspace's failed-open notice: the live session keeps its content,
/// so the failure sentence rides a dismissible row with the same retry and
/// close actions the Connections home's full-lane panel offers.
pub(super) fn failed_notice(state: &AppState, dark: bool) -> Option<El> {
    if !matches!(state.active, crate::types::Section::Workspace) {
        return None;
    }
    let sentence = state
        .failed_connection_open
        .as_ref()
        .map(|(_, sentence)| sentence.clone())?;
    let retry = |state: &mut AppState, _: &mut Tx| {
        if let Some((id, _)) = state.failed_connection_open.clone() {
            state.open_connection(&id);
        }
    };
    let close = |state: &mut AppState, _: &mut Tx| {
        state.failed_connection_open = None;
        state.desktop_error = None;
    };
    let button_kit = crate::ui::kit::kit(dark);
    Some(
        layout::full_row("connection-open-notice")
            .role("alert")
            .min_h(30.0)
            .px(12.0)
            .py(6.0)
            .gap(8.0)
            .center_y()
            .radius(8.0)
            .fill(palette::warning_banner_fill(dark))
            .child(
                text(sentence)
                    .key("connection-open-notice-message")
                    .color(palette::danger_text(dark))
                    .flex_width()
                    .wrap(),
            )
            .child(on_activate(
                button::large(t("common.retry"), ButtonVariant::Neutral)
                    .build(&button_kit)
                    .h(26.0)
                    .key("connection-open-notice-retry"),
                "connection-open-notice-retry".to_owned(),
                retry,
            ))
            .child(on_activate(
                button::large(t("common.close"), ButtonVariant::Neutral)
                    .build(&button_kit)
                    .h(26.0)
                    .key("connection-open-notice-close"),
                "connection-open-notice-close".to_owned(),
                close,
            )),
    )
}

fn failed_panel(state: &AppState, dark: bool) -> Option<El> {
    let (_, sentence) = state.failed_connection_open.as_ref()?;
    let message = t("conn.failed");
    // The host replaces tunneled open errors with these fixed sentences. Never
    // render the adapter's raw failure, which may include paths or credentials.
    let detail = match sentence.as_str() {
        "The SSH tunnel could not be opened." => Some(t("conn.sshTunnelOpenFailed")),
        "The database connection through the tunnel failed." => Some(t("conn.tunnelConnectFailed")),
        "The database catalog could not be loaded through the tunnel." => {
            Some(t("conn.tunnelCatalogFailed"))
        }
        _ => None,
    };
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
            .children(detail.map(|detail| {
                text(detail)
                    .key("connection-open-error-detail")
                    .selectable(true)
                    .max_w(640.0)
                    .wrap()
                    .font(crate::ui::typography::BODY)
                    .color(palette::danger_text(dark))
            }))
            .child(actions),
    )
}
