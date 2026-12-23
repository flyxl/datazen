use datazen_ui_api::native_data_sync_explain::Error;
use rune::{row, text, El};
use rune_kit::ButtonVariant;

use crate::{
    i18n::t,
    state_def::AppState,
    ui::spinner::{Spinner, SpinnerSize},
};

use super::{dialogs, nav_button};

const OPENER: &str = "data-sync-explain-diff";

pub(super) fn button(state: &AppState, dark: bool) -> El {
    nav_button(
        OPENER,
        t("sync.explainDiff"),
        None,
        false,
        dark,
        (state.sync_explanation_comparison().is_some()
            && !state.native_transfer.sync_explanation.pending())
        .then_some(|state: &mut AppState, _: &mut rune::Tx| {
            open(state);
        }),
    )
}

pub(super) fn open(state: &mut AppState) {
    state.begin_data_sync_explanation(OPENER);
}

pub(super) fn mount_explanation(state: &AppState, dark: bool, height: f32, layer: &mut Vec<El>) {
    let explanation = &state.native_transfer.sync_explanation;
    if explanation.opener.is_none() {
        return;
    }
    let dismiss = AppState::close_data_sync_explanation;
    let k = dialogs::dialog_kit(dark);
    let content_key = "data-sync-explain-content";
    let content = match explanation.result.as_ref() {
        Some(Err(error)) => {
            let message = t(match error {
                Error::NotConfigured => "sync.explainDiffNoAi",
                Error::Failed => "sync.explainDiffFailed",
            });
            dialogs::mount_error(message, explanation.epoch(), dark, height, layer, dismiss);
            return;
        }
        Some(Ok(result)) => dialogs::body_text(result, &k).key("data-sync-explain-result"),
        None => row()
            .key("data-sync-explain-loading")
            .gap(8.0)
            .center_y()
            .role("status")
            .child(
                Spinner::new("data-sync-explain-spinner")
                    .size(SpinnerSize::Lg)
                    .build(dark),
            )
            .child(
                text(t("sync.executing"))
                    .font(k.ty.text_small)
                    .color(k.c.text_faint),
            ),
    };
    dialogs::scrollable_dialog(
        "data-sync-explain-dialog",
        t("sync.explainDiffTitle"),
        content_key,
        height,
    )
    .open(true)
    .open_epoch(explanation.epoch())
    .child(rune::col().key(content_key).w_full().child(content))
    .footer(dialogs::action(
        "data-sync-explain-dismiss",
        t("common.close"),
        ButtonVariant::Submit,
        &k,
        dismiss,
    ))
    .on_close_tx_with_focused_enter(dismiss)
    .build(&k, layer);
}
