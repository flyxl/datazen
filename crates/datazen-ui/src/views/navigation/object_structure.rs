//! Exact, read-only table actions for mounted Native navigator leaves.
use std::rc::Rc;

use datazen_ui_api::{
    build_safe_table_sql_template, native_sql_close::Owner, DatabaseRegistry,
    NativeStructureTarget, TableContext, TableSqlActionKind,
};
use rune::{El, PointerPress, Tx};

use crate::{
    i18n::t,
    state_def::AppState,
    types::{Section, TableView},
    ui::{
        kit::kit,
        menu::{context_menu, Item},
    },
};

use crate::views::navigator::native_batch_export::{self as batch, Scope as BatchScope};

mod database_context_menu;
mod relation_actions;
mod schema_actions;
mod schema_context_menu;
mod tree_menu;
pub(crate) use relation_actions::{
    live_relation_attachment, open_sql_draft, poll, query_target, PendingAction,
};
pub(crate) use schema_actions::{bind_schema, live_schema_attachment};

const KEY: &str = "navigator-table-structure";

pub(crate) struct Request {
    target: Target,
    owner: Authority,
    point: PointerPress,
    lease: Rc<()>,
    opener: String,
    sql_open: bool,
}

#[derive(Clone, PartialEq, Eq)]
enum Authority {
    Live(String),
    Sqlite(Owner),
}

enum Target {
    Table(NativeStructureTarget),
    Database(String),
    Schema { database: String, schema: String },
}

/// Catalog authority shared with the ER entry. It is deliberately independent
/// of the caller's mounted surface and never falls back to a default schema.
pub(crate) fn sqlite_table_target(
    state: &AppState,
    database: &str,
    schema: &str,
    table: &str,
) -> Option<NativeStructureTarget> {
    if table.is_empty() || table.trim() != table || database.is_empty() || database != schema {
        return None;
    }
    let connection = state.desktop_connection.as_ref()?;
    let session = state.navigator_value_search_session_generation?;
    let mut profiles = state
        .desktop_connections
        .as_ref()?
        .iter()
        .filter(|p| &p.id == connection);
    if !profiles.next()?.engine.eq_ignore_ascii_case("sqlite") || profiles.next().is_some() {
        return None;
    }
    let mut found = false;
    for db in &state.desktop_catalog.as_ref()?.databases {
        for candidate in &db.schemas {
            if candidate.views.iter().any(|name| name == table) {
                return None;
            }
            for name in &candidate.tables {
                if name == table {
                    if found || db.name != database || candidate.name != schema {
                        return None;
                    }
                    found = true;
                }
            }
        }
    }
    found.then(|| NativeStructureTarget {
        connection: connection.clone(),
        session,
        database: database.into(),
        schema: schema.into(),
        table: table.into(),
    })
}

pub(super) fn table_text_matches(ancestor_matches: bool, table: &str, filter: &str) -> bool {
    ancestor_matches || table.to_lowercase().contains(filter)
}

pub(super) fn branch_is_collapsed(state: &AppState, path: &str, filter: &str) -> bool {
    filter.is_empty() && state.collapsed.contains(path)
}

fn relation_category(
    state: &AppState,
    database: &str,
    schema: &str,
    table: &str,
) -> Option<&'static str> {
    let mut namespaces = state
        .desktop_catalog
        .as_ref()?
        .databases
        .iter()
        .filter(|candidate| candidate.name == database)
        .flat_map(|candidate| &candidate.schemas)
        .filter(|candidate| candidate.name == schema);
    let namespace = namespaces.next()?;
    if namespaces.next().is_some() {
        return None;
    }
    match (
        namespace.tables.iter().any(|name| name == table),
        namespace.views.iter().any(|name| name == table),
    ) {
        (true, false) => Some("tables"),
        (false, true) => Some("views"),
        _ => None,
    }
}

