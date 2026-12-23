use std::rc::Rc;

use datazen_ui_api::{
    build_safe_table_sql_template, generate_table_sql_with_fallbacks,
    native_navigator_objects::{Attachment, Operation, Pending, Reply},
    DatabaseRegistry, DatabaseTypeMeta, GenerateFallbackOptions, GeneratedSqlType,
    NativeQueryDatabase, NativeRelationKind, NativeStructureTarget, TableContext,
    TableSqlActionKind,
};
use rune::Tx;

use super::{consume, current, Authority, Request, Target};
use crate::views::navigator::native_objects;
use crate::{
    i18n::t,
    types::Section,
    ui::menu::{Entry, Item},
    AppState,
};

#[derive(Clone, Copy)]
enum Action {
    Generate(GeneratedSqlType),
    DraftDdl,
    CopyDdl,
}

pub(crate) struct PendingAction {
    target: NativeStructureTarget,
    owner: Attachment,
    source_tab: Option<u32>,
    reply: Pending,
    action: Action,
    by_keys: bool,
}

fn relation_registry(owner: &Attachment) -> DatabaseRegistry {
    let mut registry = DatabaseRegistry::default();
    registry.register_metas(vec![(
        owner.engine.clone(),
        DatabaseTypeMeta {
            quote_char: owner.quote_char.to_string(),
            ..Default::default()
        },
    )]);
    registry
}

pub(crate) fn query_target(
    state: &AppState,
    owner: &Attachment,
    database: &str,
) -> Option<Option<NativeQueryDatabase>> {
    if let Some(mut context) = state.desktop.native_query_database_context() {
        if context.current.connection_id != owner.connection
            || !context.choices.iter().any(|choice| choice == database)
        {
            return None;
        }
        context.current.database = database.to_owned();
        return Some(Some(context.current));
    }
    (owner.default_database.as_deref() == Some(database)).then_some(None)
}

pub(super) fn query_items(state: &AppState, request: &Request) -> Vec<Item<AppState>> {
    let Target::Table(relation) = &request.target else {
        return Vec::new();
    };
    let Some(owner) = state.navigator_objects.current(state) else {
        return Vec::new();
    };
    if query_target(state, owner, &relation.database).is_none() {
        return Vec::new();
    }
    let mut children: Vec<_> = [
        ("schemaTree.generateSelect", GeneratedSqlType::Select),
        ("schemaTree.generateInsert", GeneratedSqlType::Insert),
        ("schemaTree.generateUpdate", GeneratedSqlType::Update),
        ("schemaTree.generateDelete", GeneratedSqlType::Delete),
    ]
    .into_iter()
    .map(|(label, kind)| Entry::Item(item(label, request, Action::Generate(kind))))
    .collect();
    children.push(Entry::Item(item(
        "schemaTree.generateDdl",
        request,
        Action::DraftDdl,
    )));
    let submenu_lease = Rc::clone(&request.lease);
    let query_lease = Rc::clone(&request.lease);
    vec![
        Item::new(t("schemaTree.generateSql"))
            .submenu(children, request.sql_open)
            .on_submenu_change(move |state: &mut AppState, open| {
                if let Some(menu) = state
                    .navigator_table_structure_menu
                    .as_mut()
                    .filter(|menu| Rc::ptr_eq(&menu.lease, &submenu_lease))
                {
                    menu.sql_open = open;
                }
            }),
        Item::new(t("common.newQuery")).on_select_tx(move |state, tx| {
            let Some((owner, target)) = take_target(state, &query_lease) else {
                return;
            };
            let context = TableContext {
                connection_id: target.connection.clone(),
                db_session_id: owner.attachment_token.clone(),
                database_type: owner.engine.clone(),
                database: target.database.clone(),
                schema: Some(target.schema.clone()),
                table_name: target.table.clone(),
            };
            if let Some(sql) = build_safe_table_sql_template(
                &context,
                TableSqlActionKind::Select,
                &relation_registry(&owner),
            ) {
                open_query(state, &owner, &target, sql, tx.by_keys(), tx);
            }
        }),
    ]
}

pub(super) fn copy_ddl_item(request: &Request) -> Item<AppState> {
    item("common.copyDdl", request, Action::CopyDdl)
}

pub(crate) fn live_relation_attachment(
    state: &AppState,
    target: &NativeStructureTarget,
) -> Option<Attachment> {
    let (current, Authority::Live(token)) =
        super::target(state, &target.database, &target.schema, &target.table)?
    else {
        return None;
    };
    if current != *target {
        return None;
    }
    let attachment = state.navigator_objects.current(state)?.clone();
    (attachment.attachment_token == token
        && attachment.connection == target.connection
        && attachment.generation == target.session
        && attachment.relation_reads)
        .then_some(attachment)
}

