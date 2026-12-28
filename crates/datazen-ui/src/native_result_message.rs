use std::rc::Rc;

use rune::{El, Tx};

use crate::{
    state_def::AppState,
    ui::result_message::{MessageDialogState, MessageKind, ResultMessageDialog, COPY_FEEDBACK},
};

#[derive(Default)]
pub(crate) struct NativeResultMessage {
    message: MessageDialogState,
    epoch: u64,
    copied_until: Option<f64>,
}

impl AppState {
    pub(crate) fn show_result_message(&mut self, kind: MessageKind, text: impl Into<String>) {
        let slot = &mut self.result_message;
        slot.message = MessageDialogState {
            open: true,
            kind,
            text: text.into(),
        };
        slot.epoch = slot.epoch.wrapping_add(1);
        slot.copied_until = None;
    }
}

pub(crate) fn active(state: &AppState) -> bool {
    state.result_message.message.open
}

pub(crate) fn poll(state: &mut AppState, now: f64) -> bool {
    let slot = &mut state.result_message;
    if slot.copied_until.is_some_and(|deadline| deadline <= now) {
        slot.copied_until = None;
        return true;
    }
    false
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let slot = &state.result_message;
    let epoch = slot.epoch;
    ResultMessageDialog::<AppState> {
        message: &slot.message,
        epoch,
        copied: slot.copied_until.is_some(),
        on_close: Rc::new(move |state: &mut AppState, _: &mut Tx| {
            if state.result_message.epoch == epoch {
                state.result_message.message = MessageDialogState::default();
                state.result_message.copied_until = None;
            }
        }),
        on_copy: Some(Rc::new(
            move |state: &mut AppState, tx: &mut Tx, _: &str| {
                if state.result_message.epoch == epoch {
                    state.result_message.copied_until =
                        Some(tx.clock() + COPY_FEEDBACK.as_secs_f64());
                }
            },
        )),
    }
    .mount(dark, layer);
}

#[cfg(test)]
mod tests;
