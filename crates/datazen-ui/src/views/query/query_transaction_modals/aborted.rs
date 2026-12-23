//! The aborted-transaction rollback prompt (React `txAbortedOpen` branch).

use rune::{text, El};
use rune_kit::ButtonVariant;

use crate::i18n::t;
use crate::ui::dialog::Dialog;
use crate::ui::kit::kit;

use super::LiveAction;
use super::{
    emit, footer_button, QueryTransactionHostPort, QueryTransactionModalAction as Action,
    QueryTransactionModalsVm,
};

pub const ABORTED_KEY: &str = "query-tx-aborted-modal";
pub const DETAIL_KEY: &str = "query-tx-aborted-detail";
pub const SKIP_KEY: &str = "query-tx-aborted-skip";
pub const ROLLBACK_KEY: &str = "query-tx-aborted-rollback";

/// React: a `<pre>` with the abort detail (danger-coloured, capped height), a
/// ghost Skip and a danger Roll back — both disabled while `txBusy`.
pub fn build<S: 'static>(
    vm: &QueryTransactionModalsVm,
    host: &QueryTransactionHostPort<S>,
    dark: bool,
    layer: &mut Vec<El>,
    live_action: Option<LiveAction<S>>,
) {
    let k = kit(dark);
    let mut dialog = Dialog::new(ABORTED_KEY, t("query.txAbortedTitle"))
        .open(true)
        .height(250.0)
        .header_pad((20.0, 18.0))
        .description(t("query.txAbortedBody"))
        .width(576.0)
        .footer_height(61.0)
        .body_max_height(280.0);
    if let Some(detail) = vm.tx_aborted_detail.as_deref() {
        if !detail.is_empty() {
            dialog = dialog.child(
                text(detail.to_owned())
                    .key(DETAIL_KEY)
                    .font(rune::TextStyle::new(11.0, 400.0).lh(16.5).mono())
                    .color(k.c.danger.fg)
                    .px(8.0)
                    .py(8.0)
                    .radius(k.radius.sm)
                    .border(1.0, k.c.border_base)
                    .fill(k.c.surface_base)
                    .max_h(160.0)
                    .clip_soft(0.0)
                    .wrap_anywhere(),
            );
        }
    }
    dialog = dialog
        .footer(footer_button(
            SKIP_KEY,
            "query.txAbortedSkip",
            ButtonVariant::Ghost,
            vm.tx_busy,
            host,
            Action::AbortedSkip,
            k,
            live_action.clone(),
        ))
        .footer(footer_button(
            ROLLBACK_KEY,
            "query.txAbortedRollback",
            ButtonVariant::Danger,
            vm.tx_busy,
            host,
            Action::AbortedRollback,
            k,
            live_action.clone(),
        ));
    if let Some(live_action) = live_action {
        dialog
            .on_close_tx(move |state: &mut S, tx| live_action(state, Action::AbortedSkip, tx))
            .build(k, layer);
    } else {
        dialog
            .on_close(emit(host, Action::AbortedSkip))
            .build(k, layer);
    }
}
