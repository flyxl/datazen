//! Confirm and execute the Native navigator's real `drop_schema` command.

use crate::{
    i18n::t,
    state_def::AppState,
    ui::confirm_dialog::{ConfirmDialog, ConfirmKind},
    views::navigator_object_structure::live_schema_attachment,
};
use datazen_ui_api::NativeQueryToolTarget;
use rune::{El, Tx};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

const DIALOG: &str = "native-drop-schema-confirm";

struct Request {
    id: u64,
    target: NativeQueryToolTarget,
    database: String,
    schema: String,
    attachment_token: String,
    opener: String,
    ring: bool,
}

struct Running {
    target: NativeQueryToolTarget,
    database: String,
    schema: String,
    receiver: Receiver<Result<(), String>>,
}

#[derive(Default)]
pub(crate) struct NativeDropSchema {
    serial: u64,
    request: Option<Request>,
    running: Option<Running>,
}

fn protected_schema(schema: &str) -> bool {
    schema.starts_with("pg_") || schema == "information_schema"
}

fn current(state: &AppState, request: &Request) -> bool {
    !protected_schema(&request.schema)
        && state.desktop.native_query_tool_target().as_ref() == Some(&request.target)
        && live_schema_attachment(state, &request.database, &request.schema).is_some_and(
            |attachment| {
                attachment.attachment_token == request.attachment_token
                    && attachment.generation == request.target.live_generation
                    && attachment.connection == request.target.current.connection_id
            },
        )
        && state.desktop.supports_native_drop_schema(
            &request.target,
            &request.database,
            &request.schema,
        )
}

pub(crate) fn open(
    state: &mut AppState,
    target: NativeQueryToolTarget,
    database: String,
    schema: String,
    attachment_token: String,
    opener: String,
    ring: bool,
    tx: &mut Tx,
) {
    if state.native_drop_schema.request.is_some() || state.native_drop_schema.running.is_some() {
        return;
    }
    state.native_drop_schema.serial = state.native_drop_schema.serial.saturating_add(1).max(1);
    let request = Request {
        id: state.native_drop_schema.serial,
        target,
        database,
        schema,
        attachment_token,
        opener,
        ring,
    };
    if !current(state, &request) {
        return;
    }
    state.native_drop_schema.request = Some(request);
    tx.focus(format!("{DIALOG}-close"), ring || tx.by_keys());
}

pub(crate) fn active(state: &AppState) -> bool {
    state
        .native_drop_schema
        .request
        .as_ref()
        .is_some_and(|request| current(state, request))
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(request) = state
        .native_drop_schema
        .request
        .as_ref()
        .filter(|request| current(state, request))
    else {
        return;
    };
    let id = request.id;
    let message = t("schemaTree.confirmDropSchema").replace("{name}", &request.schema);
    ConfirmDialog::new(DIALOG, t("schemaTree.dropSchema"), &message)
        .kind(ConfirmKind::Warning)
        .desktop_warning_style()
        .confirm_label(t("schemaTree.dropSchema"))
        .on_cancel_tx(move |state: &mut AppState, tx| answer(state, id, false, tx))
        .on_confirm_tx(move |state: &mut AppState, tx| answer(state, id, true, tx))
        .build(dark, layer);
}

fn answer(state: &mut AppState, id: u64, accepted: bool, tx: &mut Tx) {
    let Some(request) = state
        .native_drop_schema
        .request
        .take_if(|request| request.id == id)
    else {
        return;
    };
    if accepted && current(state, &request) {
        match state.desktop.submit_native_drop_schema(
            request.target.clone(),
            request.database.clone(),
            request.schema.clone(),
        ) {
            Ok(receiver) => {
                state.native_drop_schema.running = Some(Running {
                    target: request.target,
                    database: request.database,
                    schema: request.schema,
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
        t("schemaTree.dropSchema").to_owned(),
        t("schemaTree.dropSchemaFailed").to_owned(),
    );
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    if state
        .native_drop_schema
        .request
        .as_ref()
        .is_some_and(|request| !current(state, request))
    {
        if let Some(request) = state.native_drop_schema.request.take() {
            tx.return_focus(
                request.opener,
                request.ring || tx.by_keys() || tx.focus_visible(),
            );
        }
        return true;
    }

    let Some(running) = state.native_drop_schema.running.as_ref() else {
        return false;
    };
    match running.receiver.try_recv() {
        Ok(Ok(())) => {
            let target = running.target.clone();
            let database = running.database.clone();
            let schema = running.schema.clone();
            state.native_drop_schema.running = None;
            close_schema_tabs(state, &target, &database, &schema);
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
                    if let Some(database_node) = catalog
                        .databases
                        .iter_mut()
                        .find(|entry| entry.name == database)
                    {
                        database_node.schemas.retain(|entry| entry.name != schema);
                    }
                }
                state.refresh_catalog();
            }
            true
        }
        Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
            state.native_drop_schema.running = None;
            report_failure(state);
            true
        }
        Err(TryRecvError::Empty) => {
            tx.wake_after(Duration::from_millis(30));
            false
        }
    }
}

fn close_schema_tabs(
    state: &mut AppState,
    target: &NativeQueryToolTarget,
    database: &str,
    schema: &str,
) {
    let tabs: Vec<_> = state
        .tabs
        .tabs()
        .iter()
        .filter_map(|tab| {
            state
                .bound_table_tabs
                .get(&tab.id)
                .is_some_and(|bound| {
                    bound.connection == target.current.connection_id
                        && bound.database == database
                        && bound.schema == schema
                })
                .then_some(tab.id)
        })
        .collect();
    for tab in tabs {
        state.close_tab_now(tab);
    }
}
