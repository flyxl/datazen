use super::{Owner, Toolbar};
use crate::{
    components::filter::named_view_menu::{
        self as ui, FilterLogic, MenuState, NamedViewAction as Action, NamedViewEffect as Effect,
        NamedViewMenu, NamedViewVm, ViewFilter, ViewState,
    },
    i18n,
    ui::{
        dialog::{focused_enter, Dialog},
        kit::kit,
    },
    AppState,
};
use datazen_ui_api::{
    native_table_toolbar::{NamedViewReply, NamedViewRequest as Request},
    ColumnSort, FilterCondition, FilterConnector, NamedView, SortCondition,
};
use rune::{Align, El, Side, TextEdit, Tx};
use rune_kit::{Button, ButtonVariant};
use std::{
    sync::mpsc::{Receiver, TryRecvError},
    time::Duration,
};

const TRIGGER: &str = "named-view-trigger";
const CANCEL: &str = "named-view-confirm-cancel";
const CONFIRM: &str = "named-view-confirm-submit";

#[derive(Default)]
pub(super) struct Saved {
    vm: Option<NamedViewVm>,
    waiting: Option<Receiver<Result<NamedViewReply, String>>>,
    picking: bool,
    confirmation: Option<Confirmation>,
    reply_focus: Option<String>,
}

struct Confirmation {
    request: Request,
    detail: String,
    overwrite: bool,
    opener: String,
}

fn columns(state: &AppState) -> Vec<String> {
    (0..state.grid.cols)
        .filter_map(|i| state.grid.column_name(i).map(str::to_owned))
        .collect()
}

fn logic(value: FilterConnector) -> FilterLogic {
    if value == FilterConnector::Or {
        FilterLogic::Or
    } else {
        FilterLogic::And
    }
}

fn filters(items: Vec<FilterCondition>) -> Vec<ViewFilter> {
    items
        .into_iter()
        .map(|item| ViewFilter {
            column: item.column,
            operator: item.operator.as_str().into(),
            value: item.value,
            connector: item.connector,
        })
        .collect()
}

fn vm(state: &AppState, owner: &Owner) -> NamedViewVm {
    let sort = state
        .manual_sort_for_table(&owner.target.table)
        .map(|sort| SortCondition {
            column: sort.column.clone(),
            descending: sort.descending,
        });
    let applied = ViewState {
        filters: filters(super::super::filter_sql::applied(state)),
        filter_logic: logic(state.structured_logic),
        sorts: sort.into_iter().collect(),
        visible_columns: super::super::field_filter::visible_columns(state),
    };
    let draft = super::super::filter_sql::panel_open(state)
        .then(|| super::super::filter_sql::draft(state).ok())
        .flatten()
        .map(|draft| ViewState {
            filters: filters(draft),
            filter_logic: logic(state.grid.filter_draft_logic),
            ..applied.clone()
        });
    NamedViewVm {
        state: MenuState::Idle,
        scope: owner.scope(),
        views: Vec::new(),
        error: String::new(),
        notice: String::new(),
        name: TextEdit::default(),
        renaming_id: None,
        rename_value: TextEdit::default(),
        columns: columns(state),
        dirty: draft.as_ref().is_some_and(|draft| draft != &applied),
        applied,
        draft,
    }
}

fn from_wire(view: NamedView) -> ui::NamedView {
    ui::NamedView {
        id: view.id,
        name: view.name,
        scope: view.scope,
        filters: filters(view.filters),
        filter_logic: if view.filter_logic == "or" {
            FilterLogic::Or
        } else {
            FilterLogic::And
        },
        sorts: view.sorts,
        visible_columns: view.visible_columns,
        is_default: view.is_default,
        raw_where: view.raw_where,
        column_order: view.column_order,
        created_at: view.created_at,
        updated_at: view.updated_at,
    }
}

fn to_wire(view: ui::NamedView) -> Result<NamedView, String> {
    let readout = datazen_ui_api::read_view_filters(&view.filters);
    if !readout.unknown_operators.is_empty() {
        return Err("The saved view contains an unavailable filter operator.".into());
    }
    Ok(NamedView {
        id: view.id,
        name: view.name,
        scope: view.scope,
        filters: readout.filters,
        filter_logic: view.filter_logic.as_str().into(),
        raw_where: view.raw_where,
        sorts: view.sorts,
        visible_columns: view.visible_columns,
        column_order: view.column_order,
        is_default: view.is_default,
        created_at: view.created_at,
        updated_at: view.updated_at,
    })
}

