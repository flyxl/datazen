use super::indexes_view::{
    dialogs, IndexesAction, IndexesHostPort, IndexesIdentity, IndexesViewState,
};
use crate::support::catalog::TableMatch;
use crate::{AppState, Section, TableView};
use datazen_ui_api::{NativeIndexChange, NativeIndexReviewReply, NativeStructureTarget};
use std::rc::Rc;
use std::sync::mpsc::Receiver;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Owner {
    target: NativeStructureTarget,
    tab: u32,
}

#[derive(Default)]
pub(crate) struct IndexDialog {
    owner: Option<Owner>,
    instance: Rc<()>,
    vm: IndexesViewState,
    pending: Option<Receiver<Result<(), String>>>,
    review_job: Option<NativeIndexReviewReply>,
    review_draft: Option<NativeIndexChange>,
    retired_name_edit: rune::TextEdit,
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
    let tab = state.tabs.selected_table()?;
    if state.active != Section::Workspace
        || state.table.table_view != TableView::Indexes
        || tab.title != title
        || state.connection.connect_loading.is_some()
        || state.table.active.grid.dirty_cells() != 0
        || state.table.active.grid.editing
    {
        return None;
    }

    if state.selected_bound_table().is_some() {
        return None;
    }
    state.current_desktop_profile()?;
    let target = state.catalog_table_target(title, TableMatch::OneTable)?;
    state
        .desktop
        .supports_native_index_change(&target)
        .then(|| Owner {
            target,
            tab: tab.id,
        })
}

pub(super) fn control(
    owner: &Owner,
    key: String,
    label: &'static str,
    ink: rune::Color,
    action: IndexesAction,
) -> rune::El {
    owner_control(owner, key, label, ink, move |state, expected| {
        if let Some(schema) = state
            .schema.structures
            .get(&expected.target.table)
            .and_then(|entry| entry.data.as_ref())
        {
            let mut vm = IndexesViewState {
                columns: columns(schema),
                ..Default::default()
            };
            vm.reduce(&action, &expected.target.table);
            state.schema.native_index_dialog = IndexDialog {
                owner: Some(expected.clone()),
                vm,
                ..Default::default()
            };
        }
    })
}

pub(super) fn edit_structure_control(owner: &Owner, key: &str, ink: rune::Color) -> rune::El {
    owner_control(
        owner,
        key.to_owned(),
        crate::i18n::t("indexes.editInStructure"),
        ink,
        |state, _| state.set_table_view(TableView::Columns),
    )
}

fn owner_control(
    owner: &Owner,
    key: String,
    label: &'static str,
    ink: rune::Color,
    action: impl Fn(&mut AppState, &Owner) + Clone + 'static,
) -> rune::El {
    let expected = owner.clone();
    let press = move |state: &mut AppState, _: &mut rune::Tx| {
        if owner_is_current(state, &expected) && state.schema.native_index_dialog.pending.is_none() {
            action(state, &expected);
        }
    };
    crate::ui::dialog::on_activate(
        rune::row()
            .key(key.clone())
            .role("button")
            .radius(crate::ui::BUTTON_RADIUS)
            .focusable(true)
            .label(label)
            .h(28.0)
            .px(6.0)
            .center_y()
            .child(rune::text(label).color(ink)),
        key,
        press,
    )
}

fn owner_is_current(state: &AppState, expected: &Owner) -> bool {
    owner(state, &expected.target.table).as_ref() == Some(expected)
}

pub(super) fn failure<'a>(state: &'a AppState, table: &str) -> Option<&'a str> {
    let dialog = &state.schema.native_index_dialog;
    let owner = dialog.owner.as_ref()?;
    (owner.target.table == table && owner_is_current(state, owner) && !dialog.vm.error.is_empty())
        .then_some(dialog.vm.error.as_str())
}

pub(super) fn retry(state: &mut AppState, table: &str) {
    if failure(state, table).is_some() {
        state.schema.native_index_dialog.vm.error.clear();
        state.schema.native_index_dialog.reloading = true;
    }
    state.begin_structure_read(table);
}

fn reduce(state: &mut AppState, expected: &Owner, instance: &Rc<()>, action: IndexesAction) {
    if !owner_is_current(state, expected)
        || state.schema.native_index_dialog.owner.as_ref() != Some(expected)
        || !Rc::ptr_eq(&state.schema.native_index_dialog.instance, instance)
        || state.schema.native_index_dialog.pending.is_some()
        || state.schema.native_index_dialog.reloading
        || !state.schema.native_index_dialog.vm.error.is_empty()
    {
        return;
    }
    let vm = &mut state.schema.native_index_dialog.vm;
    let (change, reviewed) = match action {
        IndexesAction::CreateIndex => {
            let Some(proof) = vm.current_review(&expected.target.table)
                .filter(|proof| proof.target == expected.target).cloned() else {
                return;
            };
            (proof.change.clone(), Some(proof))
        }
        IndexesAction::DropIndex => {
            let Some(name) = vm.delete_target.clone() else {
                return;
            };
            (NativeIndexChange::Drop { name }, None)
        }
        IndexesAction::CloseCreate | IndexesAction::CancelDelete => {
            state.schema.native_index_dialog = Default::default();
            return;
        }
        action => {
            vm.reduce(&action, &expected.target.table);
            return;
        }
    };
    match state
        .desktop
        .start_native_index_change(expected.target.clone(), change, reviewed)
    {
        Ok(reply) => {
            vm.error.clear();
            vm.submitting = true;
            state.schema.native_index_dialog.pending = Some(reply);
        }
        Err(error) => vm.error = error,
    }
}

