//! Actions for the current database node.
use rune::El;

use crate::{i18n::t, state_def::AppState, ui::menu::Item};

use super::{
    batch_item, consume_current, create_schema_item, create_table_item, live_database_attachment,
    live_database_drop_attachment, Authority, Request, Target,
};

use super::tree_menu::{self, query_target};

#[derive(Clone, Copy)]
enum BackupAction {
    Backup,
    Restore,
}

impl BackupAction {
    fn item(self, request: &Request, database: &str) -> Item<AppState> {
        let lease = request.lease.clone();
        let database = database.to_owned();
        let label = match self {
            Self::Backup => "common.backupDatabase",
            Self::Restore => "common.restoreDatabase",
        };
        Item::new(t(label)).on_select_tx(move |state: &mut AppState, tx| {
            let Some(request) = consume_current(state, &lease) else {
                return;
            };
            let (Target::Database(name), Authority::Live(token)) = (request.target, request.owner)
            else {
                return;
            };
            if name != database
                || live_database_attachment(state, &database)
                    .is_none_or(|attachment| attachment.attachment_token != token)
            {
                return;
            }
            let Some(connection) = state.desktop_connection.clone() else {
                return;
            };
            #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
            {
                use crate::app::native_backup_window as window;
                let open = match self {
                    Self::Backup => window::open_backup_for_target_or_focus,
                    Self::Restore => window::open_restore_for_target_or_focus,
                };
                open(state, tx, &connection, &database);
            }
            #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
            let _ = (tx, connection);
        })
    }
}

fn er_schema(state: &AppState, request: &Request, database: &str) -> Option<String> {
    match &request.owner {
        Authority::File(_) if super::has_exact_database_er_schema(state, database) => {
            Some(database.to_owned())
        }
        Authority::Live(token) => {
            let attachment = live_database_attachment(state, database)?;
            if attachment.attachment_token != *token {
                return None;
            }
            let entry = state
                .desktop_catalog
                .as_ref()?
                .databases
                .iter()
                .filter(|entry| entry.name == database)
                .collect::<Vec<_>>();
            let [database_entry] = entry.as_slice() else {
                return None;
            };
            let [schema] = database_entry.schemas.as_slice() else {
                return None;
            };
            state
                .navigator_schema_er_available(database, &schema.name)
                .then(|| schema.name.clone())
        }
        _ => None,
    }
}

fn drop_item(state: &AppState, request: &Request) -> Option<Item<AppState>> {
    let (Target::Database(database), Authority::Live(token)) = (&request.target, &request.owner)
    else {
        return None;
    };
    let target = state.desktop.native_query_tool_target()?;
    let attachment = live_database_drop_attachment(state, database)?;
    if attachment.attachment_token != *token
        || !state
            .desktop
            .supports_native_drop_database(&target, database)
    {
        return None;
    }
    let (lease, database, token, opener) = (
        request.lease.clone(),
        database.clone(),
        token.clone(),
        request.opener.clone(),
    );
    Some(
        Item::new(t("schemaTree.dropDatabase")).on_select_tx(move |state, tx| {
            let Some(request) = consume_current(state, &lease) else {
                return;
            };
            let (Target::Database(current_database), Authority::Live(current_token)) =
                (request.target, request.owner)
            else {
                return;
            };
            if current_database != database
                || current_token != token
                || state.desktop.native_query_tool_target().as_ref() != Some(&target)
            {
                return;
            }
            super::confirmation::open(
                state,
                crate::navigator_commands::Action::DropDatabase(target.clone(), database.clone()),
                token.clone(),
                opener.clone(),
                tx,
            );
        }),
    )
}

