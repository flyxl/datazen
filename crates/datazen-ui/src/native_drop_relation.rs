//! Confirm and execute a Native Navigator table/view deletion.

use crate::{
    i18n::t,
    state_def::AppState,
    ui::confirm_dialog::{ConfirmDialog, ConfirmKind},
    views::navigator_object_structure::live_relation_attachment,
};
use datazen_ui_api::{NativeRelationKind, NativeStructureTarget};
use rune::{El, Tx};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

const DIALOG: &str = "native-drop-relation-confirm";

struct Request {
    id: u64,
    target: NativeStructureTarget,
    kind: NativeRelationKind,
    attachment_token: String,
    opener: String,
    ring: bool,
}

struct Running {
    target: NativeStructureTarget,
    kind: NativeRelationKind,
    receiver: Receiver<Result<(), String>>,
}

#[derive(Default)]
pub(crate) struct NativeDropRelation {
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
        && state.desktop.native_drop_relation_kind(&request.target) == Some(request.kind)
}

pub(crate) fn open(
    state: &mut AppState,
    target: NativeStructureTarget,
    kind: NativeRelationKind,
    attachment_token: String,
    opener: String,
    ring: bool,
    tx: &mut Tx,
) {
    if state.native_drop_relation.request.is_some() || state.native_drop_relation.running.is_some()
    {
        return;
    }
    state.native_drop_relation.serial = state.native_drop_relation.serial.saturating_add(1).max(1);
    let request = Request {
        id: state.native_drop_relation.serial,
        target,
        kind,
        attachment_token,
        opener,
        ring,
    };
    if !current(state, &request) {
        return;
    }
    state.native_drop_relation.request = Some(request);
    tx.focus(format!("{DIALOG}-close"), ring || tx.by_keys());
}

pub(crate) fn active(state: &AppState) -> bool {
    state
        .native_drop_relation
        .request
        .as_ref()
        .is_some_and(|request| current(state, request))
}

fn is_view(kind: NativeRelationKind) -> bool {
    matches!(
        kind,
        NativeRelationKind::View | NativeRelationKind::MaterializedView
    )
}

fn action_label(kind: NativeRelationKind) -> &'static str {
    let key = if is_view(kind) {
        "schemaTree.dropView"
    } else {
        "schemaTree.drop"
    };
    t(key)
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(request) = state
        .native_drop_relation
        .request
        .as_ref()
        .filter(|request| current(state, request))
    else {
        return;
    };
    let id = request.id;
    let view = is_view(request.kind);
    let message_key = if view {
        "schemaTree.confirmDropView"
    } else {
        "schemaTree.confirmDrop"
    };
    let message = t(message_key).replace("{name}", &request.target.table);
    let label = action_label(request.kind);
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
        .native_drop_relation
        .request
        .take_if(|request| request.id == id)
    else {
        return;
    };
    if accepted && current(state, &request) {
        match state
            .desktop
            .submit_native_drop_relation(request.target.clone(), request.kind)
        {
            Ok(receiver) => {
                state.native_drop_relation.running = Some(Running {
                    target: request.target,
                    kind: request.kind,
                    receiver,
                });
            }
            Err(_) => report_failure(state, request.kind),
        }
    }
    tx.return_focus(
        request.opener,
        request.ring || tx.by_keys() || tx.focus_visible(),
    );
}

fn report_failure(state: &mut AppState, kind: NativeRelationKind) {
    state.shell_feedback.operation_failed(
        action_label(kind).to_owned(),
        t("schemaTree.dropRelationFailed").to_owned(),
    );
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    if state
        .native_drop_relation
        .request
        .as_ref()
        .is_some_and(|request| !current(state, request))
    {
        if let Some(request) = state.native_drop_relation.request.take() {
            tx.return_focus(
                request.opener,
                request.ring || tx.by_keys() || tx.focus_visible(),
            );
        }
        return true;
    }

    let Some(running) = state.native_drop_relation.running.as_ref() else {
        return false;
    };
    match running.receiver.try_recv() {
        Ok(Ok(())) => {
            let target = running.target.clone();
            state.native_drop_relation.running = None;
            close_relation_tabs(state, &target);
            let same_connection = state
                .desktop
                .native_query_tool_target()
                .is_some_and(|current| {
                    current.live_generation == target.session
                        && current.current.connection_id == target.connection
                });
            if same_connection {
                state.desktop_connection = Some(target.connection.clone());
                if let Some(catalog) = state.desktop_catalog.as_mut() {
                    for database in catalog
                        .databases
                        .iter_mut()
                        .filter(|db| db.name == target.database)
                    {
                        for schema in database
                            .schemas
                            .iter_mut()
                            .filter(|schema| schema.name == target.schema)
                        {
                            schema.tables.retain(|name| name != &target.table);
                            schema.views.retain(|name| name != &target.table);
                        }
                    }
                }
                state.refresh_catalog();
            }
            true
        }
        Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
            let kind = running.kind;
            state.native_drop_relation.running = None;
            report_failure(state, kind);
            true
        }
        Err(TryRecvError::Empty) => {
            tx.wake_after(Duration::from_millis(30));
            false
        }
    }
}

fn close_relation_tabs(state: &mut AppState, target: &NativeStructureTarget) {
    let tabs: Vec<_> = state
        .tabs
        .tabs()
        .iter()
        .filter_map(|tab| {
            state
                .bound_table_tabs
                .get(&tab.id)
                .is_some_and(|bound| bound == target)
                .then_some(tab.id)
        })
        .collect();
    for tab in tabs {
        state.close_tab_now(tab);
    }
}
