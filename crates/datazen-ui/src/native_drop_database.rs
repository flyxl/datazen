//! Confirm and execute the Native navigator's real `drop_database` command.

use crate::{
    i18n::t,
    state_def::AppState,
    ui::confirm_dialog::{ConfirmDialog, ConfirmKind},
    views::navigator_object_structure::live_database_drop_attachment,
};
use datazen_ui_api::NativeQueryToolTarget;
use rune::{El, Tx};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

const DIALOG: &str = "native-drop-database-confirm";

struct Request {
    id: u64,
    target: NativeQueryToolTarget,
    database: String,
    attachment_token: String,
    opener: String,
    ring: bool,
}

struct Running {
    target: NativeQueryToolTarget,
    database: String,
    receiver: Receiver<Result<(), String>>,
}

#[derive(Default)]
pub(crate) struct NativeDropDatabase {
    serial: u64,
    request: Option<Request>,
    running: Option<Running>,
}

fn current(state: &AppState, request: &Request) -> bool {
    state.desktop.native_query_tool_target().as_ref() == Some(&request.target)
        && live_database_drop_attachment(state, &request.database).is_some_and(|attachment| {
            attachment.attachment_token == request.attachment_token
                && attachment.generation == request.target.live_generation
                && attachment.connection == request.target.current.connection_id
        })
        && state
            .desktop
            .supports_native_drop_database(&request.target, &request.database)
}

pub(crate) fn open(
    state: &mut AppState,
    target: NativeQueryToolTarget,
    database: String,
    attachment_token: String,
    opener: String,
    ring: bool,
    tx: &mut Tx,
) {
    if state.native_drop_database.request.is_some() || state.native_drop_database.running.is_some()
    {
        return;
    }
    state.native_drop_database.serial = state.native_drop_database.serial.saturating_add(1).max(1);
    let request = Request {
        id: state.native_drop_database.serial,
        target,
        database,
        attachment_token,
        opener,
        ring,
    };
    if !current(state, &request) {
        return;
    }
    state.native_drop_database.request = Some(request);
    tx.focus(format!("{DIALOG}-close"), ring || tx.by_keys());
}

pub(crate) fn active(state: &AppState) -> bool {
    state
        .native_drop_database
        .request
        .as_ref()
        .is_some_and(|request| current(state, request))
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(request) = state
        .native_drop_database
        .request
        .as_ref()
        .filter(|request| current(state, request))
    else {
        return;
    };
    let id = request.id;
    let message = t("schemaTree.confirmDropDatabase").replace("{name}", &request.database);
    ConfirmDialog::new(DIALOG, t("schemaTree.dropDatabase"), &message)
        .kind(ConfirmKind::Warning)
        .desktop_warning_style()
        .confirm_label(t("schemaTree.dropDatabase"))
        .on_cancel_tx(move |state: &mut AppState, tx| answer(state, id, false, tx))
        .on_confirm_tx(move |state: &mut AppState, tx| answer(state, id, true, tx))
        .build(dark, layer);
}

fn answer(state: &mut AppState, id: u64, accepted: bool, tx: &mut Tx) {
    let Some(request) = state
        .native_drop_database
        .request
        .take_if(|request| request.id == id)
    else {
        return;
    };
    if accepted && current(state, &request) {
        match state
            .desktop
            .submit_native_drop_database(request.target.clone(), request.database.clone())
        {
            Ok(receiver) => {
                state.native_drop_database.running = Some(Running {
                    target: request.target,
                    database: request.database,
                    receiver,
                });
            }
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
        t("schemaTree.dropDatabase").to_owned(),
        t("schemaTree.dropDatabaseFailed").to_owned(),
    );
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    if state
        .native_drop_database
        .request
        .as_ref()
        .is_some_and(|request| !current(state, request))
    {
        if let Some(request) = state.native_drop_database.request.take() {
            tx.return_focus(
                request.opener,
                request.ring || tx.by_keys() || tx.focus_visible(),
            );
        }
        return true;
    }

    let Some(running) = state.native_drop_database.running.as_ref() else {
        return false;
    };
    match running.receiver.try_recv() {
        Ok(Ok(())) => {
            let target = running.target.clone();
            let database = running.database.clone();
            state.native_drop_database.running = None;
            close_database_tabs(state, &target, &database);
            let same_connection = state
                .desktop
                .native_query_tool_target()
                .is_some_and(|current| {
                    current.live_generation == target.live_generation
                        && current.current.connection_id == target.current.connection_id
                        && current.engine == target.engine
                });
            if same_connection {
                state.desktop_connection = Some(target.current.connection_id.clone());
                if let Some(catalog) = state.desktop_catalog.as_mut() {
                    catalog.databases.retain(|entry| entry.name != database);
                }
                state.refresh_catalog();
            }
            true
        }
        Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
            state.native_drop_database.running = None;
            report_failure(state);
            true
        }
        Err(TryRecvError::Empty) => {
            tx.wake_after(Duration::from_millis(30));
            false
        }
    }
}

pub(crate) fn close_database_tabs(
    state: &mut AppState,
    target: &NativeQueryToolTarget,
    database: &str,
) {
    let default_target = (target.current.database == database).then_some(&target.current);
    let tabs: Vec<_> = state
        .tabs
        .tabs()
        .iter()
        .filter_map(|tab| {
            let table_bound = state.bound_table_tabs.get(&tab.id).is_some_and(|bound| {
                bound.connection == target.current.connection_id && bound.database == database
            });
            let query_bound = tab.kind == datazen_ui_api::TabKind::Query
                && state
                    .query_database_targets
                    .get(&tab.id)
                    .or(default_target)
                    .is_some_and(|bound| {
                        bound.connection_id == target.current.connection_id
                            && bound.database == database
                    });
            (table_bound || query_bound).then_some(tab.id)
        })
        .collect();
    for tab in tabs {
        state.close_tab_now(tab);
    }
}