pub(crate) fn drop_item(state: &AppState, request: &Request) -> Option<Item<AppState>> {
    if state.desktop.read_native_safe_mode() != Ok(false) {
        return None;
    }
    let Target::Table(target) = &request.target else {
        return None;
    };
    let attachment = live_relation_attachment(state, target)?;
    let kind = state.desktop.native_drop_relation_kind(target)?;
    let is_view = matches!(
        kind,
        NativeRelationKind::View | NativeRelationKind::MaterializedView
    );

    // Reuse the migrated React menu builder for the destructive item identity,
    // localized label and final danger section placement.
    let labels = crate::views::navigator::use_navigator_context_menus::deps::schema_tree_menu::SchemaTreeContextMenuLabels {
        drop: t("schemaTree.drop").to_owned(),
        drop_view: t("schemaTree.dropView").to_owned(),
        ..Default::default()
    };
    let mut handlers = crate::views::navigator::use_navigator_context_menus::deps::schema_tree_menu::SchemaTreeMenuSlots::empty();
    handlers.on_drop = Some(());
    let entries = crate::views::navigator::use_navigator_context_menus::deps::schema_tree_menu::build_schema_tree_context_menu_items(
        crate::views::navigator::use_navigator_context_menus::deps::schema_tree_menu::BuildSchemaTreeMenuArgs {
            kind: if is_view {
                crate::views::navigator::use_navigator_context_menus::deps::schema_tree_menu::SchemaTreeNodeKind::View
            } else {
                crate::views::navigator::use_navigator_context_menus::deps::schema_tree_menu::SchemaTreeNodeKind::Table
            },
            labels: &labels,
            handlers,
            read_only: false,
            safe_mode: false,
            show_open_structure: false,
            show_er_focus: false,
            show_export: Some(false),
            show_batch_export: Some(false),
            show_new_table: false,
            category_id: None,
            features: Default::default(),
        },
    );
    let (id, label) = entries.into_iter().find_map(|entry| {
        match entry {
        crate::views::navigator::use_navigator_context_menus::deps::native_menu::MenuNode::Item {
            id,
            label,
            ..
        } if id == if is_view { "drop-view" } else { "drop" } => Some((id, label)),
        _ => None,
    }
    })?;
    let lease = Rc::clone(&request.lease);
    let opener = request.opener.clone();
    let expected = target.clone();
    let expected_owner = request.owner.clone();
    Some(
        Item::new(label).on_select_tx(move |state: &mut AppState, tx| {
            let Some(request) = consume(state, &lease).filter(|request| current(state, request))
            else {
                return;
            };
            let (Target::Table(current_target), Authority::Live(token)) =
                (request.target, request.owner)
            else {
                return;
            };
            if current_target != expected
                || Authority::Live(token.clone()) != expected_owner
                || state.desktop.native_drop_relation_kind(&expected) != Some(kind)
                || !state
                    .navigator_objects
                    .current(state)
                    .is_some_and(|current| {
                        current.attachment_token == token && current == &attachment
                    })
            {
                return;
            }
            crate::native_drop_relation::open(
                state,
                expected.clone(),
                kind,
                attachment.attachment_token.clone(),
                opener.clone(),
                tx.by_keys() || tx.focus_visible(),
                tx,
            );
        }),
    )
}

pub(crate) fn truncate_item(state: &AppState, request: &Request) -> Option<Item<AppState>> {
    if state.desktop.read_native_safe_mode() != Ok(false) {
        return None;
    }
    let Target::Table(target) = &request.target else {
        return None;
    };
    let attachment = live_relation_attachment(state, target)?;
    if !state.desktop.native_truncate_table_available(target) {
        return None;
    }
    let labels = crate::views::navigator::use_navigator_context_menus::deps::schema_tree_menu::SchemaTreeContextMenuLabels {
        truncate: t("schemaTree.truncate").to_owned(),
        ..Default::default()
    };
    let mut handlers = crate::views::navigator::use_navigator_context_menus::deps::schema_tree_menu::SchemaTreeMenuSlots::empty();
    handlers.on_truncate = Some(());
    let entries = crate::views::navigator::use_navigator_context_menus::deps::schema_tree_menu::build_schema_tree_context_menu_items(
        crate::views::navigator::use_navigator_context_menus::deps::schema_tree_menu::BuildSchemaTreeMenuArgs {
            kind: crate::views::navigator::use_navigator_context_menus::deps::schema_tree_menu::SchemaTreeNodeKind::Table,
            labels: &labels,
            handlers,
            read_only: false,
            safe_mode: false,
            show_open_structure: false,
            show_er_focus: false,
            show_export: Some(false),
            show_batch_export: Some(false),
            show_new_table: false,
            category_id: None,
            features: Default::default(),
        },
    );
    let (id, label) = entries.into_iter().find_map(|entry| {
        match entry {
        crate::views::navigator::use_navigator_context_menus::deps::native_menu::MenuNode::Item {
            id,
            label,
            ..
        } if id == "truncate" => Some((id, label)),
        _ => None,
    }
    })?;
    let lease = Rc::clone(&request.lease);
    let opener = request.opener.clone();
    let expected = target.clone();
    let expected_owner = request.owner.clone();
    Some(
        Item::new(label).on_select_tx(move |state: &mut AppState, tx| {
            let Some(request) = consume(state, &lease).filter(|request| current(state, request))
            else {
                return;
            };
            let (Target::Table(current_target), Authority::Live(token)) =
                (request.target, request.owner)
            else {
                return;
            };
            if current_target != expected
                || Authority::Live(token.clone()) != expected_owner
                || !state.desktop.native_truncate_table_available(&expected)
                || !state
                    .navigator_objects
                    .current(state)
                    .is_some_and(|current| {
                        current.attachment_token == token && current == &attachment
                    })
            {
                return;
            }
            crate::native_truncate_table::open(
                state,
                expected.clone(),
                attachment.attachment_token.clone(),
                opener.clone(),
                tx.by_keys() || tx.focus_visible(),
                tx,
            );
        }),
    )
}

