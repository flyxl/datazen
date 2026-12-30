use crate::ui::button::{self, KeyedButton};
use crate::ui::layout::Flexible;
use crate::ui::typography::styled_text;
use datazen_ui_api::native_migration_profiles::TransferWriteMode;
use rune::{col, row, El, Tx};
use rune_kit::Kit;

use crate::{
    i18n::t,
    native_transfer_state::MigrationStep,
    state_def::AppState,
    ui::{copyable::CopyableError, dialog::Dialog, kit::kit, theme::colors},
};

use super::wizard_chrome::nav_button;

fn dialog_kit(dark: bool) -> Kit {
    let c = colors(dark);
    let mut k = kit(dark).clone();
    k.c.bg_base = c.surface_alt;
    k.ty.ui_medium = crate::ui::typography::BODY_SEMIBOLD;
    k.ty.text_xsmall = crate::ui::typography::BODY;
    k
}

pub(super) fn confirm<'a>(
    state: &AppState,
    dark: bool,
    layer: &mut Vec<El>,
    pairs: impl Iterator<Item = (&'a str, &'a str)>,
    execute: fn(&mut AppState, &mut Tx),
) {
    if !state.native_transfer.confirm_open {
        return;
    }
    let intro = match state.native_transfer.profiles.transfer_options.write_mode {
        TransferWriteMode::Insert => return,
        TransferWriteMode::TruncateInsert => t("transfer.executeConfirm.introTruncate"),
        TransferWriteMode::DropCreateInsert => t("transfer.executeConfirm.introDrop"),
    };
    let c = colors(dark);
    let font = crate::ui::typography::BODY;
    let body =
        crate::ui::layout::flexible_stack("data-transfer-execute-confirm", 12.0)
            .child(styled_text(intro, font, c.fg_secondary).wrap())
            .child(col().fit_width().gap(4.0).role("list").children(pairs.map(
                |(source, target)| {
                    row()
                        .key(format!("data-transfer-execute-confirm-table-{target}"))
                        .role("listitem")
                        .fit_width()
                        .gap(8.0)
                        .child(styled_text("•", font, c.fg_muted))
                        .child(
                            styled_text(format!("{source} → {target}"), font, c.fg_muted)
                                .flex_width()
                                .wrap_anywhere(),
                        )
                },
            )));
    let confirm = move |state: &mut AppState, tx: &mut Tx| {
        state.native_transfer.confirm_open = false;
        execute(state, tx);
    };
    let close = |state: &mut AppState, tx: &mut Tx| {
        state.native_transfer.confirm_open = false;
        tx.return_focus("data-transfer-execute", true);
    };
    Dialog::new(
        "data-transfer-execute-confirm-dialog",
        t("transfer.executeConfirm.title"),
    )
    .open(true)
    .fit()
    .footer_height(61.0)
    .body_max_height(280.0)
    .body_scrollbar::<AppState>("data-transfer-execute-confirm")
    .child(body)
    .footer(nav_button(
        "data-transfer-execute-confirm-cancel",
        t("common.cancel"),
        None,
        false,
        dark,
        Some(close),
    ))
    .footer(crate::ui::dialog::focused_enter(
        button::extra_large(t("transfer.execute"), rune_kit::ButtonVariant::Neutral)
            .on_press_tx(confirm)
            .build_keyed(
                &super::wizard_chrome::primary_kit(dark),
                "data-transfer-execute-confirm-proceed",
            )
            .h(36.0),
        "data-transfer-execute-confirm-proceed".into(),
        confirm,
    ))
    .on_close_tx_with_focused_enter(close)
    .build(&dialog_kit(dark), layer);
}

pub(super) fn operation_error(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let draft = &state.native_transfer;
    if !state.native_transfer_error_scope() {
        return;
    }
    let (open, message, review_ready) = if draft.sql_file.active {
        let form = &draft.sql_file;
        (
            form.operation_error_open,
            form.error.as_deref(),
            form.review.is_some(),
        )
    } else {
        let form = &draft.database_transfer;
        (
            form.operation_error_open,
            form.error.as_deref(),
            form.review.is_some(),
        )
    };
    let Some(message) = message.filter(|_| open) else {
        return;
    };
    let return_to = match draft.step {
        MigrationStep::Preview if review_ready => "data-transfer-execute",
        MigrationStep::Preview => "data-transfer-preview-retry",
        MigrationStep::Result => "data-transfer-next",
        _ => return,
    };
    let close = move |state: &mut AppState, tx: &mut Tx| {
        let draft = &mut state.native_transfer;
        draft.operation_error_copy_until = None;
        if draft.sql_file.active {
            draft.sql_file.operation_error_open = false;
        } else {
            draft.database_transfer.operation_error_open = false;
        }
        tx.return_focus(return_to, true);
    };
    let k = dialog_kit(dark);
    Dialog::new("data-transfer-error-dialog", t("transfer.error"))
        .open(true)
        .fit()
        .body_max_height(280.0)
        .body_scrollbar::<AppState>("data-transfer-error")
        .child(
            CopyableError::new("data-transfer-error", message)
                .copy_button(true)
                .copied(draft.operation_error_copy_until.is_some())
                .on_copy_tx(|state: &mut AppState, tx: &mut Tx| {
                    state.native_transfer.operation_error_copy_until = Some(tx.clock() + 1.5);
                })
                .build::<AppState>(&k),
        )
        .footer(crate::ui::dialog::focused_enter(
            button::extra_large(t("common.ok"), rune_kit::ButtonVariant::Neutral)
                .on_press_tx(close)
                .build_keyed(
                    &super::wizard_chrome::primary_kit(dark),
                    "data-transfer-error-ok",
                )
                .h(36.0),
            "data-transfer-error-ok".into(),
            close,
        ))
        .on_close_tx_with_focused_enter(close)
        .build(&k, layer);
}