pub(super) fn mount(state: &AppState, owner: &Owner, dark: bool, layer: &mut Vec<El>) -> El {
    let idle = vm(state, owner);
    let current = state.grid.toolbar.owner.as_ref() == Some(owner);
    let model = if current {
        state.grid.toolbar.saved.vm.as_ref().unwrap_or(&idle)
    } else {
        &idle
    };
    let dispatch = owner.clone();
    let menu = NamedViewMenu::new(model)
        .on_name_edit(|state: &mut AppState| {
            state
                .grid
                .toolbar
                .saved
                .vm
                .as_mut()
                .map_or(&mut state.filter_editor, |vm| &mut vm.name)
        })
        .on_rename_edit(|state: &mut AppState| {
            state
                .grid
                .toolbar
                .saved
                .vm
                .as_mut()
                .map_or(&mut state.filter_editor, |vm| &mut vm.rename_value)
        })
        .on_action_tx(move |state, action, tx| act(state, &dispatch, action, tx));
    if let Some(panel) = menu.panel(dark) {
        let shown = owner.clone();
        layer.push(
            panel
                .anchored_fit(TRIGGER, Side::Bottom, Align::End, 4.0)
                .focus_return(TRIGGER)
                .modal_tx(true, move |state: &mut AppState, tx| {
                    if state.grid.toolbar.owner.as_ref() == Some(&shown) {
                        close(&mut state.grid.toolbar.saved);
                        tx.return_focus(TRIGGER, tx.by_keys());
                    }
                }),
        );
        if let Some(confirm) = state.grid.toolbar.saved.confirmation.as_ref() {
            confirmation(owner, confirm, dark, layer);
        }
    }
    menu.trigger(dark)
}

fn close(saved: &mut Saved) {
    *saved = Saved::default();
}

fn act(state: &mut AppState, owner: &Owner, action: Action, tx: &mut Tx) {
    if !Toolbar::bind(state, owner) {
        return;
    }
    let language = state.builtin_language();
    let mut snapshot = vm(state, owner);
    let saved = &mut state.grid.toolbar.saved;
    if saved.waiting.is_some() || saved.picking || saved.confirmation.is_some() {
        return;
    }
    if matches!(action, Action::Trigger) && saved.vm.as_ref().is_some_and(|vm| vm.state.is_open()) {
        close(saved);
        tx.return_focus(TRIGGER, tx.by_keys());
        return;
    }
    let model = saved.vm.get_or_insert_with(|| snapshot.clone());
    model.applied = snapshot.applied;
    model.dirty = snapshot.dirty;
    model.draft = snapshot.draft.take();
    model.columns = snapshot.columns;
    let effects = i18n::with_language(language, || ui::step(model, action.clone()));
    match action {
        Action::SaveAs => tx.focus("named-view-name-input", tx.by_keys()),
        Action::StartRename(_) => tx.focus("named-view-rename-input", tx.by_keys()),
        Action::CancelNaming => tx.return_focus("named-view-save-as", tx.by_keys()),
        _ => {}
    }
    for effect in effects {
        match effect {
            Effect::List(_) => start(state, owner, Request::List, None, tx),
            Effect::Save(view) => match to_wire(view) {
                Ok(view) => start(
                    state,
                    owner,
                    Request::Save(view),
                    Some("named-view-save-as".into()),
                    tx,
                ),
                Err(error) => fail(state, error),
            },
            Effect::Remove(id) => start(
                state,
                owner,
                Request::Delete(id),
                Some("named-view-save-as".into()),
                tx,
            ),
            Effect::Apply(view) => {
                if !owner.can_apply(state) {
                    fail(
                        state,
                        "Finish editing the grid before applying a saved view.".into(),
                    );
                } else {
                    apply(state, view);
                    if state
                        .grid
                        .toolbar
                        .saved
                        .vm
                        .as_ref()
                        .is_some_and(|vm| vm.state == MenuState::Idle)
                    {
                        close(&mut state.grid.toolbar.saved);
                        tx.return_focus(TRIGGER, tx.by_keys());
                    }
                }
            }
            Effect::ApplyDraft => {
                if let Some(owner) = super::super::filter_sql::panel_owner(state) {
                    super::super::filter_sql::apply_panel(state, owner);
                }
            }
            Effect::ConfirmDelete(id) => {
                let record = state
                    .grid
                    .toolbar
                    .saved
                    .vm
                    .as_ref()
                    .and_then(|vm| vm.views.iter().find(|view| view.id == id));
                if let Some(record) = record {
                    let detail = i18n::with_language(state.builtin_language(), || {
                        i18n::t("filter.view.deleteConfirm").replace("{name}", &record.name)
                    });
                    state.grid.toolbar.saved.confirmation = Some(Confirmation {
                        opener: format!("named-view-delete-{id}"),
                        request: Request::Delete(id),
                        overwrite: false,
                        detail,
                    });
                    tx.focus(CANCEL, true);
                }
            }
            Effect::ConfirmOverwrite { view, new_name } => {
                let conflict = state
                    .grid
                    .toolbar
                    .saved
                    .vm
                    .as_ref()
                    .and_then(|vm| {
                        vm.views.iter().find(|entry| {
                            entry.id != view.id && ui::view_names_equal(&entry.name, &new_name)
                        })
                    })
                    .map(|entry| entry.id.clone());
                if let Some(replaced_id) = conflict {
                    match to_wire(ui::NamedView {
                        name: new_name,
                        ..view
                    }) {
                        Ok(view) => {
                            state.grid.toolbar.saved.confirmation = Some(Confirmation {
                                opener: format!("named-view-rename-{}", view.id),
                                request: Request::RenameOverwriting { view, replaced_id },
                                overwrite: true,
                                detail: i18n::with_language(state.builtin_language(), || {
                                    i18n::t("filter.view.nameExists").into()
                                }),
                            });
                            tx.focus(CANCEL, true);
                        }
                        Err(error) => fail(state, error),
                    }
                }
            }
            Effect::ReadImport => pick(state, owner, None, tx),
            Effect::WriteExport { file_name } => pick(state, owner, Some(file_name), tx),
        }
    }
}

