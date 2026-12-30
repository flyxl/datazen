//! The navigator rechecks the live attachment on open, on each frame and
//! immediately before dispatch. A stale dialog can only return focus.
use super::{live_database_drop_attachment, live_relation_attachment, live_schema_attachment};
use crate::{
    i18n::t,
    navigator_commands::{Action, Kind, Pending, Request},
    ui::confirm_dialog::{ConfirmDialog, ConfirmKind},
    AppState,
};
use datazen_ui_api::{NativeQueryToolTarget, NativeRelationKind, NativeStructureTarget};
use rune::{El, Tx};
use std::{sync::mpsc::TryRecvError, time::Duration};

fn current(state: &AppState, action: &Action, token: &str) -> bool {
    let desktop = &state.desktop;
    match action {
        Action::DropDatabase(target, db) | Action::DropSchema(target, db, _) => {
            if desktop.native_query_tool_target().as_ref() != Some(target) {
                return false;
            }
            let owner = match action {
                Action::DropSchema(_, _, schema) => {
                    if datazen_ui_api::protected_schema(schema) {
                        return false;
                    }
                    live_schema_attachment(state, db, schema)
                }
                _ => live_database_drop_attachment(state, db),
            };
            owner.is_some_and(|a| {
                a.attachment_token == token
                    && a.generation == target.live_generation
                    && a.connection == target.current.connection_id
            }) && match action {
                Action::DropSchema(_, _, schema) => {
                    desktop.supports_native_drop_schema(target, db, schema)
                }
                _ => desktop.supports_native_drop_database(target, db),
            }
        }
        Action::DropRelation(target, _) | Action::Truncate(target) => {
            desktop.read_native_safe_mode() == Ok(false)
                && live_relation_attachment(state, target).is_some_and(|a| {
                    a.attachment_token == token
                        && a.generation == target.session
                        && a.connection == target.connection
                })
                && match action {
                    Action::DropRelation(_, kind) => {
                        desktop.native_drop_relation_kind(target) == Some(*kind)
                    }
                    _ => desktop.native_truncate_table_available(target),
                }
        }
    }
}

pub(crate) fn open(
    state: &mut AppState,
    action: Action,
    token: String,
    opener: String,
    tx: &mut Tx,
) {
    let kind = action.kind();
    if state.navigator_commands.pending.contains_key(&kind) || !current(state, &action, &token) {
        return;
    }
    let ring = tx.by_keys() || tx.focus_visible();
    state
        .navigator_commands
        .request(action, token, opener, ring);
    tx.focus(format!("{}-close", kind.dialog()), ring);
}

// Preserve the original modal stacking order independently of worker polling.
pub(crate) fn active(state: &AppState) -> Option<&Request> {
    use Kind::*;
    [Database, Relation, Truncate, Schema]
        .into_iter()
        .find_map(|kind| match state.navigator_commands.pending.get(&kind)? {
            Pending::Confirm(r) if current(state, &r.action, &r.token) => Some(r),
            _ => None,
        })
}

pub(super) fn label(action: &Action) -> &'static str {
    t(match action {
        Action::DropDatabase(..) => "schemaTree.dropDatabase",
        Action::DropSchema(..) => "schemaTree.dropSchema",
        Action::DropRelation(_, NativeRelationKind::Table) => "schemaTree.drop",
        Action::DropRelation(..) => "schemaTree.dropView",
        Action::Truncate(_) => "schemaTree.truncate",
    })
}

pub(crate) fn mount(request: &Request, dark: bool, layer: &mut Vec<El>) {
    let action = &request.action;
    let id = request.id;
    let kind = action.kind();
    let (key, name) = match action {
        Action::DropDatabase(_, db) => ("schemaTree.confirmDropDatabase", db),
        Action::DropSchema(_, _, schema) => ("schemaTree.confirmDropSchema", schema),
        Action::DropRelation(target, NativeRelationKind::Table) => {
            ("schemaTree.confirmDrop", &target.table)
        }
        Action::DropRelation(target, _) => ("schemaTree.confirmDropView", &target.table),
        Action::Truncate(target) => ("schemaTree.confirmTruncate", &target.table),
    };
    let message = t(key).replace("{name}", name);
    let title = label(action);
    ConfirmDialog::new(kind.dialog(), title, &message)
        .kind(ConfirmKind::Warning)
        .desktop_warning_style()
        .confirm_label(title)
        .on_cancel_tx(move |state: &mut AppState, tx| answer(state, kind, id, false, tx))
        .on_confirm_tx(move |state: &mut AppState, tx| answer(state, kind, id, true, tx))
        .build(dark, layer);
}

fn answer(state: &mut AppState, kind: Kind, id: u64, accepted: bool, tx: &mut Tx) {
    let Some(r) = state.navigator_commands.take_confirmation(kind, id) else {
        return;
    };
    if accepted && current(state, &r.action, &r.token) {
        match r.action.submit(&mut *state.desktop) {
            Ok(reply) => {
                state
                    .navigator_commands
                    .pending
                    .insert(kind, Pending::Running(r.action, reply));
            }
            Err(_) => report_failure(state, &r.action),
        }
    }
    tx.return_focus(r.opener, r.ring || tx.by_keys() || tx.focus_visible());
}