/// Check the same search and collapse gates the mounted tree uses.
fn table_row_visible(state: &AppState, database: &str, schema: &str, table: &str) -> bool {
    let Some(category) = relation_category(state, database, schema, table) else {
        return false;
    };
    let filter = state.navigator_filter.text.trim().to_lowercase();
    let ancestor_matches = filter.is_empty()
        || database.to_lowercase().contains(&filter)
        || schema.to_lowercase().contains(&filter);
    let Some(connection) = &state.desktop_connection else {
        return false;
    };
    let database_key = format!("{connection}::{database}");
    let schema_key = format!("{database_key}::{schema}");
    table_text_matches(ancestor_matches, table, &filter)
        && !branch_is_collapsed(state, &database_key, &filter)
        && !branch_is_collapsed(state, &schema_key, &filter)
        && !branch_is_collapsed(state, &format!("{schema_key}::{category}"), &filter)
}

fn target(
    state: &AppState,
    database: &str,
    schema: &str,
    table: &str,
) -> Option<(NativeStructureTarget, Authority)> {
    if !table_row_visible(state, database, schema, table)
        || !super::saved_object_filter::may_open_rendered_leaf(state, database, schema, table)
        || state.active != Section::Workspace
        || state.native_kv.is_some()
        || state.connect_loading.is_some()
        || state.sql_close_request.is_some()
        || state.commit_loading.is_some()
        || state.grid.is_editing()
        || state.grid.dirty_cells() != 0
        || state.edit_preview.blocks_session_close()
        || state.running_close_request.is_some()
        || state.sql.composition().is_some()
    {
        return None;
    }
    if let Some(attachment) = state
        .navigator_objects
        .current(state)
        .filter(|owner| owner.relation_reads)
    {
        let target = NativeStructureTarget {
            connection: attachment.connection.clone(),
            session: attachment.generation,
            database: database.to_owned(),
            schema: schema.to_owned(),
            table: table.to_owned(),
        };
        return target
            .is_present_in(state.desktop_catalog.as_ref()?)
            .then(|| (target, Authority::Live(attachment.attachment_token.clone())));
    }
    let target = sqlite_table_target(state, database, schema, table)?;
    let owner = state.desktop.native_sql_close_owner()?;
    (owner.connection_id == target.connection && owner.session_generation == target.session)
        .then_some((target, Authority::Sqlite(owner)))
}

pub(crate) fn bind(
    state: &AppState,
    database: &str,
    schema: &str,
    table: &str,
    row: El,
    opener: &str,
) -> El {
    let Some((shown, owner)) = target(state, database, schema, table) else {
        return batch::bind(
            state,
            row,
            BatchScope {
                database: database.to_owned(),
                schema: Some(schema.to_owned()),
                table: Some(table.to_owned()),
            },
            opener,
        );
    };
    let opener = opener.to_owned();
    row.on_secondary_press(move |state: &mut AppState, point, _| {
        if target(state, &shown.database, &shown.schema, &shown.table)
            .as_ref()
            .is_none_or(|(current, lease)| current != &shown || lease != &owner)
        {
            return;
        }
        state.navigator_connection_menu = None;
        state.navigator_table_structure_menu = Some(Request {
            target: Target::Table(shown.clone()),
            owner: owner.clone(),
            point,
            lease: Rc::new(()),
            opener: opener.clone(),
            sql_open: false,
        });
    })
}

