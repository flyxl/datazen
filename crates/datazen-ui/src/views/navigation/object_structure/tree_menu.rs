//! Shared Rune menu bindings for database and schema nodes.

use datazen_ui_api::{NativeQueryDatabase, TabKind};
use rune::El;

use crate::{
    i18n::t,
    state_def::AppState,
    types::QuerySidebarPanel,
    ui::{kit::kit, menu::Item},
};

use super::{
    confirmation, consume_current, live_database_drop_attachment, live_schema_attachment,
    Authority, Request, Target,
};
use crate::navigator_commands::Action;

/// Each action carries the label and the closure for the same live lease.
/// Optional groups get a separator only when they have something to show.
#[derive(Default)]
pub(super) struct Actions {
    pub main: Vec<Item<AppState>>,
    migration: Vec<Item<AppState>>,
    pub backup: Vec<Item<AppState>>,
    pub close: Option<Item<AppState>>,
    pub drop_object: Option<Item<AppState>>,
}

// The displayed object and the open session may refer to different databases.
// Preserve both identities until the confirmation revalidates the action.
pub(super) fn drop_item(state: &AppState, request: &Request) -> Option<Item<AppState>> {
    let Authority::Live(token) = &request.owner else {
        return None;
    };
    let session = state.desktop.native_query_tool_target()?;
    let action = match &request.target {
        Target::Database(db) => {
            if live_database_drop_attachment(state, db)?.attachment_token != *token
                || !state.desktop.supports_native_drop_database(&session, db)
            {
                return None;
            }
            Action::DropDatabase(session, db.clone())
        }
        Target::Schema { database, schema } => {
            if live_schema_attachment(state, database, schema)?.attachment_token != *token
                || !state
                    .desktop
                    .supports_native_drop_schema(&session, database, schema)
            {
                return None;
            }
            Action::DropSchema(session, database.clone(), schema.clone())
        }
        Target::Table(_) => return None,
    };
    let shown = request.target.clone();
    let token = token.clone();
    Some(
        request.action(confirmation::label(&action), move |state, request, tx| {
            if request.target == shown
                && matches!(request.owner, Authority::Live(current) if current == token)
            {
                confirmation::open(state, action.clone(), token.clone(), request.opener, tx);
            }
        }),
    )
}

pub(super) fn query_target(
    state: &AppState,
    database: &str,
) -> Option<Option<NativeQueryDatabase>> {
    let connection_id = state.desktop_connection.as_deref()?;
    if let Some(mut context) = state.desktop.native_query_database_context() {
        if context.current.connection_id != connection_id
            || !context.choices.iter().any(|choice| choice == database)
        {
            return None;
        }
        context.current.database = database.to_owned();
        return Some(Some(context.current));
    }

    let target = state.desktop.native_query_tool_target()?;
    (target.current.connection_id == connection_id && target.current.database == database)
        .then_some(None)
}

fn open_query_history(state: &mut AppState, new_target: Option<NativeQueryDatabase>) {
    let already_query = state.tabs.selected_query().is_some();
    let existing = state
        .tabs
        .tabs()
        .iter()
        .find(|tab| tab.kind == TabKind::Query)
        .map(|tab| tab.id);
    let created = !already_query && existing.is_none();
    let opened = match (already_query, existing) {
        (true, _) => true,
        (false, Some(tab)) => state.select_tab(tab),
        (false, None) => state.open_query_tab("Query").is_some(),
    };
    if !opened {
        return;
    }
    if created {
        if let (Some(tab), Some(target)) = (state.tabs.selected().map(|tab| tab.id), new_target) {
            state.query_database_targets.insert(tab, target);
        }
    }
    state.select_query_sidebar(QuerySidebarPanel::History);
}

pub(super) fn actions(
    state: &AppState,
    request: &Request,
    can_query: bool,
    file_database: Option<&str>,
) -> Actions {
    let schema_node = matches!(request.target, Target::Schema { .. });
    let target_parts = move |target: Target| match target {
        Target::Database(database) if !schema_node => Some((database, None)),
        Target::Schema { database, schema } if schema_node => Some((database, Some(schema))),
        _ => None,
    };
    let file_target = file_database.and_then(|database| {
        let id = state.desktop_connection.as_deref()?;
        crate::app::native_workspace_sql_file::target(state, id, database)
    });
    let file_name = file_target.as_ref().and_then(|target| {
        state
            .desktop_profile(&target.connection_id)
            .map(|profile| profile.name.clone())
    });

    let mut actions = Actions::default();
    actions
        .main
        .push(request.action(t("connWin.refresh"), |state, _, _| state.refresh_catalog()));
    if can_query {
        actions.main.push(
            request.action(t("common.newQuery"), move |state, request, tx| {
                let Some((database, _)) = target_parts(request.target) else {
                    return;
                };
                let Some(target) = query_target(state, &database) else {
                    return;
                };
                let Some(tab) = state.open_query_tab("Query") else {
                    return;
                };
                if let Some(target) = target {
                    state.query_database_targets.insert(tab, target);
                }
                state.sql.focus();
                tx.focus("sql-editor-scroll", tx.by_keys());
            }),
        );
    }

    actions.main.push(
        request.action(t("main.ctx.queryHistory"), move |state, request, _| {
            let Some((database, _)) = target_parts(request.target) else {
                return;
            };
            open_query_history(state, query_target(state, &database).flatten());
        }),
    );

    if let (Some(target), Some(connection_name)) = (file_target, file_name) {
        actions.main.push(
            request.action(t("common.executeSqlFile"), move |state, request, tx| {
                if state.desktop.read_native_safe_mode() != Ok(false) {
                    return;
                }
                let Some(actual) = crate::app::native_workspace_sql_file::target(
                    state,
                    &target.connection_id,
                    &target.database,
                ) else {
                    return;
                };
                if actual != target {
                    return;
                }
                crate::app::native_workspace_sql_file::open(
                    state,
                    tx,
                    &actual,
                    connection_name.clone(),
                    request.opener,
                );
            }),
        );
    }

    let migration_lease = request.lease.clone();
    actions.migration = super::super::migration_menu::items(state, move |state| {
        let request = consume_current(state, &migration_lease)?;
        let (database, schema) = target_parts(request.target)?;
        Some(crate::native_transfer_state::MigrationSource {
            connection: state.desktop_connection.clone()?,
            database,
            schema,
        })
    });
    actions
}

pub(super) fn mount(request: &Request, dark: bool, layer: &mut Vec<El>, actions: Actions) {
    let key = match request.target {
        Target::Database(_) => "navigator-sqlite-database",
        Target::Schema { .. } => "navigator-sqlite-schema",
        Target::Table(_) => return,
    };
    let mut menu = request.menu(key).items(actions.main);
    for group in [actions.migration, actions.backup] {
        if !group.is_empty() {
            menu = menu.separator().items(group);
        }
    }
    for item in [actions.close, actions.drop_object].into_iter().flatten() {
        menu = menu.separator().item(item);
    }
    let _ = menu.build(kit(dark), layer);
}
