//! Read-only acknowledgement of an error from the live Transfer worker.
use crate::{
    i18n::t,
    state_def::AppState,
    ui::{copyable::CopyableError, dialog::Dialog, kit::kit},
};
use rune::{col, El};
use rune_kit::{Button, ButtonVariant, ControlSize};

fn current(state: &AppState, epoch: u32) -> Option<&str> {
    if state.native_transfer_error_scope()
        && state.native_transfer.worker_error_epoch == Some(epoch)
    {
        state.native_transfer.error.as_deref()
    } else {
        None
    }
}
fn dismiss(state: &mut AppState, epoch: u32) {
    if current(state, epoch).is_some() {
        state.retire_native_transfer_worker_error();
        state.native_transfer.error = None;
    }
}

pub(super) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) -> bool {
    let Some(epoch) = state.native_transfer.worker_error_epoch else {
        return false;
    };
    let Some(message) = current(state, epoch) else {
        return false;
    };
    let k = kit(dark);
    Dialog::new("native-transfer-error-dialog", t("transfer.error"))
        .open(true)
        .open_epoch(u64::from(epoch))
        .fit()
        .body_max_height(360.0)
        .child(
            col()
                .key("native-transfer-error")
                .child(CopyableError::new("data-transfer-error", message).build::<AppState>(k)),
        )
        .footer(
            Button::new(t("common.copy"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .build(k)
                .key("native-transfer-error-copy")
                .focus_highlight(k.c.hover)
                .on_press_tx(move |s: &mut AppState, tx| {
                    if let Some(message) = current(s, epoch) {
                        tx.copy(message);
                    }
                }),
        )
        .footer(
            Button::new(t("common.ok"))
                .variant(ButtonVariant::Submit)
                .control_size(ControlSize::Small)
                .build(k)
                .key("native-transfer-error-ok")
                .focus_highlight(k.c.hover)
                .on_press(move |s: &mut AppState| dismiss(s, epoch)),
        )
        .on_close(move |s: &mut AppState| dismiss(s, epoch))
        .build(k, layer);
    true
}