fn database_owner(state: &AppState, database: &str) -> Option<Owner> {
    if database != "main" || !state.has_query_shortcut_context()
        || super::saved_object_filter::projection(state)
            .is_some_and(|prefs| !datazen_ui_api::should_show_database(database, prefs))
        || !state.navigator_filter.text.trim().is_empty()
        || state.native_kv.is_some() || state.connect_loading.is_some()
        || state.sql_close_request.is_some() || super::saved_delete::in_flight(state)
        || state.connection_dialog_open || state.import_dialog_open
        || state.running_close_request.is_some() || state.query_database_picker_tab.is_some()
        || state.native_object_search_is_current() || state.navigator_value_search_is_current()
        || state.active_cell_preview().is_some() || state.sql.composition().is_some()
        // The stock SQLite single-database helper must reuse the exact
        // attachment, not infer a target from any independently selected tab.
        || state.desktop.native_query_database_context().is_some()
    {
        return None;
    }
    let connection = state.desktop_connection.as_ref()?;
    let session = state.navigator_value_search_session_generation?;
    let profiles = state.desktop_connections.as_ref()?;
    let mut matching = profiles.iter().filter(|p| &p.id == connection);
    if !matching.next()?.engine.eq_ignore_ascii_case("sqlite") || matching.next().is_some() {
        return None;
    }
    let [only] = state.desktop_catalog.as_ref()?.databases.as_slice() else {
        return None;
    };
    if only.name != database {
        return None;
    }
    let owner = state.desktop.native_sql_close_owner()?;
    (&owner.connection_id == connection && owner.session_generation == session).then_some(owner)
}

pub(crate) fn live_database_attachment(
    state: &AppState,
    database: &str,
) -> Option<datazen_ui_api::native_navigator_objects::Attachment> {
    if state.active != Section::Workspace
        || state.native_kv.is_some()
        || state.connect_loading.is_some()
        || state.sql_close_request.is_some()
        || state.running_close_request.is_some()
        || state.sql.composition().is_some()
        || state.grid.is_editing()
        || state.grid.dirty_cells() != 0
        || state.edit_preview.blocks_session_close()
    {
        return None;
    }
    let attachment = state.navigator_objects.current(state)?.clone();
    let target = state.desktop.native_query_tool_target()?;
    let catalog = state.desktop_catalog.as_ref()?;
    (attachment.relation_reads
        && attachment
            .object_databases
            .iter()
            .any(|name| name == database)
        && target.live_generation == attachment.generation
        && target.current.connection_id == attachment.connection
        && target.current.database == database
        && target.engine.eq_ignore_ascii_case(&attachment.engine)
        && !target.connection_read_only
        && catalog
            .databases
            .iter()
            .filter(|entry| entry.name == database)
            .count()
            == 1)
        .then_some(attachment)
}

/// A database context row may drop any database from the live connection's
/// captured catalog. The command runs through the exact open session, while
/// `database` remains the distinct destructive target.
pub(crate) fn live_database_drop_attachment(
    state: &AppState,
    database: &str,
) -> Option<datazen_ui_api::native_navigator_objects::Attachment> {
    if state.active != Section::Workspace
        || state.native_kv.is_some()
        || state.connect_loading.is_some()
        || state.sql_close_request.is_some()
        || state.running_close_request.is_some()
        || state.sql.composition().is_some()
        || state.grid.is_editing()
        || state.grid.dirty_cells() != 0
        || state.edit_preview.blocks_session_close()
        || state.native_query.is_some()
        || state.query_loading.is_some()
        || state.commit_loading.is_some()
    {
        return None;
    }
    let attachment = state.navigator_objects.current(state)?.clone();
    let target = state.desktop.native_query_tool_target()?;
    let catalog = state.desktop_catalog.as_ref()?;
    (attachment.relation_reads
        && target.live_generation == attachment.generation
        && target.current.connection_id == attachment.connection
        && target.engine.eq_ignore_ascii_case(&attachment.engine)
        && !target.connection_read_only
        && catalog
            .databases
            .iter()
            .filter(|entry| entry.name == database)
            .count()
            == 1)
        .then_some(attachment)
}

fn database_menu_authority(state: &AppState, database: &str) -> Option<Authority> {
    database_owner(state, database)
        .map(Authority::Sqlite)
        .or_else(|| {
            live_database_attachment(state, database)
                .map(|attachment| Authority::Live(attachment.attachment_token))
        })
        .or_else(|| {
            let attachment = live_database_drop_attachment(state, database)?;
            let target = state.desktop.native_query_tool_target()?;
            state
                .desktop
                .supports_native_drop_database(&target, database)
                .then_some(Authority::Live(attachment.attachment_token))
        })
}

