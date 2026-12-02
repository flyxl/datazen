use datazen_ui_api::native_data_sync_explain::Error;
use rune::{El, row, text};

use crate::{
    i18n::t,
    state_def::AppState,
    ui::{
        dialog::Dialog,
        kit::kit,
        spinner::{Spinner, SpinnerSize},
    },
};

use super::nav_button;

const OPENER: &str = "data-sync-explain-diff";

pub(super) fn button(state: &AppState, dark: bool) -> El {
    nav_button(
        OPENER,
        t("sync.explainDiff"),
        None,
        false,
        dark,
        (state.native_transfer.formal_sync.comparison.is_some()
            && !state.native_transfer.sync_explanation.pending())
        .then_some(|state: &mut AppState, _: &mut rune::Tx| {
            state.begin_data_sync_explanation(OPENER);
        }),
    )
}

pub(in crate::views::native_transfer) fn mount_explanation(
    state: &AppState,
    dark: bool,
    layer: &mut Vec<El>,
) {
    let explanation = &state.native_transfer.sync_explanation;
    if explanation.opener.is_none() {
        return;
    }
    let k = kit(dark);
    let (title, close, content) = match explanation.result.as_ref() {
        Some(Err(error)) => (
            t("common.hint"),
            t("common.ok"),
            text(t(match error {
                Error::NotConfigured => "sync.explainDiffNoAi",
                Error::Failed => "sync.explainDiffFailed",
            }))
            .role("alert")
            .font(k.ty.text_small)
            .color(k.c.text_muted)
            .wrap(),
        ),
        Some(Ok(result)) => (
            t("sync.explainDiffTitle"),
            t("common.close"),
            text(result.clone())
                .key("data-sync-explain-result")
                .font(k.ty.text_small)
                .color(k.c.text_muted)
                .wrap(),
        ),
        None => (
            t("sync.explainDiffTitle"),
            t("common.close"),
            row()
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
                        .color(k.c.text_muted),
                ),
        ),
    };
    Dialog::new("data-sync-explain-dialog", title)
        .open(true)
        .fit()
        .child(content)
        .footer(nav_button(
            "data-sync-explain-close",
            close,
            None,
            true,
            dark,
            Some(AppState::close_data_sync_explanation),
        ))
        .on_close_tx_with_focused_enter(AppState::close_data_sync_explanation)
        .build(k, layer);
}