fn apply(state: &mut AppState, view: ui::NamedView) {
    let view = match to_wire(view) {
        Ok(view) => view,
        Err(error) => {
            fail(state, error);
            return;
        }
    };
    if view.raw_where.as_ref().is_some_and(|text| !text.is_empty()) {
        fail(
            state,
            "This native grid does not execute saved raw SQL predicates.".into(),
        );
        return;
    }
    if let Some(sort) = view.sorts.first() {
        if state.grid.column_index(&sort.column).is_none() {
            fail(state, "A saved sort column is no longer available.".into());
            return;
        }
        state.set_selected_table_manual_sort(Some(ColumnSort {
            column: sort.column.clone(),
            descending: sort.descending,
        }));
    }
    if view.visible_columns.is_some() {
        super::super::field_filter::set_visible_columns(state, view.visible_columns);
    }
    let logic = if view.filter_logic == "or" {
        FilterConnector::Or
    } else {
        FilterConnector::And
    };
    state.filter_editor = TextEdit::default();
    state.grid.quick_filter_error = None;
    super::super::filter_sql::install_toolbar_conditions(state, view.filters, logic);
    super::super::filter_sql::reveal_toolbar_conditions(state);
    state.reload_table_page();
}

fn start(
    state: &mut AppState,
    owner: &Owner,
    request: Request,
    focus: Option<String>,
    tx: &mut Tx,
) {
    let waiting = state
        .desktop
        .begin_native_named_views(owner.target.clone(), request);
    let saved = &mut state.grid.toolbar.saved;
    saved.waiting = waiting;
    saved.reply_focus = focus;
    if saved.waiting.is_some() {
        if let Some(vm) = saved.vm.as_mut() {
            vm.state = MenuState::Loading;
        }
        tx.wake_after(Duration::from_millis(32));
    } else {
        fail(state, "Saved views are unavailable.".into());
    }
}

fn fail(state: &mut AppState, error: String) {
    if let Some(vm) = state.grid.toolbar.saved.vm.as_mut() {
        ui::on_error(vm, error);
    }
}

