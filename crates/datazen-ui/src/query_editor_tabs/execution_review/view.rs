use crate::ui::button::{self, KeyedButton};
use crate::ui::typography::styled_text;
use std::rc::Rc;

use rune::{icon, row, El, Tx};
use rune_kit::ButtonVariant;

use super::{
    SafeNotice, CANCEL, CONFIRM, COPY, DIALOG, SAFE_NOTICE, SAFE_NOTICE_COPY, SAFE_NOTICE_OK,
};
use crate::{
    i18n::t,
    ui::{
        confirm_dialog::{ConfirmDialog, ConfirmKind},
        dialog::Dialog,
        kit::kit,
    },
    AppState,
};

pub(crate) fn mount(s: &AppState, dark: bool, layer: &mut Vec<El>) {
    let review = &s.query_editor_tabs.execution_review;
    if let Some((token, notice)) = review
        .safe_notice
        .current()
        .filter(|(_, notice)| notice.lease.owns(s))
    {
        mount_safe_notice(token, notice, review.epoch, dark, layer);
        return;
    }
    let Some((token, pending)) = review.pending.current() else {
        return;
    };
    if !pending.lease.owns(s) {
        return;
    }
    let confirm_action = Rc::clone(token);
    let cancel_action = Rc::clone(token);
    let copy_action = Rc::clone(token);
    let findings = pending
        .display
        .findings
        .iter()
        .map(|key| t(key))
        .collect::<Vec<_>>()
        .join("\n");
    let mut dialog = ConfirmDialog::new(
        DIALOG,
        t("query.editor.executionConfirm.highRiskTitle"),
        t("query.editor.executionConfirm.highRiskMessage"),
    )
    .kind(ConfirmKind::Warning)
    .code_preview(&pending.sql)
    .confirm_label(t("query.editor.executionConfirm.confirmExecute"))
    .cancel_label(t("common.cancel"))
    .copied(pending.copied_until.is_some())
    .desktop_layout()
    .open_epoch(review.epoch)
    .body_max_height(264.0)
    .footer_keys(CANCEL, CONFIRM)
    .preview_copy_key(COPY)
    .preview_text_key("query-dangerous-review-sql")
    .on_confirm_tx(move |state: &mut AppState, tx| {
        state.finish_query_review(tx, &confirm_action, true)
    })
    .on_cancel_tx(move |state: &mut AppState, tx| {
        state.finish_query_review(tx, &cancel_action, false)
    })
    .on_preview_copy_tx(move |state: &mut AppState, tx| state.copy_query_review(tx, &copy_action));
    if pending.display.high_risk {
        dialog = dialog.badge(t("query.editor.executionConfirm.badgeHighRisk"));
    }
    if !findings.is_empty() {
        dialog = dialog.description(&findings);
    }
    dialog.build(dark, layer);
}

fn mount_safe_notice(
    token: &Rc<()>,
    notice: &SafeNotice,
    epoch: u64,
    dark: bool,
    layer: &mut Vec<El>,
) {
    let colors = kit(dark);
    let close_token = Rc::clone(token);
    let close =
        move |state: &mut AppState, tx: &mut Tx| state.dismiss_safe_notice(tx, &close_token);
    let copy_token = Rc::clone(token);
    let copy = move |state: &mut AppState, tx: &mut Tx| state.copy_safe_notice(tx, &copy_token);
    let copy_button = button::regular(
        t(if notice.copied_until.is_some() {
            "common.copied"
        } else {
            "common.copy"
        }),
        ButtonVariant::Ghost,
    )
    .build_keyed(colors, SAFE_NOTICE_COPY)
    .on_press_tx(copy.clone());
    let ok = button::regular(t("common.ok"), ButtonVariant::Contrast)
        .build_keyed(colors, SAFE_NOTICE_OK)
        .on_press_tx(close.clone());
    Dialog::new(SAFE_NOTICE, t("common.error"))
        .open(true)
        .open_epoch(epoch)
        .width(384.0)
        .fit()
        .body_max_height(240.0)
        .child(
            row()
                .w_full()
                .min_w(0.0)
                .gap(12.0)
                .child(
                    icon(&crate::icons::ICON_CIRCLE_ALERT, 20.0)
                        .color(colors.c.danger.fg)
                        .a11y_hidden(),
                )
                .child(
                    styled_text(
                        t(notice.text_key()),
                        colors.ty.text_small,
                        colors.c.text_base,
                    )
                    .key("query-safe-mode-result-message-text")
                    .min_w(0.0)
                    .grow(1.0)
                    .wrap_anywhere(),
                ),
        )
        .footer(
            row()
                .w_full()
                .justify_between()
                .gap(8.0)
                .child(crate::ui::dialog::focused_enter(
                    copy_button,
                    SAFE_NOTICE_COPY.to_owned(),
                    copy,
                ))
                .child(crate::ui::dialog::focused_enter(
                    ok,
                    SAFE_NOTICE_OK.to_owned(),
                    close.clone(),
                )),
        )
        .on_close_tx_with_focused_enter(close)
        .build(colors, layer);
}