pub(crate) fn bind_database(state: &AppState, database: &str, row: El, opener: &str) -> El {
    let Some(owner) = database_menu_authority(state, database) else {
        return batch::bind(
            state,
            row,
            BatchScope {
                database: database.to_owned(),
                schema: None,
                table: None,
            },
            opener,
        );
    };
    let database = database.to_owned();
    let opener = opener.to_owned();
    row.on_secondary_press(move |state: &mut AppState, point, _| {
        let current_owner = database_menu_authority(state, &database);
        if current_owner.as_ref() != Some(&owner) {
            return;
        }
        state.navigator_connection_menu = None;
        state.navigator_table_structure_menu = Some(Request {
            target: Target::Database(database.clone()),
            owner: owner.clone(),
            point,
            lease: Rc::new(()),
            opener: opener.clone(),
            sql_open: false,
        });
    })
}

fn current(state: &AppState, request: &Request) -> bool {
    match &request.target {
        Target::Table(shown) => target(state, &shown.database, &shown.schema, &shown.table)
            .as_ref()
            .is_some_and(|(target, owner)| target == shown && owner == &request.owner),
        Target::Database(database) => {
            database_menu_authority(state, database).as_ref() == Some(&request.owner)
        }
        Target::Schema { database, schema } => {
            schema_actions::owner(state, database, schema).as_ref() == Some(&request.owner)
        }
    }
}

pub(crate) fn active(state: &AppState) -> bool {
    state
        .navigator_table_structure_menu
        .as_ref()
        .is_some_and(|request| current(state, request))
}

pub(crate) fn retire_stale(state: &mut AppState) -> bool {
    if state.navigator_table_structure_menu.is_some() && !active(state) {
        state.navigator_table_structure_menu = None;
        return true;
    }
    false
}

fn consume(state: &mut AppState, lease: &Rc<()>) -> Option<Request> {
    if state
        .navigator_table_structure_menu
        .as_ref()
        .is_some_and(|request| Rc::ptr_eq(&request.lease, lease))
    {
        state.navigator_table_structure_menu.take()
    } else {
        None
    }
}

fn open(state: &mut AppState, lease: &Rc<()>, view: TableView) {
    let Some(request) = consume(state, lease) else {
        return;
    };
    if !current(state, &request) {
        return;
    }
    // Both actions use only the existing qualified bound route. It submits
    // scoped rows and structure with the same owner; never a bare table.
    let Target::Table(target) = request.target else {
        return;
    };
    state.navigator_relation_action = None;
    let database = target.database.clone();
    if state.open_bound_table_tab(target).is_some() {
        state.set_navigator_search_database(&database);
        state.table_view = view;
    }
}

fn table_draft_target<'a>(
    state: &AppState,
    request: &'a Request,
) -> Option<&'a NativeStructureTarget> {
    let Target::Table(target) = &request.target else {
        return None;
    };
    let Authority::Sqlite(owner) = &request.owner else {
        return None;
    };
    // Same single-database query scope as the database-row command. Do
    // not borrow the active worksheet's independent database selection.
    (target.schema == "main"
        && database_owner(state, &target.database).as_ref() == Some(owner)
        && current(state, request))
    .then_some(target)
}

fn open_table_draft(state: &mut AppState, tx: &mut Tx, lease: &Rc<()>) {
    let Some(request) = consume(state, lease) else {
        return;
    };
    let Some(target) = table_draft_target(state, &request) else {
        return;
    };
    let Authority::Sqlite(owner) = &request.owner else {
        return;
    };
    let context = TableContext {
        connection_id: target.connection.clone(),
        db_session_id: owner.host_token.clone(),
        database_type: "sqlite".into(),
        database: target.database.clone(),
        schema: Some(target.schema.clone()),
        table_name: target.table.clone(),
    };
    // SQLite uses the API's ANSI double-quote fallback. Use its shared SELECT
    // draft builder with the exact names, not a second parser/quoting policy.
    let Some(sql) = build_safe_table_sql_template(
        &context,
        TableSqlActionKind::Select,
        &DatabaseRegistry::default(),
    ) else {
        return;
    };
    if state.open_query_tab("Query").is_some() {
        state.sql = crate::sql_editor::SqlEditor::from_doc(sql);
        state.sql.focus();
        tx.focus("sql-editor-scroll", tx.by_keys());
    }
}

