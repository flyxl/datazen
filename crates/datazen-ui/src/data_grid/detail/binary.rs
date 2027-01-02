#[cfg(any(target_os = "linux", target_os = "macos"))]
use super::current_field;
use super::{quick_look, Ticket};
use crate::AppState;
use rune::Tx;

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn current_binary(state: &AppState, ticket: Ticket) -> Option<Vec<u8>> {
    let field = state.table.table_detail.look_field?;
    let live = quick_look::live(&state.table.active.grid, current_field(state, field)?, field)?;
    state
        .table.table_detail
        .look
        .current(&live)
        .filter(|look| look.ticket() == ticket)?;
    Some(live.binary_bytes()?.to_vec())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) fn request_binary_save(state: &mut AppState, ticket: Ticket, tx: &mut Tx) {
    use super::super::binary_save;
    if !binary_can_pick(state) {
        return;
    }
    let Some(bytes) = current_binary(state, ticket) else {
        return;
    };
    let name = state
        .table.table_detail
        .look_field
        .and_then(|field| quick_look::live(&state.table.active.grid, current_field(state, field)?, field))
        .and_then(|live| state.table.table_detail.look.current(&live))
        .map(|look| {
            let stem = look
                .column
                .replace(|c: char| c.is_control() || c == '/' || c == '\\', "_");
            let ext = look.image.as_ref().map_or("bin", |image| image.extension);
            format!("{stem}.{ext}")
        });
    state.table.table_detail.picker = Some(ticket);
    state.table.table_detail.binary_feedback = None;
    let options = rune::FileDialogOptions {
        title: crate::i18n::with_language(state.builtin_language(), || {
            crate::i18n::t("detail.binarySaveFile").to_owned()
        }),
        file_name: name,
        ..Default::default()
    };
    tx.save_file(options, move |state: &mut AppState, answer, tx| {
        if state.table.table_detail.picker != Some(ticket) {
            return;
        }
        state.table.table_detail.picker = None;
        let current = current_binary(state, ticket);
        let path = match answer {
            Ok(choice) => match binary_save::approved_destination(
                choice.as_deref(),
                &bytes,
                current.as_deref(),
            ) {
                Ok(Some(path)) => path.to_path_buf(),
                Ok(None) => return,
                Err(()) => {
                    state.table.table_detail.binary_feedback =
                        Some((ticket, "detail.binaryPickerUnavailable"));
                    return;
                }
            },
            Err(_) => {
                state.table.table_detail.binary_feedback =
                    Some((ticket, "detail.binaryPickerUnavailable"));
                return;
            }
        };
        match state.desktop.begin_owned_binary_file_save(path, bytes) {
            Ok(receiver) => {
                state.table.table_detail.binary_write = Some((ticket, receiver));
                tx.wake_after(std::time::Duration::from_millis(25));
            }
            Err(_) => {
                state.table.table_detail.binary_feedback = Some((ticket, "detail.binarySaveUnavailable"))
            }
        }
    });
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) fn poll_binary(state: &mut AppState, tx: &mut Tx) -> bool {
    use datazen_ui_api::NativeBinaryFileSaveOutcome as Outcome;
    use std::sync::mpsc::TryRecvError;
    let Some((ticket, receiver)) = state.table.table_detail.binary_write.as_ref() else {
        return false;
    };
    let ticket = *ticket;
    let result = match receiver.try_recv() {
        Ok(result) => result,
        Err(TryRecvError::Empty) => {
            tx.wake_after(std::time::Duration::from_millis(25));
            return false;
        }
        Err(TryRecvError::Disconnected) => Outcome::PublishedDurabilityUnknown,
    };
    state.table.table_detail.binary_write = None;
    if current_binary(state, ticket).is_some() {
        state.table.table_detail.binary_feedback = Some((
            ticket,
            match result {
                Outcome::Saved => "detail.binaryFileSaved",
                Outcome::NotPublished => "detail.binarySaveFailed",
                Outcome::PublishedDurabilityUnknown => "detail.binaryFileDurabilityUnknown",
            },
        ));
    }
    true
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) fn binary_can_pick(state: &AppState) -> bool {
    state.desktop.supports_owned_binary_file_save()
        && state.table.table_detail.picker.is_none()
        && state.table.table_detail.binary_write.is_none()
}
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(super) fn binary_can_pick(_: &AppState) -> bool {
    false
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) fn binary_feedback(
    state: &AppState,
    live: &quick_look::Live<'_>,
) -> Option<&'static str> {
    state
        .table.table_detail
        .binary_feedback
        .filter(|(ticket, _)| {
            state
                .table.table_detail
                .look
                .current(live)
                .is_some_and(|look| look.ticket() == *ticket)
        })
        .map(|(_, status)| status)
}
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(super) fn binary_feedback(_: &AppState, _: &quick_look::Live<'_>) -> Option<&'static str> {
    None
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(super) fn request_binary_save(_: &mut AppState, _: Ticket, _: &mut Tx) {}
