//! Live ownership and submission for the migrated index dialogs.
use super::indexes_view::{
    dialogs, IndexesAction, IndexesHostPort, IndexesIdentity, IndexesViewState,
};
use crate::{AppState, Section, TableView};
use datazen_ui_api::{NativeIndexChange, NativeStructureTarget, TabKind};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Owner {
    target: NativeStructureTarget,
    tab: u32,
    engine: String,
}

#[derive(Default)]
pub(crate) struct IndexDialog {
    owner: Option<Owner>,
    vm: IndexesViewState,
    pending: Option<Receiver<Result<(), String>>>,
    reloading: bool,
}

fn columns(schema: &datazen_ui_api::TableStructure) -> Vec<crate::relation_metadata::ColumnSchema> {
    schema
        .columns
        .iter()
        .map(|column| crate::relation_metadata::ColumnSchema {
            name: column.name.clone(),
            data_type: column.sql_type.clone(),
            ..Default::default()
        })
        .collect()
}

pub(super) fn owner(state: &AppState, title: &str) -> Option<Owner> {
    let tab = state.tabs.selected()?;
    if state.active != Section::Workspace
        || state.table_view != TableView::Indexes
        || tab.kind != TabKind::Table
        || tab.title != title
        || state.connect_loading.is_some()
        || state.grid.dirty_cells() != 0
        || state.grid.editing
    {
        return None;
    }

    let id = state.desktop_connection.as_deref()?;
    let session = state.navigator_value_search_session_generation?;
    let engine = &state
        .desktop_connections
        .as_ref()?
        .iter()
        .find(|profile| profile.id == id)?
        .engine;
    let mut relations = state
        .desktop_catalog
        .as_ref()?
        .databases
        .iter()
        .flat_map(|db| {
            db.schemas
                .iter()
                .flat_map(move |schema| schema.tables.iter().map(move |name| (db, schema, name)))
        })
        .filter(|(_, _, name)| name.as_str() == title);
    let (db, schema, _) = relations.next()?;
    if relations.next().is_some() || state.selected_bound_table().is_some() {
        return None;
    }
    let target = NativeStructureTarget {
        connection: id.into(),
        session,
        database: db.name.clone(),
        schema: schema.name.clone(),
        table: title.into(),
    };
    state
        .desktop
        .supports_native_index_change(&target)
        .then(|| Owner {
            target,
            tab: tab.id,
            engine: engine.clone(),
        })
}

pub(super) fn control(
    owner: &Owner,
    key: String,
    label: &'static str,
    action: IndexesAction,
) -> rune::El {
    let expected = owner.clone();
    let press = move |state: &mut AppState, _: &mut rune::Tx| {
        if owner_is_current(state, &expected) && state.native_index_dialog.pending.is_none() {
            if let Some(schema) = state
                .structures
                .get(&expected.target.table)
                .and_then(|entry| entry.data.as_ref())
            {
                let mut vm = IndexesViewState {
                    columns: columns(schema),
                    ..Default::default()
                };
                vm.reduce(&action, &expected.target.table);
                state.native_index_dialog = IndexDialog {
                    owner: Some(expected.clone()),
                    vm,
                    pending: None,
                    reloading: false,
                };
            }
        }
    };
    crate::ui::dialog::focused_enter(
        rune::row()
            .key(key.clone())
            .role("button")
            .radius(crate::ui::BUTTON_RADIUS)
            .focusable(true)
            .label(label)
            .h(28.0)
            .px(6.0)
            .center_y()
            .child(rune::text(label))
            .on_press_tx(press.clone()),
        key,
        press,
    )
}

fn owner_is_current(state: &AppState, expected: &Owner) -> bool {
    owner(state, &expected.target.table).as_ref() == Some(expected)
}

pub(super) fn failure<'a>(state: &'a AppState, table: &str) -> Option<&'a str> {
    let dialog = &state.native_index_dialog;
    let owner = dialog.owner.as_ref()?;
    (owner.target.table == table && owner_is_current(state, owner) && !dialog.vm.error.is_empty())
        .then_some(dialog.vm.error.as_str())
}

pub(super) fn retry(state: &mut AppState, table: &str) {
    if failure(state, table).is_some() {
        state.native_index_dialog.vm.error.clear();
        state.native_index_dialog.reloading = true;
    }
    state.begin_structure_read(table);
}

