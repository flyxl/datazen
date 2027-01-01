use super::{backup_run, t, ChildState, FileDialogOptions, FileDialogResult, Tx, POLL};
use crate::views::backup_window::RestoreConfirm;

pub(super) fn choose_restore_file(state: &mut ChildState, tx: &mut Tx) {
    if !state.vm.can_start() {
        return;
    }
    if state.session.is_none() {
        let (Some(connection_id), Some(database)) = (
            state.vm.selected_conn_id.clone(),
            state.vm.selected_db.clone(),
        ) else {
            return;
        };
        // Submission consumes its reviewed target. A retry must review the
        // same selection again before opening the file picker.
        super::select_connection(state, &connection_id, Some(&database));
    }
    let Some(session) = state.session.clone() else {
        return;
    };
    if state.vm.selected_db.as_deref() != Some(session.database.as_str()) {
        return;
    }
    let title = crate::i18n::with_language(state.language, || {
        backup_run::begin_restore(&mut state.vm, &mut state.pump);
        t("common.restoreDatabase").to_owned()
    });
    state.picker_open = true;
    let options = FileDialogOptions {
        title: title.clone(),
        ..Default::default()
    }
    .filter("SQL", &["sql"]);
    tx.open_file(
        options,
        move |state: &mut ChildState, answer: FileDialogResult, tx| {
            if !std::mem::take(&mut state.picker_open) {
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
                    state.restore_epoch = state.restore_epoch.wrapping_add(1);
                    state.restore_staging = Some(RestoreConfirm {
                        title: title.clone(),
                        message: format!(
                            "{} → {} / {}",
                            file_name.to_string_lossy(),
                            session.connection_name,
                            session.database
                        ),
                        epoch: state.restore_epoch,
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

fn finish_cancelled(state: &mut ChildState, tx: &mut Tx) {
    backup_run::finish_restore(&mut state.vm, &mut state.pump, false);
    tx.focus("backup-start-restore", true);
}

pub(super) fn cancel_confirmation(state: &mut ChildState, tx: &mut Tx) {
    if state.restore_confirm.take().is_some() {
        state.restore_input = None;
        state.desktop.discard_backup_window_restore_input();
        finish_cancelled(state, tx);
    }
}

pub(super) fn submit_restore(state: &mut ChildState, tx: &mut Tx) {
    let Some(confirmation) = state.restore_confirm.take() else {
        return;
    };
    let (Some(path), Some(session)) = (state.restore_input.take(), state.session.take()) else {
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

pub(super) fn poll_restore(state: &mut ChildState, tx: &mut Tx) -> bool {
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
    let Some(result) = crate::worker_reply::take(
        &mut state.restore_result,
        tx,
        POLL,
        "The restore worker stopped unexpectedly.",
    ) else {
        return false;
    };
    match result {
        Err(message) => fail(state, tx, &message),
        Ok(()) => {
            backup_run::finish_restore(&mut state.vm, &mut state.pump, true);
            tx.focus("backup-start-restore", true);
        }
    }
    true
}

fn fail(state: &mut ChildState, tx: &mut Tx, message: &str) {
    backup_run::fail_run(&mut state.vm, &mut state.pump, message);
    tx.focus("backup-start-restore", true);
}
