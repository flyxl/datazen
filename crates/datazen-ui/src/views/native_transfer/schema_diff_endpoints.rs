use crate::state_def::AppState;
use datazen_ui_api::native_transfer::TransferSide;
use rune::{tok, El};

pub(super) fn retry_action(state: &AppState, side: TransferSide, theme: tok::Theme) -> Option<El> {
    let (epoch, choice, file) = state.tools.native_transfer.schema_catalog_retry_owner(side)?;
    Some(super::button(
        format!("native-schema-retry-{}", side.key()),
        crate::i18n::t("common.retry"),
        theme,
        move |s| s.retry_schema_catalog(side, epoch, choice.clone(), file.clone()),
    ))
}

#[cfg(test)]
mod tests;