fn item(label: &str, request: &Request, action: Action) -> Item<AppState> {
    let lease = Rc::clone(&request.lease);
    Item::new(t(label)).on_select_tx(move |state, tx| {
        let Some((owner, target)) = take_target(state, &lease) else {
            return;
        };
        let operation = match action {
            Action::Generate(_) => Operation::RelationSchema(target.clone()),
            Action::DraftDdl | Action::CopyDdl => Operation::RelationDdl(target.clone()),
        };
        match native_objects::begin(state, operation) {
            Ok(reply) => {
                state.navigator_relation_action = Some(PendingAction {
                    target,
                    owner,
                    source_tab: state.tabs.selected().map(|tab| tab.id),
                    reply,
                    action,
                    by_keys: tx.by_keys(),
                });
                tx.wake_after(std::time::Duration::from_millis(25));
            }
            Err(error) => state.desktop_error = Some(error),
        }
    })
}

fn take_target(
    state: &mut AppState,
    lease: &Rc<()>,
) -> Option<(Attachment, NativeStructureTarget)> {
    let request = consume(state, lease)?;
    if !current(state, &request) {
        return None;
    }
    let (Target::Table(target), Authority::Live(token)) = (request.target, request.owner) else {
        return None;
    };
    let owner = state.navigator_objects.current(state)?.clone();
    if owner.attachment_token != token
        || state.desktop.native_navigator_objects_attachment().as_ref() != Some(&owner)
    {
        return None;
    }
    state.navigator_relation_action = None;
    Some((owner, target))
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let Some(pending) = state.navigator_relation_action.as_ref() else {
        return false;
    };
    if state.active != Section::Workspace
        || state.navigator_objects.current(state) != Some(&pending.owner)
        || state.desktop.native_navigator_objects_attachment().as_ref() != Some(&pending.owner)
        || state.tabs.selected().map(|tab| tab.id) != pending.source_tab
        || state.grid.is_editing()
        || state.grid.dirty_cells() != 0
        || state.sql.composition().is_some()
    {
        state.navigator_relation_action = None;
        return false;
    }
    let Some(answer) = native_objects::receive(&pending.reply) else {
        tx.wake_after(std::time::Duration::from_millis(25));
        return false;
    };
    let Some(pending) = state.navigator_relation_action.take() else {
        return false;
    };
    let PendingAction {
        target,
        owner,
        action,
        by_keys,
        ..
    } = pending;
    match (action, answer) {
        (Action::CopyDdl, Ok(Reply::Definition(ddl))) => tx.copy(ddl),
        (Action::DraftDdl, Ok(Reply::Definition(ddl))) => {
            open_query(state, &owner, &target, ddl, by_keys, tx)
        }
        (Action::Generate(kind), answer) => {
            let schema = match answer {
                Ok(Reply::RelationSchema(schema)) => Some(schema),
                _ => None,
            };
            let registry = relation_registry(&owner);
            let label = format!("{}.{}", target.schema, target.table);
            let sql = generate_table_sql_with_fallbacks(
                schema.as_ref(),
                kind,
                &owner.engine,
                &GenerateFallbackOptions {
                    schema_prefix: Some(&target.schema),
                    table_name: &target.table,
                    table_ref_label: Some(&label),
                    registry: &registry,
                },
            );
            open_query(state, &owner, &target, sql, by_keys, tx);
        }
        (_, Err(error)) => state.desktop_error = Some(error),
        _ => {
            state.desktop_error =
                Some("The selected relation's definition could not be read.".into())
        }
    }
    true
}

fn open_query(
    state: &mut AppState,
    owner: &Attachment,
    target: &NativeStructureTarget,
    sql: String,
    by_keys: bool,
    tx: &mut Tx,
) {
    let Some(database) = query_target(state, owner, &target.database) else {
        return;
    };
    open_sql_draft(state, &target.database, database, sql, by_keys, tx);
}

pub(crate) fn open_sql_draft(
    state: &mut AppState,
    database_name: &str,
    database: Option<NativeQueryDatabase>,
    sql: String,
    by_keys: bool,
    tx: &mut Tx,
) {
    let Some(tab) = state.open_query_tab("Query") else {
        return;
    };
    if let Some(database) = database {
        state.query_database_targets.insert(tab, database);
    }
    state.set_navigator_search_database(database_name);
    state.sql = crate::sql_editor::SqlEditor::from_doc(sql);
    state.sql.focus();
    tx.focus("sql-editor-scroll", by_keys);
}