fn close_database_item(state: &AppState, request: &Request) -> Option<Item<AppState>> {
    let (Target::Database(database), authority) = (&request.target, &request.owner) else {
        return None;
    };
    let target = state.desktop.native_query_tool_target()?;
    let owner_matches = match authority {
        Authority::File(owner) => {
            owner.connection_id == target.current.connection_id
                && owner.session_generation == target.live_generation
        }
        Authority::Live(token) => live_database_attachment(state, database)
            .or_else(|| live_database_drop_attachment(state, database))
            .is_some_and(|attachment| {
                attachment.attachment_token == *token
                    && attachment.connection == target.current.connection_id
                    && attachment.generation == target.live_generation
            }),
    };
    if !owner_matches
        || !state
            .desktop
            .supports_native_close_database(&target, database)
    {
        return None;
    }
    let (lease, target, database) = (request.lease.clone(), target.clone(), database.clone());
    Some(
        Item::new(t("schemaTree.closeDatabaseConnection")).on_select_tx(move |state, _tx| {
            let Some(request) = consume_current(state, &lease) else {
                return;
            };
            let Target::Database(current_database) = request.target else {
                return;
            };
            if current_database != database
                || state.desktop.native_query_tool_target().as_ref() != Some(&target)
            {
                return;
            }
            crate::native_close_database::open(state, target.clone(), database.clone());
        }),
    )
}

pub(super) fn mount(state: &AppState, request: &Request, dark: bool, layer: &mut Vec<El>) {
    let Target::Database(database) = &request.target else {
        return;
    };
    let target_is_current = state
        .desktop
        .native_query_tool_target()
        .is_some_and(|target| target.current.database == *database);
    let read_only = state
        .desktop
        .native_query_tool_target()
        .is_none_or(|target| target.connection_read_only);
    let safe_mode = state.desktop.read_native_safe_mode() != Ok(false);
    let query_context = target_is_current
        .then(|| query_target(state, database))
        .flatten();
    let er_schema = er_schema(state, request, database);
    let batch = batch_item(state, request);
    let new_table = create_table_item(state, request);
    let create_schema = create_schema_item(state, request);
    let close_database = close_database_item(state, request);
    let backup_supported = target_is_current && state.supports_tools_backup();
    let restore_supported = target_is_current && state.desktop.supports_native_restore();
    let mut actions = tree_menu::actions(
        state,
        request,
        query_context.is_some(),
        (!read_only && !safe_mode && target_is_current).then_some(database.as_str()),
    );
    let drop_database = drop_item(state, request);

    let copy_lease = request.lease.clone();
    actions
        .main
        .push(
            Item::new(t("schemaTree.copyDatabaseName")).on_select_tx(move |state, tx| {
                if let Some(Request {
                    target: Target::Database(database),
                    ..
                }) = consume_current(state, &copy_lease)
                {
                    tx.copy(database);
                }
            }),
        );

    if let Some(schema) = er_schema {
        let er_lease = request.lease.clone();
        let database = database.clone();
        actions
            .main
            .push(
                Item::new(t("schemaTree.viewErDiagram")).on_select_tx(move |state, tx| {
                    let Some(request) = consume_current(state, &er_lease) else {
                        return;
                    };
                    let Target::Database(current_database) = request.target else {
                        return;
                    };
                    if current_database != database {
                        return;
                    }
                    let id = match request.owner {
                        Authority::File(owner) => state.open_file_database_er_tab(
                            &current_database,
                            owner,
                            request.opener,
                        ),
                        Authority::Live(token) => {
                            live_database_attachment(state, &current_database)
                                .filter(|attachment| attachment.attachment_token == token)
                                .and_then(|_| {
                                    state.open_navigator_schema_er_tab(
                                        current_database,
                                        schema.clone(),
                                        request.opener,
                                    )
                                })
                        }
                    };
                    if let Some(id) = id {
                        tx.scroll_into_view_in("tab-strip", format!("tab-{id}"));
                        tx.focus(format!("tab-close-{id}"), tx.by_keys());
                    }
                }),
            );
    }

    actions.main.extend(batch);
    if !read_only {
        actions.main.extend(new_table);
    }
    actions.main.extend(create_schema);
    actions.close = close_database;

    if backup_supported {
        actions
            .backup
            .push(BackupAction::Backup.item(request, database));
    }
    if restore_supported {
        actions
            .backup
            .push(BackupAction::Restore.item(request, database));
    }

    if !read_only {
        actions.drop_object = drop_database;
    }

    tree_menu::mount(request, dark, layer, actions);
}
