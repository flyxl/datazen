use crate::ui::typography::KitText;
use datazen_ui_api::native_data_sync_explain::Error;
use rune::El;
use rune_kit::ButtonVariant;

use crate::{
    i18n::t,
    state_def::AppState,
    ui::spinner::{Spinner, SpinnerSize},
};

use super::dialogs;

const OPENER: &str = "data-sync-explain-diff";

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
        None => crate::ui::layout::control_group("data-sync-explain-loading", 8.0)
            .role("status")
            .child(
                Spinner::new("data-sync-explain-spinner")
                    .size(SpinnerSize::Lg)
                    .build(dark),
            )
            .child(k.faint_text(t("sync.executing"), k.ty.text_small)),
    };
    dialogs::scrollable_dialog(
        "data-sync-explain-dialog",
        t("sync.explainDiffTitle"),
        content_key,
        height,
    )
    .open(true)
    .open_epoch(explanation.epoch())
    .child(crate::ui::layout::full_column(content_key).child(content))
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
