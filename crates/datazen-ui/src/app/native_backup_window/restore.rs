use super::{backup_run, t, AppState, FileDialogOptions, FileDialogResult, Tx, POLL};
use crate::views::backup_window::RestoreConfirm;

pub(super) fn choose_restore_file(state: &mut AppState, tx: &mut Tx) {
    if !state.backup_window_vm.can_start() {
        return;
    }
    if state.backup_window_session.is_none() {
        let (Some(connection_id), Some(database)) = (
            state.backup_window_vm.selected_conn_id.clone(),
            state.backup_window_vm.selected_db.clone(),
        ) else {
            return;
        };
        // Submission consumes its reviewed target. A retry must review the
        // same selection again before opening the file picker.
        super::select_connection(state, &connection_id, Some(&database));
    }
    let Some(session) = state.backup_window_session.clone() else {
        return;
    };
    if state.backup_window_vm.selected_db.as_deref() != Some(session.database.as_str()) {
        return;
    }
    let title = crate::i18n::with_language(state.builtin_language(), || {
        backup_run::begin_restore(&mut state.backup_window_vm, &mut state.backup_window_pump);
        t("common.restoreDatabase").to_owned()
    });
    state.backup_window_picker_open = true;
    let options = FileDialogOptions {
        title: title.clone(),
        ..Default::default()
    }
    .filter("SQL", &["sql"]);
    tx.open_file(
        options,
        move |state: &mut AppState, answer: FileDialogResult, tx| {
            if !std::mem::take(&mut state.backup_window_picker_open) {
                return;
            }
            match answer {
                Ok(Some(path)) => {
                    let Some(file_name) = path.file_name() else {
                        fail(state, tx, "The SQL file is unavailable.");
                        return;
                    };
                    if let Err(message) = state
                        .desktop
                        .stage_backup_window_restore_input(&session, &path)
                    {
                        fail(state, tx, &message);
                        return;
                    }
                    state.restore_confirm_epoch = state.restore_confirm_epoch.wrapping_add(1);
                    state.restore_staging = Some(RestoreConfirm {
                        title: title.clone(),
                        message: format!(
                            "{} → {} / {}",
                            file_name.to_string_lossy(),
                            session.connection_name,
                            session.database
                        ),
                        epoch: state.restore_confirm_epoch,
                        overwrite: false,
                    });
                    state.restore_input = Some(path);
                    poll_restore(state, tx);
                }
                Ok(None) => finish_cancelled(state, tx),
                Err(_) => fail(state, tx, "The SQL file picker is unavailable."),
            }
        },
    );
}

fn finish_cancelled(state: &mut AppState, tx: &mut Tx) {
    backup_run::finish_restore(
        &mut state.backup_window_vm,
        &mut state.backup_window_pump,
        false,
    );
    tx.focus("backup-start-restore", true);
}

pub(super) fn cancel_confirmation(state: &mut AppState, tx: &mut Tx) {
    if state.restore_confirm.take().is_some() {
        state.restore_input = None;
        state.desktop.discard_backup_window_restore_input();
        finish_cancelled(state, tx);
    }
}

pub(super) fn submit_restore(state: &mut AppState, tx: &mut Tx) {
    let Some(confirmation) = state.restore_confirm.take() else {
        return;
    };
    let (Some(path), Some(session)) = (
        state.restore_input.take(),
        state.backup_window_session.take(),
    ) else {
        fail(state, tx, "Select the restore input and target again.");
        return;
    };
    match state
        .desktop
        .start_backup_window_restore(&session, path, confirmation.overwrite)
    {
        Ok(result) => {
            state.restore_result = Some(result);
            tx.wake_after(POLL);
        }
        Err(message) => fail(state, tx, &message),
    }
}

pub(super) fn poll_restore(state: &mut AppState, tx: &mut Tx) -> bool {
    use std::sync::mpsc::TryRecvError;
    if state.restore_staging.is_some() {
        match state.desktop.poll_backup_window_restore_input() {
            Some(Ok(())) => state.restore_confirm = state.restore_staging.take(),
            Some(Err(message)) => {
                state.restore_staging = None;
                state.restore_input = None;
                fail(state, tx, &message);
            }
            None => {
                tx.wake_after(POLL);
                return false;
            }
        }
        return true;
    }
    let Some(result) = state.restore_result.as_ref() else {
        return false;
    };
    match result.try_recv() {
        Err(TryRecvError::Empty) => {
            tx.wake_after(POLL);
            return false;
        }
        Err(TryRecvError::Disconnected) => {
            fail(state, tx, "The restore worker stopped unexpectedly.")
        }
        Ok(Err(message)) => fail(state, tx, &message),
        Ok(Ok(())) => {
            backup_run::finish_restore(
                &mut state.backup_window_vm,
                &mut state.backup_window_pump,
                true,
            );
            tx.focus("backup-start-restore", true);
        }
    }
    state.restore_result = None;
    true
}

fn fail(state: &mut AppState, tx: &mut Tx, message: &str) {
    backup_run::fail_run(
        &mut state.backup_window_vm,
        &mut state.backup_window_pump,
        message,
    );
    tx.focus("backup-start-restore", true);
}
