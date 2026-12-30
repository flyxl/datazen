//! Close one database's driver-owned resources without disconnecting the session.

use crate::{i18n::t, state_def::AppState};
use datazen_ui_api::NativeQueryToolTarget;
use rune::Tx;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

struct Running {
    target: NativeQueryToolTarget,
    database: String,
    receiver: Receiver<Result<bool, String>>,
}

#[derive(Default)]
pub(crate) struct NativeCloseDatabase {
    running: Option<Running>,
}

fn current(state: &AppState, target: &NativeQueryToolTarget, database: &str) -> bool {
    state.desktop.native_query_tool_target().as_ref() == Some(target)
        && state
            .desktop
            .supports_native_close_database(target, database)
}

pub(crate) fn open(state: &mut AppState, target: NativeQueryToolTarget, database: String) {
    if state.native_close_database.running.is_some() || !current(state, &target, &database) {
        return;
    }
    match state
        .desktop
        .submit_native_close_database(target.clone(), database.clone())
    {
        Ok(receiver) => {
            state.native_close_database.running = Some(Running {
                target,
                database,
                receiver,
            });
        }
        Err(_) => report_failure(state),
    }
}

fn report_failure(state: &mut AppState) {
    state.shell_feedback.operation_failed(
        t("schemaTree.closeDatabaseConnection").to_owned(),
        t("schemaTree.closeDatabaseConnectionFailed").to_owned(),
    );
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let Some(running) = state.native_close_database.running.as_ref() else {
        return false;
    };
    match running.receiver.try_recv() {
        Ok(Ok(_released)) => {
            let target = running.target.clone();
            let database = running.database.clone();
            state.native_close_database.running = None;
            let same_connection = state
                .desktop
                .native_query_tool_target()
                .is_some_and(|current| {
                    current.live_generation == target.live_generation
                        && current.current.connection_id == target.current.connection_id
                        && current.engine == target.engine
                });
            if same_connection {
                crate::views::navigator_object_structure::confirmation::close_database_tabs(
                    state, &target, &database,
                );
                state.close_er_tab_for_database(&target.current.connection_id, &database);
                state.refresh_catalog();
            }
            true
        }
        Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
            state.native_close_database.running = None;
            report_failure(state);
            true
        }
        Err(TryRecvError::Empty) => {
            tx.wake_after(Duration::from_millis(30));
            false
        }
    }
}
