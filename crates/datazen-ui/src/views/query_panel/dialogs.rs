//! The dialogs QueryPanel hosts: the result-message dialog (success/error),
//! the dangerous-SQL and transaction-switch confirmations, and the strategy
//! ask. React routes each through its own hook/modal; here every choice is an
//! injected [`QueryPanelAction`].

use std::rc::Rc;

use rune::{El, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::i18n::t;
use crate::ui::dialog::Dialog;
use crate::ui::kit::kit;

use super::{QueryPanelAction, QueryPanelActionFn, QueryPanelVm};
use crate::ui::result_message::ResultMessageDialog;

/// Build all open dialogs into `layer`.
#[allow(dead_code)] // dialog builder; remove when the workspace wires the panel host.
pub fn build<S: 'static>(
    vm: &QueryPanelVm,
    on_action: &Option<QueryPanelActionFn<S>>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    if vm.message.open {
        message_dialog::<S>(vm, on_action, dark, layer);
    }
    if vm.dangerous_confirm_open {
        confirm::<S>(
            "query-panel-dangerous-confirm",
            t("query.execute"),
            QueryPanelAction::ConfirmDangerous,
            QueryPanelAction::CancelDangerous,
            on_action,
            dark,
            layer,
        );
    }
    if vm.switch_tx_confirm_open {
        confirm::<S>(
            "query-panel-switch-tx-confirm",
            t("query.session.transactionSwitchConfirm"),
            QueryPanelAction::ConfirmSwitchTx,
            QueryPanelAction::CancelSwitchTx,
            on_action,
            dark,
            layer,
        );
    }
    if vm.strategy_ask_open {
        strategy_ask::<S>(on_action, dark, layer);
    }
}

fn message_dialog<S: 'static>(
    vm: &QueryPanelVm,
    on_action: &Option<QueryPanelActionFn<S>>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    let Some(on_close) = on_action.clone() else {
        return;
    };
    let on_copy = on_close.clone();
    ResultMessageDialog::<S> {
        message: &vm.message,
        epoch: 0,
        copied: vm.message_copied,
        on_close: Rc::new(move |state, _| on_close(state, QueryPanelAction::CloseMessage)),
        on_copy: Some(Rc::new(move |state: &mut S, _: &mut Tx, text: &str| {
            on_copy(
                state,
                QueryPanelAction::CopyMessage {
                    text: text.to_owned(),
                },
            );
        })),
    }
    .mount(dark, layer);
}

fn confirm<S: 'static>(
    key: &str,
    label: &str,
    confirm_action: QueryPanelAction,
    cancel_action: QueryPanelAction,
    on_action: &Option<QueryPanelActionFn<S>>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    let k = kit(dark);
    let mut confirm = Button::new(label.to_owned())
        .variant(ButtonVariant::Contrast)
        .control_size(ControlSize::Small)
        .build(k)
        .key(format!("{key}-confirm"));
    if let Some(callback) = on_action.clone() {
        confirm = confirm.on_press(move |s: &mut S| callback(s, confirm_action.clone()));
    }
    let mut cancel = Button::new(t("common.cancel"))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .build(k)
        .key(format!("{key}-cancel"));
    let cancel_for_press = cancel_action.clone();
    if let Some(callback) = on_action.clone() {
        cancel = cancel.on_press(move |s: &mut S| callback(s, cancel_for_press.clone()));
    }
    let mut dialog = Dialog::new(key, label)
        .open(true)
        .width(440.0)
        .footer(confirm)
        .footer(cancel);
    if let Some(callback) = on_action.clone() {
        let dismiss = cancel_action.clone();
        dialog = dialog.on_close(move |s: &mut S| callback(s, dismiss.clone()));
    }
    dialog.build(k, layer);
}

fn strategy_ask<S: 'static>(
    on_action: &Option<QueryPanelActionFn<S>>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    let k = kit(dark);
    let mut current = Button::new(t("query.executionStrategy.runCurrent"))
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Small)
        .build(k)
        .key("query-panel-strategy-current");
    let mut entire = Button::new(t("query.executionStrategy.runEntire"))
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Small)
        .build(k)
        .key("query-panel-strategy-entire");
    if let Some(callback) = on_action.clone() {
        current = current.on_press(move |s: &mut S| {
            callback(
                s,
                QueryPanelAction::ChooseStrategy {
                    entire_script: false,
                },
            )
        });
    }
    if let Some(callback) = on_action.clone() {
        entire = entire.on_press(move |s: &mut S| {
            callback(
                s,
                QueryPanelAction::ChooseStrategy {
                    entire_script: true,
                },
            )
        });
    }
    let mut dialog = Dialog::new(
        "query-panel-strategy-ask",
        t("query.executionStrategy.askTitle"),
    )
    .open(true)
    .width(448.0)
    .child(current)
    .child(entire);
    if let Some(callback) = on_action.clone() {
        dialog = dialog.on_close(move |s: &mut S| {
            callback(
                s,
                QueryPanelAction::ChooseStrategy {
                    entire_script: false,
                },
            )
        });
    }
    dialog.build(k, layer);
}