fn report_failure(state: &mut AppState, action: &Action) {
    let key = match action.kind() {
        Kind::Database => "schemaTree.dropDatabaseFailed",
        Kind::Schema => "schemaTree.dropSchemaFailed",
        Kind::Relation => "schemaTree.dropRelationFailed",
        Kind::Truncate => "schemaTree.truncateFailed",
    };
    state
        .shell_feedback
        .operation_failed(label(action).to_owned(), t(key).to_owned());
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    use Kind::*;
    if state.navigator_commands.pending.is_empty() {
        return false;
    }
    let mut dirty = false;
    for kind in [Database, Relation, Schema, Truncate] {
        match state.navigator_commands.pending.get(&kind) {
            None => continue,
            Some(Pending::Confirm(request)) => {
                if !current(state, &request.action, &request.token) {
                    answer(state, kind, request.id, false, tx);
                    dirty = true;
                }
            }
            Some(Pending::Running(_, reply)) => {
                let outcome = reply.try_recv();
                if matches!(outcome, Err(TryRecvError::Empty)) {
                    tx.wake_after(Duration::from_millis(30));
                    continue;
                }
                let Some(Pending::Running(action, _)) =
                    state.navigator_commands.pending.remove(&kind)
                else {
                    continue;
                };
                match outcome {
                    Ok(Ok(())) => dirty |= complete(state, action),
                    _ => {
                        report_failure(state, &action);
                        dirty = true;
                    }
                }
            }
        }
    }
    dirty
}

// A successful drop closes matching tabs even if the user has since changed
// connections. Refresh only the catalog that initiated the action.
fn complete(state: &mut AppState, action: Action) -> bool {
    let connection = match action {
        Action::Truncate(_) => return false,
        Action::DropDatabase(target, db) => {
            close_database_tabs(state, &target, &db);
            if !same_session(state, &target) {
                return true;
            }
            if let Some(catalog) = state.desktop_catalog.as_mut() {
                catalog.databases.retain(|d| d.name != db);
            }
            target.current.connection_id
        }
        Action::DropSchema(target, db, schema) => {
            close_matching_tabs(
                state,
                |bound| {
                    bound.connection == target.current.connection_id
                        && bound.database == db
                        && bound.schema == schema
                },
                |_| false,
            );
            if !same_session(state, &target) {
                return true;
            }
            if let Some(node) = state
                .desktop_catalog
                .as_mut()
                .and_then(|c| c.databases.iter_mut().find(|d| d.name == db))
            {
                node.schemas.retain(|s| s.name != schema);
            }
            target.current.connection_id
        }
        Action::DropRelation(target, _) => {
            close_matching_tabs(state, |bound| bound == &target, |_| false);
            if !state.desktop.native_query_tool_target().is_some_and(|t| {
                t.live_generation == target.session && t.current.connection_id == target.connection
            }) {
                return true;
            }
            if let Some(catalog) = state.desktop_catalog.as_mut() {
                for schema in catalog
                    .databases
                    .iter_mut()
                    .filter(|d| d.name == target.database)
                    .flat_map(|db| &mut db.schemas)
                    .filter(|s| s.name == target.schema)
                {
                    schema.tables.retain(|name| name != &target.table);
                    schema.views.retain(|name| name != &target.table);
                }
            }
            target.connection
        }
    };
    state.desktop_connection = Some(connection);
    state.refresh_catalog();
    true
}

fn same_session(state: &AppState, target: &NativeQueryToolTarget) -> bool {
    state
        .desktop
        .native_query_tool_target()
        .is_some_and(|current| {
            current.live_generation == target.live_generation
                && current.current.connection_id == target.current.connection_id
                && current.engine == target.engine
        })
}

pub(crate) fn close_database_tabs(
    state: &mut AppState,
    target: &NativeQueryToolTarget,
    database: &str,
) {
    let default = (target.current.database == database).then_some(&target.current);
    close_matching_tabs(
        state,
        |bound| bound.connection == target.current.connection_id && bound.database == database,
        |query| {
            query.or(default).is_some_and(|bound| {
                bound.connection_id == target.current.connection_id && bound.database == database
            })
        },
    );
}

fn close_matching_tabs(
    state: &mut AppState,
    table: impl Fn(&NativeStructureTarget) -> bool,
    query: impl Fn(Option<&datazen_ui_api::NativeQueryDatabase>) -> bool,
) {
    let tabs: Vec<_> = state
        .tabs
        .tabs()
        .iter()
        .filter(|tab| {
            state.bound_table_tabs.get(&tab.id).is_some_and(&table)
                || (tab.kind == datazen_ui_api::TabKind::Query
                    && query(state.query_database_targets.get(&tab.id)))
        })
        .map(|tab| tab.id)
        .collect();
    for tab in tabs {
        state.close_tab_now(tab);
    }
}