fn batch_item(state: &AppState, request: &Request) -> Option<Item<AppState>> {
    if let Target::Table(target) = &request.target {
        if !batch::single::available(state, target) {
            return None;
        }
        let lease = request.lease.clone();
        return Some(
            Item::new(t("common.exportData"))
                .icon(&crate::icons::ICON_DOWNLOAD)
                .on_select_tx(move |state, tx| {
                    let Some(request) =
                        consume(state, &lease).filter(|request| current(state, request))
                    else {
                        return;
                    };
                    if let Target::Table(target) = request.target {
                        batch::single::open(state, target, request.opener, tx);
                    }
                }),
        );
    }
    let scope = match &request.target {
        Target::Database(database) => BatchScope {
            database: database.clone(),
            schema: None,
            table: None,
        },
        Target::Schema { database, schema } => BatchScope {
            database: database.clone(),
            schema: Some(schema.clone()),
            table: None,
        },
        Target::Table(_) => return None,
    };
    if !batch::available(state, &scope) {
        return None;
    }
    let lease = request.lease.clone();
    Some(
        Item::new(batch::menu_label()).on_select_tx(move |state, tx| {
            if let Some(request) = consume(state, &lease).filter(|request| current(state, request))
            {
                batch::open(state, scope.clone(), &request.opener, tx);
            }
        }),
    )
}

fn create_table_item(state: &AppState, request: &Request) -> Option<Item<AppState>> {
    let (database, schema) = match &request.target {
        Target::Database(database) => (database.as_str(), None),
        Target::Schema { database, schema } => (database.as_str(), Some(schema.as_str())),
        Target::Table(_) => return None,
    };
    if !crate::native_create_table::navigator_available(state, database, schema) {
        return None;
    }
    let lease = request.lease.clone();
    Some(Item::new(t("common.newTable")).on_select(move |state| {
        let Some(request) = consume(state, &lease).filter(|request| current(state, request)) else {
            return;
        };
        match request.target {
            Target::Database(database) => {
                crate::native_create_table::open_from_navigator(state, &database, None)
            }
            Target::Schema { database, schema } => {
                crate::native_create_table::open_from_navigator(state, &database, Some(schema))
            }
            Target::Table(_) => {}
        }
    }))
}

fn create_schema_item(state: &AppState, request: &Request) -> Option<Item<AppState>> {
    let Target::Database(database) = &request.target else {
        return None;
    };
    let Authority::Live(token) = &request.owner else {
        return None;
    };
    let attachment = live_database_attachment(state, database)?;
    if attachment.attachment_token != *token {
        return None;
    }
    let target = crate::native_admin_create::target_for(
        state,
        &attachment.connection,
        Some(database),
        crate::native_admin_create::CREATE_SCHEMA,
    )?;
    if target.live_generation != attachment.generation
        || !target.engine.eq_ignore_ascii_case(&attachment.engine)
    {
        return None;
    }
    let lease = request.lease.clone();
    Some(
        Item::new(t("common.createSchema")).on_select_tx(move |state, tx| {
            let Some(request) = consume(state, &lease).filter(|request| current(state, request))
            else {
                return;
            };
            let (Target::Database(database), Authority::Live(token)) =
                (request.target, request.owner)
            else {
                return;
            };
            let Some(attachment) = live_database_attachment(state, &database)
                .filter(|attachment| attachment.attachment_token == token)
            else {
                return;
            };
            let Some(target) = crate::native_admin_create::target_for(
                state,
                &attachment.connection,
                Some(&database),
                crate::native_admin_create::CREATE_SCHEMA,
            ) else {
                return;
            };
            crate::native_admin_create::open(
                state,
                target,
                crate::native_admin_create::CREATE_SCHEMA,
                Some(&database),
                request.opener,
                tx.by_keys() || tx.focus_visible(),
            );
        }),
    )
}

