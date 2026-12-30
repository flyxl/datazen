use std::rc::Rc;

use datazen_ui_api::{
    build_safe_table_sql_template, generate_table_sql_with_fallbacks,
    native_navigator_objects::{Attachment, Operation, Pending, Reply},
    DatabaseRegistry, DatabaseTypeMeta, GenerateFallbackOptions, GeneratedSqlType,
    NativeQueryDatabase, NativeStructureTarget, TableContext, TableSqlActionKind,
};
use rune::Tx;

use super::{consume_current, Authority, Request, Target};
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

pub(super) fn destructive_items(state: &AppState, request: &Request) -> Vec<Item<AppState>> {
    use crate::navigator_commands::Action::{DropRelation, Truncate};
    let Target::Table(target) = &request.target else {
        return Vec::new();
    };
    if state.desktop.read_native_safe_mode() != Ok(false) {
        return Vec::new();
    }
    let Some(attachment) = live_relation_attachment(state, target) else {
        return Vec::new();
    };

    // Match the tree menu's danger group: truncate precedes drop.
    let truncate = state
        .desktop
        .native_truncate_table_available(target)
        .then(|| Truncate(target.clone()));
    let drop = state
        .desktop
        .native_drop_relation_kind(target)
        .map(|kind| DropRelation(target.clone(), kind));
    truncate.into_iter().chain(drop).map(|action| {
        let lease = Rc::clone(&request.lease);
        let expected = target.clone();
        let owner = request.owner.clone();
        let attachment = attachment.clone();
        Item::new(super::confirmation::label(&action)).on_select_tx(move |state: &mut AppState, tx| {
            let Some(request) = consume_current(state, &lease) else {
                return;
            };
            if request.owner != owner
                || !matches!(request.target, Target::Table(t) if t == expected)
                || !matches!(request.owner, Authority::Live(token) if token == attachment.attachment_token)
                || state.navigator_objects.current(state) != Some(&attachment)
            {
                return;
            }
            // Opening the confirmation rechecks action availability and relation kind.
            super::confirmation::open(
                state, action.clone(), attachment.attachment_token.clone(), request.opener, tx,
            );
        })
    }).collect()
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
    let request = consume_current(state, lease)?;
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