pub(super) fn poll(state: &mut AppState, _: &Owner, tx: &mut Tx) -> bool {
    let language = state.builtin_language();
    let saved = &mut state.grid.toolbar.saved;
    let Some(pending) = saved.waiting.as_ref() else {
        return false;
    };
    let answer = match pending.try_recv() {
        Ok(answer) => answer,
        Err(TryRecvError::Empty) => {
            tx.wake_after(Duration::from_millis(32));
            return false;
        }
        Err(TryRecvError::Disconnected) => Err("Saved views are unavailable.".into()),
    };
    saved.waiting = None;
    let Some(vm) = saved.vm.as_mut() else {
        return false;
    };
    match answer {
        Ok(reply) => {
            ui::on_list(vm, reply.views.into_iter().map(from_wire).collect());
            if let Some(count) = reply.imported {
                vm.notice = i18n::with_language(language, || {
                    i18n::t("filter.view.importDone").replace("{count}", &count.to_string())
                });
            }
            tx.return_focus(
                saved
                    .reply_focus
                    .take()
                    .unwrap_or_else(|| "named-view-save-as".into()),
                tx.by_keys(),
            );
        }
        Err(error) => {
            ui::on_error(vm, error);
            tx.return_focus("named-view-retry", true);
        }
    }
    true
}

fn pick(state: &mut AppState, owner: &Owner, file_name: Option<String>, tx: &mut Tx) {
    let saving = file_name.is_some();
    let title = i18n::with_language(state.builtin_language(), || {
        i18n::t(if saving {
            "filter.view.export"
        } else {
            "filter.view.import"
        })
        .into()
    });
    let options = rune::FileDialogOptions {
        title,
        file_name,
        ..Default::default()
    }
    .filter("JSON", &["json"]);
    state.grid.toolbar.saved.picking = true;
    let owner = owner.clone();
    let answer = move |state: &mut AppState, outcome: rune::FileDialogResult, tx: &mut Tx| {
        if Owner::current(state).as_ref() != Some(&owner)
            || state.grid.toolbar.owner.as_ref() != Some(&owner)
            || !state.grid.toolbar.saved.picking
        {
            return;
        }
        state.grid.toolbar.saved.picking = false;
        let focus = if saving {
            "named-view-export"
        } else {
            "named-view-import"
        };
        match outcome {
            Ok(Some(path)) => start(
                state,
                &owner,
                if saving {
                    Request::Export(path)
                } else {
                    Request::Import(path)
                },
                Some(focus.into()),
                tx,
            ),
            Ok(None) => {
                if let Some(vm) = state.grid.toolbar.saved.vm.as_mut() {
                    vm.state = MenuState::List;
                }
                tx.return_focus(focus, tx.by_keys());
            }
            Err(_) => fail(state, "Could not open the saved-view file panel.".into()),
        }
    };
    if saving {
        tx.save_file(options, answer);
    } else {
        tx.open_file(options, answer);
    }
}

fn confirmation(owner: &Owner, confirm: &Confirmation, dark: bool, layer: &mut Vec<El>) {
    let k = kit(dark);
    let title = i18n::t(if confirm.overwrite {
        "filter.view.overwrite"
    } else {
        "filter.view.delete"
    });
    let cancel_owner = owner.clone();
    let cancel = move |state: &mut AppState, tx: &mut Tx| {
        if state.grid.toolbar.owner.as_ref() == Some(&cancel_owner) {
            if let Some(confirm) = state.grid.toolbar.saved.confirmation.take() {
                tx.return_focus(confirm.opener, tx.by_keys());
            }
        }
    };
    let confirm_owner = owner.clone();
    let submit = move |state: &mut AppState, tx: &mut Tx| {
        if Owner::current(state).as_ref() == Some(&confirm_owner) {
            if let Some(confirm) = state.grid.toolbar.saved.confirmation.take() {
                start(state, &confirm_owner, confirm.request, None, tx);
            }
        }
    };
    Dialog::new("named-view-confirm", title)
        .open(true)
        .width(420.0)
        .description(confirm.detail.clone())
        .on_close_tx(cancel.clone())
        .footer(focused_enter(
            Button::new(i18n::t("common.cancel"))
                .build(k)
                .key(CANCEL)
                .on_press_tx(cancel.clone()),
            CANCEL.into(),
            cancel,
        ))
        .footer(focused_enter(
            Button::new(title)
                .variant(ButtonVariant::Danger)
                .build(k)
                .key(CONFIRM)
                .on_press_tx(submit.clone()),
            CONFIRM.into(),
            submit,
        ))
        .build(k, layer);
}