/// The existing SQLite single-database context menu binds main to its
/// exact loaded main schema. Do not guess an attached/visible default.
fn has_exact_database_er_schema(state: &AppState, database: &str) -> bool {
    database == "main"
        && state
            .desktop_catalog
            .as_ref()
            .and_then(|catalog| catalog.databases.iter().find(|db| db.name == database))
            .is_some_and(|db| {
                db.schemas
                    .iter()
                    .filter(|schema| schema.name == database)
                    .count()
                    == 1
            })
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(request) = state.navigator_table_structure_menu.as_ref() else {
        return;
    };
    if !current(state, request) {
        return;
    }
    if matches!(&request.target, Target::Schema { .. }) {
        schema_context_menu::mount(state, request, dark, layer);
        return;
    }
    if matches!(&request.target, Target::Database(_)) {
        database_context_menu::mount(state, request, dark, layer);
        return;
    }
    let data = request.lease.clone();
    let structure = request.lease.clone();
    let copy = request.lease.clone();
    let close = request.lease.clone();
    let anchor = rune::el().size(0.0, 0.0).a11y_hidden();
    let mut menu = context_menu::<AppState>(KEY, anchor, Some(request.point))
        .item(
            Item::new(t("schemaTree.openTable")).on_select(move |state| {
                open(state, &data, TableView::Data);
            }),
        )
        .item(
            Item::new(t("schemaTree.openStructure")).on_select(move |state| {
                open(state, &structure, TableView::Columns);
            }),
        );
    if matches!(request.owner, Authority::Live(_)) {
        for item in relation_actions::query_items(state, request) {
            menu = menu.item(item);
        }
    } else {
        menu = menu.separator();
    }
    menu = menu.item(
        Item::new(t("common.copyName")).on_select_tx(move |state, tx| {
            let Some(request) = consume(state, &copy) else {
                return;
            };
            if current(state, &request) {
                // The same catalog/physical owner still backs this rendered
                // row. Copy only its displayed (unqualified) table name.
                if let Target::Table(target) = request.target {
                    state.navigator_relation_action = None;
                    tx.copy(target.table);
                }
            }
        }),
    );
    if matches!(request.owner, Authority::Live(_)) {
        menu = menu.item(relation_actions::copy_ddl_item(request));
    }
    // Optional actions go last to keep the existing mounted items' positional keys
    // stable while eligibility changes under an outstanding pointer gesture.
    if table_draft_target(state, request).is_some() {
        let draft = request.lease.clone();
        menu = menu.item(
            Item::new(t("common.newQuery")).on_select_tx(move |state, tx| {
                open_table_draft(state, tx, &draft);
            }),
        );
    }
    if let Some(item) = batch_item(state, request) {
        menu = menu.item(item);
    }
    if matches!(&request.target, Target::Table(target) if crate::views::native_table_import::available(state, target))
    {
        let import = request.lease.clone();
        menu = menu.item(
            Item::new(t("common.importData")).on_select_tx(move |state, tx| {
                let Some(request) =
                    consume(state, &import).filter(|request| current(state, request))
                else {
                    return;
                };
                if let Target::Table(target) = request.target {
                    crate::views::native_table_import::open(state, target, request.opener, tx);
                }
            }),
        );
    }
    let truncate = relation_actions::truncate_item(state, request);
    let drop_action = relation_actions::drop_item(state, request);
    if truncate.is_some() || drop_action.is_some() {
        menu = menu.separator();
    }
    if let Some(item) = truncate {
        menu = menu.item(item);
    }
    if let Some(item) = drop_action {
        menu = menu.item(item);
    }
    let _ = menu
        .on_close(move |state| {
            let _ = consume(state, &close);
        })
        .build(kit(dark), layer);
}
