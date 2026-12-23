//! Confirm and execute a Native Navigator table truncation.

use crate::{
    i18n::t,
    state_def::AppState,
    ui::confirm_dialog::{ConfirmDialog, ConfirmKind},
    views::navigator_object_structure::live_relation_attachment,
};
use datazen_ui_api::NativeStructureTarget;
use rune::{El, Tx};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

const DIALOG: &str = "native-truncate-table-confirm";

struct Request {
    id: u64,
    target: NativeStructureTarget,
    attachment_token: String,
    opener: String,
    ring: bool,
}

struct Running {
    receiver: Receiver<Result<(), String>>,
}

#[derive(Default)]
pub(crate) struct NativeTruncateTable {
    serial: u64,
    request: Option<Request>,
    running: Option<Running>,
}

fn current(state: &AppState, request: &Request) -> bool {
    state.desktop.read_native_safe_mode() == Ok(false)
        && live_relation_attachment(state, &request.target).is_some_and(|attachment| {
            attachment.attachment_token == request.attachment_token
                && attachment.generation == request.target.session
                && attachment.connection == request.target.connection
        })
        && state
            .desktop
            .native_truncate_table_available(&request.target)
}

pub(crate) fn open(
    state: &mut AppState,
    target: NativeStructureTarget,
    attachment_token: String,
    opener: String,
    ring: bool,
    tx: &mut Tx,
) {
    if state.native_truncate_table.request.is_some()
        || state.native_truncate_table.running.is_some()
    {
        return;
    }
    state.native_truncate_table.serial =
        state.native_truncate_table.serial.saturating_add(1).max(1);
    let request = Request {
        id: state.native_truncate_table.serial,
        target,
        attachment_token,
        opener,
        ring,
    };
    if !current(state, &request) {
        return;
    }
    state.native_truncate_table.request = Some(request);
    tx.focus(format!("{DIALOG}-close"), ring || tx.by_keys());
}

pub(crate) fn active(state: &AppState) -> bool {
    state
        .native_truncate_table
        .request
        .as_ref()
        .is_some_and(|request| current(state, request))
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(request) = state
        .native_truncate_table
        .request
        .as_ref()
        .filter(|request| current(state, request))
    else {
        return;
    };
    let id = request.id;
    let message = t("schemaTree.confirmTruncate").replace("{name}", &request.target.table);
    let label = t("schemaTree.truncate");
    ConfirmDialog::new(DIALOG, label, &message)
        .kind(ConfirmKind::Warning)
        .desktop_warning_style()
        .confirm_label(label)
        .on_cancel_tx(move |state: &mut AppState, tx| answer(state, id, false, tx))
        .on_confirm_tx(move |state: &mut AppState, tx| answer(state, id, true, tx))
        .build(dark, layer);
}

fn answer(state: &mut AppState, id: u64, accepted: bool, tx: &mut Tx) {
    let Some(request) = state
        .native_truncate_table
        .request
        .take_if(|request| request.id == id)
    else {
        return;
    };
    if accepted && current(state, &request) {
        match state
            .desktop
            .submit_native_truncate_table(request.target.clone())
        {
            Ok(receiver) => state.native_truncate_table.running = Some(Running { receiver }),
            Err(_) => report_failure(state),
        }
    }
    tx.return_focus(
        request.opener,
        request.ring || tx.by_keys() || tx.focus_visible(),
    );
}

fn report_failure(state: &mut AppState) {
    state.shell_feedback.operation_failed(
        t("schemaTree.truncate").to_owned(),
        t("schemaTree.truncateFailed").to_owned(),
    );
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    if state
        .native_truncate_table
        .request
        .as_ref()
        .is_some_and(|request| !current(state, request))
    {
        if let Some(request) = state.native_truncate_table.request.take() {
            tx.return_focus(
                request.opener,
                request.ring || tx.by_keys() || tx.focus_visible(),
            );
        }
        return true;
    }

    let Some(running) = state.native_truncate_table.running.as_ref() else {
        return false;
    };
    match running.receiver.try_recv() {
        Ok(Ok(())) => {
            state.native_truncate_table.running = None;
            false
        }
        Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
            state.native_truncate_table.running = None;
            report_failure(state);
            true
        }
        Err(TryRecvError::Empty) => {
            tx.wake_after(Duration::from_millis(30));
            false
        }
    }
}