pub(super) fn mount(state: &AppState, dark: bool, layer: &mut Vec<rune::El>) {
    let dialog = &state.schema.native_index_dialog;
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
        table_name: expected.target.table.clone(),
        safe_mode: state.desktop.read_native_safe_mode() != Ok(false),
    };
    let action_owner = expected.clone();
    let instance = Rc::clone(&dialog.instance);
    let action_instance = Rc::clone(&instance);
    let host = IndexesHostPort {
        on_action: Some(Rc::new(move |state, action| {
            reduce(state, &action_owner, &action_instance, action)
        })),
    };
    if dialog.vm.show_create {
        let owner = expected.clone();
        let edit: super::indexes_view::IndexesNameEditFn<AppState> =
            Rc::new(move |state: &mut AppState, table| {
                if owner_is_current(state, &owner)
                    && Rc::ptr_eq(&state.schema.native_index_dialog.instance, &instance)
                    && state.schema.native_index_dialog.pending.is_none()
                {
                    state.schema.native_index_dialog.vm.edit_name(table)
                } else {
                    &mut state.schema.native_index_dialog.retired_name_edit
                }
            });
        dialogs::build_create(&identity, &dialog.vm, &host, Some(edit), dark, layer);
    } else if let Some(name) = dialog.vm.delete_target.as_deref() {
        dialogs::build_delete(&identity, &dialog.vm, &host, name, dark, layer);
    }
}

fn poll_review(state: &mut AppState, expected: &Owner, tx: &mut rune::Tx) -> bool {
    let dialog = &mut state.schema.native_index_dialog;
    if !dialog.vm.show_create || !dialog.vm.error.is_empty() {
        return false;
    }
    let table = &expected.target.table;
    let mut changed = false;
    if let Some(result) = crate::worker_reply::structure(&mut dialog.review_job, tx) {
        let requested = dialog.review_draft.take();
        changed = true;
        if requested.as_ref().is_none_or(|draft| dialog.vm.matches_draft(table, draft)) {
            let result = result.and_then(|answer| {
                let matches = match (&requested, &answer.reviewed) {
                    (None, None) => true,
                    (Some(draft), Some(proof)) => proof.target == expected.target && &proof.change == draft,
                    _ => false,
                };
                if matches { Ok(answer) } else { Err("The index review is not for this draft.".into()) }
            });
            match result {
                Ok(answer) => {
                    dialog.vm.accept_capabilities(answer.capabilities);
                    dialog.vm.reviewed = answer.reviewed;
                    dialog.vm.review_error = None;
                }
                Err(error) => {
                    if let Some(draft) = requested {
                        dialog.vm.review_error = Some((draft, error));
                    } else {
                        dialog.vm.error = error;
                        return true;
                    }
                }
            }
        }
    }
    if dialog.review_job.is_some() {
        return changed;
    }

    changed |= dialog.vm.retire_stale_review(table);
    let request = if dialog.vm.capabilities.is_none() {
        None
    } else {
        if dialog.vm.current_review(table).is_some() || dialog.vm.current_review_error(table).is_some() {
            return changed;
        }
        let Some(draft) = dialog.vm.ready_draft(table) else { return changed; };
        Some(draft)
    };
    match state.desktop.review_native_index(expected.target.clone(), request.clone()) {
        Ok(reply) => {
            dialog.review_job = Some(reply);
            dialog.review_draft = request;
            tx.wake_after(std::time::Duration::from_millis(25));
        }
        Err(error) => {
            if let Some(draft) = request {
                dialog.vm.review_error = Some((draft, error));
            } else {
                dialog.vm.error = error;
            }
        }
    }
    true
}

pub(crate) fn poll(state: &mut AppState, tx: &mut rune::Tx) -> bool {
    let Some(expected) = state.schema.native_index_dialog.owner.clone() else {
        return false;
    };
    let current = owner_is_current(state, &expected);
    if state.schema.native_index_dialog.pending.is_none() {
        if !current {
            state.schema.native_index_dialog = Default::default();
            return true;
        }
        if state.schema.native_index_dialog.reloading {
            if let Some(schema) = state
                .schema.structures
                .get(&expected.target.table)
                .filter(|entry| !entry.loading)
                .and_then(|entry| entry.data.as_ref())
            {
                let dialog = &mut state.schema.native_index_dialog;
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
            return false;
        }
        return poll_review(state, &expected, tx);
    }
    let Some(result) = crate::worker_reply::take(
        &mut state.schema.native_index_dialog.pending,
        tx,
        std::time::Duration::from_millis(25),
        "The index worker did not return a result.",
    ) else {
        return false;
    };
    match result {
        Ok(()) => {
            state.schema.native_index_dialog = Default::default();
            if current {
                state.begin_structure_read(&expected.target.table);
            } else if state.connection.navigator_value_search_session_generation
                == Some(expected.target.session)
            {
                state.schema.structures.remove(&expected.target.table);
            }
        }
        Err(error) if current => {
            state.schema.native_index_dialog.vm.submitting = false;
            state.schema.native_index_dialog.vm.error = error;
        }
        Err(_) => state.schema.native_index_dialog = Default::default(),
    }
    true
}
