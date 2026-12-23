//! The connection-scoped Clear trigger and explicit reviewed confirmation.
use crate::{
    i18n::t,
    icons::ICON_TRASH,
    query_history_clear_state::{Notice, ACCEPT, CANCEL, TRIGGER},
    state_def::AppState,
    ui::{
        dialog::{focused_enter, Dialog},
        kit::kit,
    },
    views::query::query_sidebar_section::icon_button,
};
use datazen_ui_api::toolbar_query_history_clear::ToolbarHistoryClearRequestedScope as Scope;
use rune::{text, El, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize};
use std::rc::Rc;

pub(super) fn header_controls(state: &AppState, dark: bool) -> Option<El> {
    let can_review = state.can_review_toolbar_history_clear();
    let running = state.toolbar_history_clear_running();
    let notice = state.toolbar_history_clear_notice();
    let awaiting_review = state.toolbar_history_clear_awaiting_review();
    if !can_review && !running && notice.is_none() && awaiting_review.is_none() {
        return None;
    }
    let k = kit(dark);
    let label = if running {
        t("query.historyLoading")
    } else {
        t("query.clearHistory")
    };
    let press = Rc::new(|s: &mut AppState| s.review_toolbar_history_clear());
    let mut button = icon_button::<AppState>(TRIGGER, label, &ICON_TRASH, Some(press), dark)
        .disabled(!can_review);
    if can_review {
        button = focused_enter(button, TRIGGER.into(), |s: &mut AppState, _tx| {
            s.review_toolbar_history_clear();
        });
    }
    let mut row = rune::row()
        .key("toolbar-history-clear-controls")
        .shrink()
        .gap(4.0)
        .center_y()
        .child(button);
    if let Some(epoch) = awaiting_review {
        let key = "toolbar-history-clear-cancel-review";
        let cancel =
            move |s: &mut AppState, _: &mut Tx| s.dismiss_toolbar_history_clear(epoch, true);
        let btn = Button::new(t("common.cancel"))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .build(k)
            .key(key)
            .on_press_tx(cancel);
        row = row.child(focused_enter(btn, key.into(), cancel));
    }
    Some(row)
}

pub(super) fn feedback(state: &AppState, dark: bool) -> Option<El> {
    let notice = state.toolbar_history_clear_notice()?;
    let k = kit(dark);
    let message = match notice {
        Notice::Nothing => t("query.toolbarHistoryClearNothing").to_owned(),
        Notice::Changed => t("query.toolbarHistoryClearChanged").to_owned(),
        Notice::Unavailable => t("query.toolbarHistoryClearUnavailable").to_owned(),
        Notice::Done(count) => {
            t("query.toolbarHistoryClearDone").replace("{count}", &count.to_string())
        }
    };
    let controls = rune::col()
        .key("toolbar-history-clear-feedback")
        .w_full()
        .min_w(0.0)
        .child(
            rune::col().w_full().min_w(0.0).px(8.0).child(
                text(message)
                    .key("toolbar-history-clear-notice")
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_muted)
                    .w_full()
                    .min_w(0.0)
                    .wrap(),
            ),
        );
    Some(controls)
}

pub(super) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some((epoch, scope, count)) = state.toolbar_history_clear_dialog() else {
        return;
    };
    let k = kit(dark);
    let count = count.to_string();
    let message = match scope {
        Scope::CurrentExactDb { database } => t("query.toolbarHistoryClearConfirmCurrent")
            .replace("{count}", &count)
            .replace("{database}", database),
        Scope::AllForConnection => {
            t("query.toolbarHistoryClearConfirmConnection").replace("{count}", &count)
        }
    };
    let cancel = move |s: &mut AppState, _: &mut Tx| s.dismiss_toolbar_history_clear(epoch, true);
    let confirm = move |s: &mut AppState, _: &mut Tx| s.confirm_toolbar_history_clear(epoch);
    let cancel_btn = Button::new(t("common.cancel"))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .build(k)
        .key(CANCEL);
    let accept_btn = Button::new(t("query.historyConfirm"))
        .variant(ButtonVariant::Danger)
        .control_size(ControlSize::Large)
        .build(k)
        .key(ACCEPT);
    Dialog::new("toolbar-history-clear-dialog", t("query.historyClearTitle"))
        .open(true)
        .open_epoch(epoch)
        .width(496.0)
        .fit()
        .body_max_height(180.0)
        .child(
            text(message)
                .key("toolbar-history-clear-message")
                .font(k.ty.text_small)
                .color(k.c.text_muted)
                .w_full()
                .wrap(),
        )
        .footer(focused_enter(
            cancel_btn.on_press_tx(cancel),
            CANCEL.into(),
            cancel,
        ))
        // Enter may activate the explicitly focused Danger button, never the
        // dialog/editor fallback. The initial focus is explicitly Cancel.
        .footer(focused_enter(
            accept_btn.on_press_tx(confirm),
            ACCEPT.into(),
            confirm,
        ))
        .on_close_tx_with_focused_enter(cancel)
        .build(k, layer);
}
