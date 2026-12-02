use rune::{text, El, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::{
    i18n::t,
    state_def::AppState,
    ui::{
        copyable::CopyableError,
        dialog::{focused_enter, Dialog},
        kit::kit,
        theme::colors,
    },
};

pub(in crate::views::native_transfer) fn mount_dialogs(
    state: &AppState,
    dark: bool,
    height: f32,
    layer: &mut Vec<El>,
) {
    if let Some(error) = &state.native_transfer.formal_sync.operation_error {
        let epoch = error.epoch;
        mount_error(
            &error.message,
            epoch,
            dark,
            height,
            layer,
            move |state, tx| {
                state.dismiss_formal_sync_error(epoch, tx);
            },
        );
    } else {
        super::explanation::mount_explanation(state, dark, height, layer);
    }
}

pub(super) fn mount_enable_delete(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    fn dismiss(state: &mut AppState, tx: &mut Tx) {
        state.native_transfer.formal_sync.enable_delete_open = false;
        tx.focus("data-sync-delete", true);
    }

    let palette = colors(dark);
    let k = dialog_kit(dark);
    let danger = action_kit(&k, palette.danger, palette.danger.alpha(0.9));
    dialog(
        "data-sync-enable-delete-dialog",
        t("sync.deleteConfirmTitle"),
    )
    .open(state.native_transfer.formal_sync.enable_delete_open)
    .child(body_text(t("sync.deleteConfirmBody"), &k).key("data-sync-enable-delete-body"))
    .footer(action(
        "data-sync-enable-delete-cancel",
        t("common.cancel"),
        ButtonVariant::GhostMuted,
        &k,
        dismiss,
    ))
    .footer(action(
        "data-sync-enable-delete-confirm",
        t("sync.enableDelete"),
        ButtonVariant::Submit,
        &danger,
        |state, tx| {
            if state.native_transfer.formal_sync.enable_delete_open {
                state.native_transfer.profiles.sync_options.delete = true;
                dismiss(state, tx);
            }
        },
    ))
    .on_close_tx_with_focused_enter(dismiss)
    .build(&k, layer);
}

pub(super) fn mount_execute_delete(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(review) = state.formal_sync_delete_review().map(str::to_owned) else {
        return;
    };
    let palette = colors(dark);
    let k = dialog_kit(dark);
    let run = action_kit(&k, palette.query_run, palette.query_run.alpha(0.9));
    let dismiss = AppState::dismiss_formal_sync_delete_review;
    dialog(
        "data-sync-execute-confirm-dialog",
        t("sync.executeDeleteTitle"),
    )
    .open(true)
    .child(body_text(t("sync.executeDeleteBody"), &k).key("data-sync-execute-confirm-body"))
    .footer(action(
        "data-sync-execute-confirm-cancel",
        t("common.cancel"),
        ButtonVariant::GhostMuted,
        &k,
        dismiss,
    ))
    .footer(action(
        "data-sync-confirm-execute",
        t("sync.execute"),
        ButtonVariant::Submit,
        &run,
        move |state, tx| {
            state.confirm_formal_sync_delete_review(&review, tx);
        },
    ))
    .on_close_tx_with_focused_enter(dismiss)
    .build(&k, layer);
}

pub(super) fn mount_error(
    message: &str,
    epoch: u64,
    dark: bool,
    height: f32,
    layer: &mut Vec<El>,
    dismiss: impl Fn(&mut AppState, &mut Tx) + Clone + 'static,
) {
    let k = dialog_kit(dark);
    let mut error_kit = k.clone();
    error_kit.ty.text_xsmall = k.ty.text_small;
    scrollable_dialog(
        "data-sync-error-dialog",
        t("common.hint"),
        "data-sync-error",
        height,
    )
    .open(true)
    .open_epoch(epoch)
    .child(CopyableError::new("data-sync-error", message).build::<AppState>(&error_kit))
    .footer(action(
        "data-sync-error-ok",
        t("common.ok"),
        ButtonVariant::Submit,
        &k,
        dismiss.clone(),
    ))
    .on_close_tx_with_focused_enter(dismiss)
    .build(&k, layer);
}

pub(super) fn scrollable_dialog(key: &str, title: &str, content_key: &str, height: f32) -> Dialog {
    // Keep the footer within the window when a long error or explanation needs scrolling.
    dialog(key, title)
        .body_max_height((height * 0.7).min(height - 150.0).max(40.0))
        .body_scrollbar::<AppState>(content_key)
}

fn dialog(key: &str, title: &str) -> Dialog {
    Dialog::new(key, title)
        .fit()
        .header_pad((21.0, 18.5))
        .body_pad((21.0, 16.0))
        .footer_pad((21.0, 12.0))
        .footer_height(61.0)
}

pub(super) fn dialog_kit(dark: bool) -> Kit {
    let mut k = kit(dark).clone();
    let palette = colors(dark);
    k.c.bg_base = palette.surface_alt;
    k.c.bg_icon_button_contrast = palette.accent;
    k.c.submit_highlight = rune::Color::TRANSPARENT;
    k.ty.ui_medium = TextStyle::new(14.0, 600.0).lh(20.0);
    k.ty.text_small = TextStyle::new(14.0, 400.0).lh(20.0);
    k
}

pub(super) fn body_text(message: impl Into<String>, k: &Kit) -> El {
    text(message.into())
        .w_full()
        .min_w(0.0)
        .font(k.ty.text_small)
        .color(k.c.text_muted)
        .wrap_anywhere()
}

fn action_kit(k: &Kit, fill: rune::Color, hover: rune::Color) -> Kit {
    let mut k = k.clone();
    k.c.bg_icon_button_contrast = fill;
    k.c.submit_hover = hover;
    k
}

pub(super) fn action(
    key: &'static str,
    caption: &'static str,
    variant: ButtonVariant,
    k: &Kit,
    on_press: impl Fn(&mut AppState, &mut Tx) + Clone + 'static,
) -> El {
    let button = Button::new(caption)
        .variant(variant)
        .control_size(ControlSize::ExtraLarge)
        .label_with(move |_, ink| {
            text(caption)
                .font(TextStyle::new(13.0, 600.0).lh(18.0))
                .color(ink)
        })
        .on_press_tx(on_press.clone())
        .build(k)
        .key(key)
        .h(36.0)
        .px(18.0)
        .radius(9.0);
    focused_enter(button, key.to_owned(), on_press)
}
