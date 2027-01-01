//! The connection-scoped Clear trigger and explicit reviewed confirmation.
use crate::ui::prelude::*;
use crate::{
    i18n::t,
    icons::ICON_TRASH,
    query_history_clear_state::{Notice, ACCEPT, CANCEL, TRIGGER},
    state_def::AppState,
    ui::{
        confirm_dialog::{ConfirmDialog, ConfirmKind, ConfirmRecipe},
        dialog::focused_enter,
        kit::kit,
    },
    views::query::query_sidebar_section::icon_button,
};
use datazen_ui_api::toolbar_query_history_clear::ToolbarHistoryClearRequestedScope as Scope;
use std::rc::Rc;

pub(super) fn header_controls(state: &AppState, dark: bool) -> Option<El> {
    let can_review = state.can_review_toolbar_history_clear();
    let running = state.toolbar_history_clear_running();
    let notice = state.toolbar_history_clear_notice();
    let awaiting_review = state.toolbar_history_clear_awaiting_review();
    // Like the React sidebar, an established empty connection does not show
    // a trash button. Do keep the existing target for a real in-flight clear
    // or its completion/cancel feedback; the header context menu is separate.
    if !running && notice.is_none() && awaiting_review.is_none()
        && super::query_history::confirmed_empty(state, state.uses_toolbar_history_search())
    {
        return None;
    }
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
        let btn = button::small(t("common.cancel"), ButtonVariant::Ghost)
            .build_keyed(k, key)
            .on_press(cancel);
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
    let controls = crate::ui::layout::flexible_column("toolbar-history-clear-feedback").child(
        rune::col().fit_width().px(8.0).child(
            typography::caption(k, message)
                .key("toolbar-history-clear-notice")
                .fit_width()
                .wrap(),
        ),
    );
    Some(controls)
}

pub(super) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    if let Some((epoch, point)) = state.toolbar_history_clear_header_menu() {
        use crate::ui::menu::{context_menu, Item};
        let _ = context_menu::<AppState>(
            "history-header-context-menu",
            rune::el().size(0.0, 0.0).a11y_hidden(),
            Some(point),
        )
        .min_width(180.0)
        .item(Item::new(t("query.clearHistory"))
            .on_select(move |s: &mut AppState| s.select_toolbar_history_clear_header_menu(epoch)))
        .on_close(move |s| s.dismiss_toolbar_history_clear_header_menu(epoch))
        .build(kit(dark), layer);
    }
    let Some((epoch, scope, count)) = state.toolbar_history_clear_dialog() else {
        return;
    };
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
    // The review recipe keeps this dialog's own geometry, message style and
    // Enter contract; the footer keys and message key stay as the audits
    // found them. Enter may activate the explicitly focused Danger button,
    // never the dialog/editor fallback; the initial focus is Cancel.
    ConfirmDialog::<AppState>::new(
        "toolbar-history-clear-dialog",
        t("query.historyClearTitle"),
        &message,
    )
    .recipe(ConfirmRecipe::Review)
    .open_epoch(epoch)
    .kind(ConfirmKind::Info)
    .message_style(kit(dark).ty.text_small)
    .message_key("toolbar-history-clear-message".to_owned())
    .footer_keys(CANCEL, ACCEPT)
    .confirm_label(t("query.historyConfirm"))
    .on_cancel_tx(cancel)
    .on_confirm_tx(confirm)
    .build(dark, layer);
}
