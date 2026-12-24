//! Native database context menu assembled from React's shared schema-tree menu port.
use std::collections::HashMap;

use datazen_ui_api::NativeQueryDatabase;
use rune::El;

use crate::{
    components::menu_bar::product_feature_enabled,
    i18n::t,
    state_def::AppState,
    ui::{
        kit::kit,
        menu::{context_menu, Item, Menu},
    },
    views::navigator::use_navigator_context_menus::deps::{
        native_menu::MenuNode,
        schema_tree_menu::{
            build_schema_tree_context_menu_items, BuildSchemaTreeMenuArgs, ProductFeatures,
            SchemaTreeContextMenuLabels, SchemaTreeMenuSlots, SchemaTreeNodeKind,
        },
    },
};

use super::{
    batch_item, consume, create_schema_item, create_table_item, current, live_database_attachment,
    live_database_drop_attachment, Authority, Request, Target,
};

type Actions = HashMap<&'static str, Item<AppState>>;

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
fn open_backup_for_target_or_focus(
    state: &mut AppState,
    tx: &mut rune::Tx,
    connection: &str,
    database: &str,
) -> bool {
    crate::app::native_backup_window::open_backup_for_target_or_focus(
        state, tx, connection, database,
    )
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
fn open_backup_for_target_or_focus(
    _state: &mut AppState,
    _tx: &mut rune::Tx,
    _connection: &str,
    _database: &str,
) -> bool {
    false
}

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
fn open_restore_for_target_or_focus(
    state: &mut AppState,
    tx: &mut rune::Tx,
    connection: &str,
    database: &str,
) -> bool {
    crate::app::native_backup_window::open_restore_for_target_or_focus(
        state, tx, connection, database,
    )
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
fn open_restore_for_target_or_focus(
    _state: &mut AppState,
    _tx: &mut rune::Tx,
    _connection: &str,
    _database: &str,
) -> bool {
    false
}

fn labels() -> SchemaTreeContextMenuLabels {
    SchemaTreeContextMenuLabels {
        refresh: t("connWin.refresh").to_owned(),
        new_query: t("common.newQuery").to_owned(),
        query_history: t("main.ctx.queryHistory").to_owned(),
        copy_database_name: t("schemaTree.copyDatabaseName").to_owned(),
        batch_export: t("batchExport.title").to_owned() + "…",
        new_table: t("common.newTable").to_owned(),
        drop_database: t("schemaTree.dropDatabase").to_owned(),
        close_database_connection: t("schemaTree.closeDatabaseConnection").to_owned(),
        view_er_diagram: t("schemaTree.viewErDiagram").to_owned(),
        create_schema: t("common.createSchema").to_owned(),
        execute_sql_file: t("common.executeSqlFile").to_owned(),
        data_transfer: t("common.dataTransfer").to_owned(),
        compare_schema: t("schemaTree.compareSchema").to_owned(),
        compare_data: t("schemaTree.compareData").to_owned(),
        backup: t("common.backupDatabase").to_owned(),
        restore: t("common.restoreDatabase").to_owned(),
        ..Default::default()
    }
}

fn append_nodes(
    mut menu: Menu<AppState>,
    nodes: Vec<MenuNode<()>>,
    actions: &mut Actions,
) -> Menu<AppState> {
    let mut has_item = false;
    for node in nodes {
        match node {
            MenuNode::Item { id, .. } => {
                if let Some(item) = actions.remove(id.as_str()) {
                    menu = menu.item(item);
                    has_item = true;
                }
            }
            MenuNode::Separator if has_item => menu = menu.separator(),
            MenuNode::Separator | MenuNode::Submenu { .. } => {}
        }
    }
    menu
}

fn menu_features(state: &AppState) -> ProductFeatures {
    let supported = super::super::migration_menu::available(state);
    ProductFeatures {
        data_transfer: supported && product_feature_enabled("dataTransfer"),
        schema_diff: supported && product_feature_enabled("schemaDiff"),
        data_sync: supported && product_feature_enabled("dataSync"),
    }
}

fn query_target(state: &AppState, database: &str) -> Option<Option<NativeQueryDatabase>> {
    super::schema_context_menu::query_target(state, database)
}

fn er_schema(state: &AppState, request: &Request, database: &str) -> Option<String> {
    match &request.owner {
        Authority::Sqlite(_) if super::has_exact_database_er_schema(state, database) => {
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
            let Some(request) = consume(state, &lease).filter(|request| current(state, request))
            else {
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
            crate::native_drop_database::open(
                state,
                target.clone(),
                database.clone(),
                token.clone(),
                opener.clone(),
                tx.by_keys() || tx.focus_visible(),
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
        Authority::Sqlite(owner) => {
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
            let Some(request) = consume(state, &lease).filter(|request| current(state, request))
            else {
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
    let labels = labels();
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
    let file_target = if read_only || safe_mode || !target_is_current {
        None
    } else {
        state
            .desktop_connection
            .as_deref()
            .and_then(|id| crate::app::native_workspace_sql_file::target(state, id, database))
    };
    let file_name = file_target.as_ref().and_then(|target| {
        state
            .desktop_connections
            .as_ref()?
            .iter()
            .find(|profile| profile.id == target.connection_id)
            .map(|profile| profile.name.clone())
    });
    let er_schema = er_schema(state, request, database);
    let batch = batch_item(state, request);
    let new_table = create_table_item(state, request);
    let create_schema = create_schema_item(state, request);
    let close_database = close_database_item(state, request);
    let backup_supported = target_is_current && state.supports_tools_backup();
    let restore_supported = target_is_current && state.desktop.supports_native_restore();
    let features = menu_features(state);
    let drop_database = drop_item(state, request);

    let mut handlers = SchemaTreeMenuSlots::empty();
    handlers.on_refresh = Some(());
    handlers.on_new_query = query_context.as_ref().map(|_| ());
    handlers.on_query_history = Some(());
    handlers.on_execute_sql_file = file_target.as_ref().and(file_name.as_ref()).map(|_| ());
    handlers.on_copy_database_name = Some(());
    handlers.on_view_er_diagram = er_schema.as_ref().map(|_| ());
    handlers.on_batch_export = batch.as_ref().map(|_| ());
    handlers.on_new_table = new_table.as_ref().map(|_| ());
    handlers.on_create_schema = create_schema.as_ref().map(|_| ());
    handlers.on_data_transfer = features.data_transfer.then_some(());
    handlers.on_compare_schema = features.schema_diff.then_some(());
    handlers.on_compare_data = features.data_sync.then_some(());
    handlers.on_backup = backup_supported.then_some(());
    handlers.on_restore = restore_supported.then_some(());
    handlers.on_close_database = close_database.as_ref().map(|_| ());
    handlers.on_drop_database = drop_database.as_ref().map(|_| ());

    let nodes = build_schema_tree_context_menu_items(BuildSchemaTreeMenuArgs {
        kind: SchemaTreeNodeKind::Database,
        labels: &labels,
        handlers,
        read_only,
        safe_mode,
        show_open_structure: false,
        show_er_focus: false,
        show_export: None,
        show_batch_export: Some(batch.is_some()),
        show_new_table: true,
        category_id: None,
        features,
    });

    let mut actions = Actions::new();
    let refresh_lease = request.lease.clone();
    actions.insert(
        "refresh",
        Item::new(labels.refresh.clone()).on_select(move |state| {
            let Some(request) = consume(state, &refresh_lease) else {
                return;
            };
            if current(state, &request) {
                state.refresh_catalog();
            }
        }),
    );
    if query_context.is_some() {
        let query_lease = request.lease.clone();
        actions.insert(
            "new-query",
            Item::new(labels.new_query.clone()).on_select_tx(move |state, tx| {
                let Some(request) =
                    consume(state, &query_lease).filter(|request| current(state, request))
                else {
                    return;
                };
                let Target::Database(database) = request.target else {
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

    let history_lease = request.lease.clone();
    actions.insert(
        "query-history",
        Item::new(labels.query_history.clone()).on_select(move |state| {
            let Some(request) =
                consume(state, &history_lease).filter(|request| current(state, request))
            else {
                return;
            };
            let Target::Database(database) = request.target else {
                return;
            };
            super::schema_context_menu::open_query_history(
                state,
                query_target(state, &database).flatten(),
            );
        }),
    );

    let copy_lease = request.lease.clone();
    actions.insert(
        "copy-database-name",
        Item::new(labels.copy_database_name.clone()).on_select_tx(move |state, tx| {
            let Some(request) = consume(state, &copy_lease) else {
                return;
            };
            if current(state, &request) {
                if let Target::Database(database) = request.target {
                    tx.copy(database);
                }
            }
        }),
    );

    if let (Some(target), Some(connection_name)) = (file_target, file_name) {
        let file_lease = request.lease.clone();
        actions.insert(
            "execute-sql-file",
            Item::new(labels.execute_sql_file.clone()).on_select_tx(move |state, tx| {
                let Some(request) =
                    consume(state, &file_lease).filter(|request| current(state, request))
                else {
                    return;
                };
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

    if let Some(schema) = er_schema {
        let er_lease = request.lease.clone();
        let database = database.clone();
        actions.insert(
            "view-er-diagram",
            Item::new(labels.view_er_diagram.clone()).on_select_tx(move |state, tx| {
                let Some(request) =
                    consume(state, &er_lease).filter(|request| current(state, request))
                else {
                    return;
                };
                let Target::Database(current_database) = request.target else {
                    return;
                };
                if current_database != database {
                    return;
                }
                let id = match request.owner {
                    Authority::Sqlite(owner) => {
                        state.open_sqlite_database_er_tab(&current_database, owner, request.opener)
                    }
                    Authority::Live(token) => live_database_attachment(state, &current_database)
                        .filter(|attachment| attachment.attachment_token == token)
                        .and_then(|_| {
                            state.open_navigator_schema_er_tab(
                                current_database,
                                schema.clone(),
                                request.opener,
                            )
                        }),
                };
                if let Some(id) = id {
                    tx.scroll_into_view_in("tab-strip", format!("tab-{id}"));
                    tx.focus(format!("tab-close-{id}"), tx.by_keys());
                }
            }),
        );
    }

    if let Some(item) = batch {
        actions.insert("batch-export", item);
    }
    if let Some(item) = new_table {
        actions.insert("new-table", item);
    }
    if let Some(item) = create_schema {
        actions.insert("create-schema", item);
    }
    if let Some(item) = close_database {
        actions.insert("close-database-connection", item);
    }

    let migration_lease = request.lease.clone();
    let migration_items = super::super::migration_menu::items(state, move |state| {
        let request = consume(state, &migration_lease).filter(|request| current(state, request))?;
        let Target::Database(database) = request.target else {
            return None;
        };
        Some(crate::native_transfer_state::MigrationSource {
            connection: state.desktop_connection.clone()?,
            database,
            schema: None,
        })
    });
    let mut migration_ids = Vec::new();
    if features.data_transfer {
        migration_ids.push("data-transfer");
    }
    if features.schema_diff {
        migration_ids.push("compare-schema");
    }
    if features.data_sync {
        migration_ids.push("compare-data");
    }
    for (id, item) in migration_ids.into_iter().zip(migration_items) {
        actions.insert(id, item);
    }

    if backup_supported {
        let backup_lease = request.lease.clone();
        let database = database.clone();
        actions.insert(
            "backup",
            Item::new(labels.backup.clone()).on_select_tx(move |state, tx| {
                let Some(request) =
                    consume(state, &backup_lease).filter(|request| current(state, request))
                else {
                    return;
                };
                let (Target::Database(current_database), Authority::Live(token)) =
                    (request.target, request.owner)
                else {
                    return;
                };
                if current_database != database
                    || live_database_attachment(state, &database)
                        .is_none_or(|attachment| attachment.attachment_token != token)
                {
                    return;
                }
                let Some(connection) = state.desktop_connection.clone() else {
                    return;
                };
                open_backup_for_target_or_focus(state, tx, &connection, &database);
            }),
        );
    }
    if restore_supported {
        let restore_lease = request.lease.clone();
        let database = database.clone();
        actions.insert(
            "restore",
            Item::new(labels.restore.clone()).on_select_tx(move |state, tx| {
                let Some(request) =
                    consume(state, &restore_lease).filter(|request| current(state, request))
                else {
                    return;
                };
                let (Target::Database(current_database), Authority::Live(token)) =
                    (request.target, request.owner)
                else {
                    return;
                };
                if current_database != database
                    || live_database_attachment(state, &database)
                        .is_none_or(|attachment| attachment.attachment_token != token)
                {
                    return;
                }
                let Some(connection) = state.desktop_connection.clone() else {
                    return;
                };
                open_restore_for_target_or_focus(state, tx, &connection, &database);
            }),
        );
    }

    if let Some(item) = drop_database {
        actions.insert("drop-database", item);
    }

    let close_lease = request.lease.clone();
    let anchor = rune::el().size(0.0, 0.0).a11y_hidden();
    let menu = context_menu::<AppState>("navigator-sqlite-database", anchor, Some(request.point));
    let menu = append_nodes(menu, nodes, &mut actions);
    let _ = menu
        .on_close(move |state| {
            let _ = consume(state, &close_lease);
        })
        .build(kit(dark), layer);
}
