//! Confirmation for a saved tunnel and its reviewed connection references.
use datazen_ui_api::{NativeTunnelDeleteError as Error, NativeTunnelDeleteReview};
use rune::Tx;

use super::*;
use crate::ui::{dialog::focused_enter, kit::solid_danger};

pub(super) struct Request {
    name: String,
    review: Option<NativeTunnelDeleteReview>,
    error: Option<Error>,
}

pub(super) fn open(state: &mut AppState, ticket: &str) {
    let info = &state.native_tunnels;
    if !is_current(state) || !info.loaded || info.modal_open() {
        return;
    }
    let Some(row) = info
        .rows
        .iter()
        .find(|row| row.ticket.as_deref() == Some(ticket))
    else {
        return;
    };
    let Some(epoch) = info.epoch.checked_add(1) else {
        return;
    };
    let name = row.summary.name.clone();
    let request = match state.desktop.review_native_tunnel_delete(ticket) {
        Ok(review) => Request {
            name,
            review: Some(review),
            error: None,
        },
        Err(error) => Request {
            name,
            review: None,
            error: Some(error),
        },
    };
    state.native_tunnels.epoch = epoch;
    state.native_tunnels.deletion = Some(request);
}

fn owns(state: &AppState, epoch: u64) -> bool {
    is_current(state)
        && state.native_tunnels.epoch == epoch
        && state.native_tunnels.deletion.is_some()
}

fn cancel(state: &mut AppState, epoch: u64) {
    if owns(state, epoch) {
        state.native_tunnels.deletion = None;
        state.refresh_native_tunnels();
    }
}

fn confirm(state: &mut AppState, epoch: u64, tx: &mut Tx) {
    if !owns(state, epoch) {
        return;
    }
    let Some(request) = state.native_tunnels.deletion.as_mut() else {
        return;
    };
    let Some(review) = request.review.as_ref() else {
        return;
    };
    let create = match review.tunnel.kind {
        SavedTunnelKind::Ssh => "tunnel-ssh-create",
        SavedTunnelKind::HttpProxy => "tunnel-create",
        SavedTunnelKind::WebSocket => "tunnel-websocket-create",
    };
    match state.desktop.delete_native_tunnel(review) {
        Ok(()) => {
            state.native_tunnels.deletion = None;
            state.refresh_native_tunnels();
            state.sync_desktop_connections();
            tx.focus(create, tx.focus_visible());
        }
        Err(error) => {
            request.error = Some(error);
            if matches!(error, Error::Changed | Error::DeleteFailed) {
                // A second attempt requires a fresh review of the disk state.
                request.review = None;
            }
            if error == Error::DeleteFailed {
                state.sync_desktop_connections();
            }
        }
    }
}

fn error_label(error: Error) -> &'static str {
    match error {
        Error::Unavailable => "settings.nativeTunnels.deleteUnavailable",
        Error::Changed => "settings.nativeTunnels.deleteChanged",
        Error::UnbindFailed => "settings.tunnels.delete.unbindFailed",
        Error::DeleteFailed => "settings.tunnels.delete.deleteFailed",
    }
}

pub(super) fn dialog(state: &AppState, k: &Kit, layer: &mut Vec<El>) {
    let Some(request) = &state.native_tunnels.deletion else {
        return;
    };
    let epoch = state.native_tunnels.epoch;
    let mut body = col().key("tunnel-delete-body").w_full().gap(8.0).min_w(0.0);
    if let Some(review) = &request.review {
        if review.connection_names.is_empty() {
            body = body.child(
                text(t("settings.tunnels.delete.noReferences"))
                    .key("tunnel-delete-no-references")
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_muted)
                    .wrap(),
            );
        } else {
            body = body.child(
                text(t("settings.tunnels.delete.affected"))
                    .key("tunnel-delete-affected-label")
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_muted)
                    .wrap(),
            );
            for (index, name) in review.connection_names.iter().enumerate() {
                body = body.child(
                    row()
                        .w_full()
                        .px(12.0)
                        .py(8.0)
                        .radius(6.0)
                        .border(1.0, k.c.border_base)
                        .fill(k.c.surface_base)
                        .child(
                            text(name.clone())
                                .key(format!("tunnel-delete-affected-{index}"))
                                .color(k.c.text_base)
                                .wrap(),
                        ),
                );
            }
        }
        body = body.child(
            text(t("settings.tunnels.delete.unbindHint"))
                .key("tunnel-delete-unbind-hint")
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted)
                .wrap(),
        );
    }
    if let Some(error) = request.error {
        body = body.child(
            text(t(error_label(error)))
                .key("tunnel-delete-error")
                .role("status")
                .color(k.c.danger.fg)
                .wrap(),
        );
    }
    let cancel_key = "tunnel-delete-cancel";
    let confirm_key = "tunnel-delete-confirm";
    let cancel_button = focused_enter(
        Button::new(t("common.cancel"))
            .variant(ButtonVariant::Outline)
            .control_size(ControlSize::Large)
            .on_press(move |s| cancel(s, epoch))
            .build(k)
            .h(36.0)
            .key(cancel_key),
        cancel_key.into(),
        move |s, _| cancel(s, epoch),
    );
    let confirm_button = focused_enter(
        Button::new(t("settings.tunnels.delete.confirm"))
            .variant(ButtonVariant::Danger)
            .control_size(ControlSize::Large)
            .disabled(request.review.is_none())
            .on_press_tx(move |s, tx| confirm(s, epoch, tx))
            .build(&solid_danger(k))
            .h(36.0)
            .key(confirm_key),
        confirm_key.into(),
        move |s, tx| confirm(s, epoch, tx),
    );
    Dialog::new("tunnel-delete-dialog", t("settings.tunnels.delete.title"))
        .open(true)
        .open_epoch(epoch)
        .width(576.0)
        .fit()
        .body_max_height(340.0)
        .description(t("settings.tunnels.delete.description").replace("{name}", &request.name))
        .on_close(move |s| cancel(s, epoch))
        .child(body)
        .footer(cancel_button)
        .footer(confirm_button)
        .build(k, layer);
}