fn reduce(state: &mut AppState, expected: &Owner, action: IndexesAction) {
    if !owner_is_current(state, expected)
        || state.native_index_dialog.owner.as_ref() != Some(expected)
        || state.native_index_dialog.pending.is_some()
        || state.native_index_dialog.reloading
        || !state.native_index_dialog.vm.error.is_empty()
    {
        return;
    }
    let vm = &mut state.native_index_dialog.vm;
    let change = match action {
        IndexesAction::CreateIndex { .. } => NativeIndexChange::Create {
            name: vm.effective_name(&expected.target.table),
            columns: vm.selected_cols.clone(),
            unique: vm.is_unique,
            method: vm.index_type.as_str().into(),
        },
        IndexesAction::DropIndex { .. } => {
            let Some(name) = vm.delete_target.clone() else {
                return;
            };
            NativeIndexChange::Drop { name }
        }
        IndexesAction::CloseCreate | IndexesAction::CancelDelete => {
            state.native_index_dialog = Default::default();
            return;
        }
        action => {
            vm.reduce(&action, &expected.target.table);
            return;
        }
    };
    match state
        .desktop
        .start_native_index_change(expected.target.clone(), change)
    {
        Ok(reply) => {
            vm.error.clear();
            vm.submitting = true;
            state.native_index_dialog.pending = Some(reply);
        }
        Err(error) => vm.error = error,
    }
}

pub(super) fn mount(state: &AppState, dark: bool, layer: &mut Vec<rune::El>) {
    let dialog = &state.native_index_dialog;
    if dialog.reloading || !dialog.vm.error.is_empty() {
        return;
    }
    let Some(expected) = dialog
        .owner
        .as_ref()
        .filter(|owner| owner_is_current(state, owner))
    else {
        return;
    };
    let identity = IndexesIdentity {
        db_session_id: expected.target.session.to_string(),
        table_name: expected.target.table.clone(),
        database: expected.target.database.clone(),
        database_type: expected.engine.clone(),
        safe_mode: state.desktop.read_native_safe_mode() != Ok(false),
        create_index_trigger: 0,
    };
    let expected = expected.clone();
    let host = IndexesHostPort {
        on_action: Some(Rc::new(move |state, action| {
            reduce(state, &expected, action)
        })),
        on_edit_structure: None,
    };
    if dialog.vm.show_create {
        dialogs::build_create(
            &identity,
            &dialog.vm,
            &host,
            Some(Rc::new(|state: &mut AppState| {
                &mut state.native_index_dialog.vm
            })),
            dark,
            layer,
        );
    } else if let Some(name) = dialog.vm.delete_target.as_deref() {
        dialogs::build_delete(&identity, &dialog.vm, &host, name, dark, layer);
    }
}

pub(crate) fn poll(state: &mut AppState) -> bool {
    let Some(expected) = state.native_index_dialog.owner.clone() else {
        return false;
    };
    let current = owner_is_current(state, &expected);
    let Some(pending) = state.native_index_dialog.pending.as_ref() else {
        if !current {
            state.native_index_dialog = Default::default();
            return true;
        }
        if state.native_index_dialog.reloading {
            if let Some(schema) = state
                .structures
                .get(&expected.target.table)
                .filter(|entry| !entry.loading)
                .and_then(|entry| entry.data.as_ref())
            {
                let dialog = &mut state.native_index_dialog;
                dialog.reloading = false;
                dialog.vm.columns = columns(schema);
                if dialog.vm.show_create {
                    dialog
                        .vm
                        .reduce(&IndexesAction::OpenCreate, &expected.target.table);
                } else if dialog.vm.delete_target.as_ref().is_some_and(|name| {
                    !schema
                        .indexes
                        .iter()
                        .any(|index| index.name == *name && index.primary == Some(false))
                }) {
                    *dialog = Default::default();
                }
                return true;
            }
        }
        return false;
    };
    let result = match pending.try_recv() {
        Ok(result) => result,
        Err(TryRecvError::Empty) => return false,
        Err(TryRecvError::Disconnected) => Err("The index worker did not return a result.".into()),
    };
    state.native_index_dialog.pending = None;
    match result {
        Ok(()) => {
            state.native_index_dialog = Default::default();
            if current {
                state.begin_structure_read(&expected.target.table);
            } else if state.navigator_value_search_session_generation
                == Some(expected.target.session)
            {
                state.structures.remove(&expected.target.table);
            }
        }
        Err(error) if current => {
            state.native_index_dialog.vm.submitting = false;
            state.native_index_dialog.vm.error = error;
        }
        Err(_) => state.native_index_dialog = Default::default(),
    }
    true
}
