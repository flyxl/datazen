//! Schema context actions shared by SQLite and live SQL navigator rows.

use super::{
    batch, branch_is_collapsed, consume, current, database_owner, Authority, Request, Target,
};
use crate::{i18n::t, state_def::AppState, ui::menu::Item};
use datazen_ui_api::native_navigator_objects::Attachment;
use rune::El;
use std::rc::Rc;

pub(crate) fn live_schema_attachment(
    state: &AppState,
    database: &str,
    schema: &str,
) -> Option<Attachment> {
    if state.active != crate::types::Section::Workspace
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
    let mut database_nodes = catalog
        .databases
        .iter()
        .filter(|entry| entry.name == database);
    let database_node = database_nodes.next()?;
    if database_nodes.next().is_some() {
        return None;
    }
    (target.live_generation == attachment.generation
        && target.current.connection_id == attachment.connection
        && target.engine.eq_ignore_ascii_case(&attachment.engine)
        && database_node
            .schemas
            .iter()
            .filter(|entry| entry.name == schema)
            .count()
            == 1)
        .then_some(attachment)
}

pub(super) fn owner(state: &AppState, database: &str, schema: &str) -> Option<Authority> {
    if schema.trim().is_empty()
        || super::super::saved_object_filter::projection(state)
            .is_some_and(|prefs| !datazen_ui_api::should_show_schema(schema, prefs))
    {
        return None;
    }
    if let Some(attachment) = live_schema_attachment(state, database, schema) {
        if branch_is_collapsed(state, &format!("{}::{database}", attachment.connection), "") {
            return None;
        }
        return Some(Authority::Live(attachment.attachment_token));
    }
    let owner = database_owner(state, database)?;
    if branch_is_collapsed(state, &format!("{}::{database}", owner.connection_id), "") {
        return None;
    }
    let catalog = state.desktop_catalog.as_ref()?;
    let mut database_nodes = catalog
        .databases
        .iter()
        .filter(|entry| entry.name == database);
    let database_node = database_nodes.next()?;
    if database_nodes.next().is_some() {
        return None;
    }
    (database_node
        .schemas
        .iter()
        .filter(|entry| entry.name == schema)
        .count()
        == 1)
        .then_some(Authority::Sqlite(owner))
}

pub(crate) fn bind_schema(
    state: &AppState,
    database: &str,
    schema: &str,
    row: El,
    opener: &str,
) -> El {
    let Some(expected_owner) = owner(state, database, schema) else {
        return batch::bind(
            state,
            row,
            super::BatchScope {
                database: database.to_owned(),
                schema: Some(schema.to_owned()),
                table: None,
            },
            opener,
        );
    };
    let (database, schema) = (database.to_owned(), schema.to_owned());
    let opener = opener.to_owned();
    row.on_secondary_press(move |state: &mut AppState, point, _| {
        if owner(state, &database, &schema).as_ref() != Some(&expected_owner) {
            return;
        }
        state.navigator_connection_menu = None;
        state.navigator_table_structure_menu = Some(Request {
            target: Target::Schema {
                database: database.clone(),
                schema: schema.clone(),
            },
            owner: expected_owner.clone(),
            point,
            lease: Rc::new(()),
            opener: opener.clone(),
            sql_open: false,
        });
    })
}

pub(crate) fn drop_item(state: &AppState, request: &Request) -> Option<Item<AppState>> {
    let (Target::Schema { database, schema }, Authority::Live(attachment_token)) =
        (&request.target, &request.owner)
    else {
        return None;
    };
    let target = state.desktop.native_query_tool_target()?;
    let attachment = live_schema_attachment(state, database, schema)?;
    if attachment.attachment_token != *attachment_token
        || !state
            .desktop
            .supports_native_drop_schema(&target, database, schema)
    {
        return None;
    }

    // Reuse the React schema menu port as the source of the item's id, label,
    // read-only gate, and placement after the non-destructive actions.
    let labels = crate::views::navigator::use_navigator_context_menus::deps::schema_tree_menu::SchemaTreeContextMenuLabels {
        drop_schema: t("schemaTree.dropSchema").to_owned(),
        ..Default::default()
    };
    let mut handlers = crate::views::navigator::use_navigator_context_menus::deps::schema_tree_menu::SchemaTreeMenuSlots::empty();
    handlers.on_drop_schema = Some(());
    let entries = crate::views::navigator::use_navigator_context_menus::deps::schema_tree_menu::build_schema_tree_context_menu_items(
        crate::views::navigator::use_navigator_context_menus::deps::schema_tree_menu::BuildSchemaTreeMenuArgs {
            kind: crate::views::navigator::use_navigator_context_menus::deps::schema_tree_menu::SchemaTreeNodeKind::Schema,
            labels: &labels,
            handlers,
            read_only: false,
            safe_mode: false,
            show_open_structure: false,
            show_er_focus: false,
            show_export: None,
            show_batch_export: None,
            show_new_table: false,
            category_id: None,
            features: Default::default(),
        },
    );
    let label = entries.into_iter().find_map(|entry| {
        match entry {
        crate::views::navigator::use_navigator_context_menus::deps::native_menu::MenuNode::Item {
            id,
            label,
            ..
        } if id == "drop-schema" => Some(label),
        _ => None,
    }
    })?;

    let (database, schema, attachment_token, opener, lease) = (
        database.clone(),
        schema.clone(),
        attachment_token.clone(),
        request.opener.clone(),
        request.lease.clone(),
    );
    Some(Item::new(label).on_select_tx(move |state: &mut AppState, tx| {
        let Some(request) = consume(state, &lease).filter(|request| current(state, request)) else {
            return;
        };
        if request.owner != Authority::Live(attachment_token.clone())
            || !matches!(&request.target, Target::Schema { database: current_db, schema: current_schema }
                if current_db == &database && current_schema == &schema)
        {
            return;
        }
        let Some(target) = state
            .desktop
            .native_query_tool_target()
            .filter(|current| current == &target)
        else {
            return;
        };
        crate::native_drop_schema::open(
            state,
            target,
            database.clone(),
            schema.clone(),
            attachment_token.clone(),
            opener.clone(),
            tx.by_keys() || tx.focus_visible(),
            tx,
        );
    }))
}
