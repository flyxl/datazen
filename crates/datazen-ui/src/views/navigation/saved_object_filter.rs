//! Mounted stock Navigator object filter, scoped to the saved profile and current window session.
use std::rc::Rc;

use datazen_ui_api::{
    native_saved_object_filter::{
        Attachment, BoundedPrefs, Outcome, Owner, Request, Session, Target,
    },
    ObjectFilterPrefs,
};
use rune::{col, text, El, Tx};

use crate::{
    components::connection::object_filter_dialog::{
        ObjectFilterAction, ObjectFilterDialog, ObjectFilterPrefs as FormPrefs, ObjectFilterVm,
    },
    i18n::t,
    state_def::AppState,
    types::Section,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Loading,
    Editing,
    Saving,
    Cancelling,
}

pub(super) struct FocusOrigin {
    pub(super) row: String,
    pub(super) ring: bool,
}

struct Pending {
    owner: Owner,
    target: Target,
    section: Section,
    inventory: Rc<()>,
    focus: FocusOrigin,
    phase: Phase,
    retired: bool,
}

#[derive(Default)]
pub(crate) struct Slot {
    pending: Option<Pending>,
    vm: ObjectFilterVm,
    retired_input: ObjectFilterVm,
    projection: Option<Attachment>,
    notice: Option<(Section, Target, &'static str)>,
    form_error: Option<&'static str>,
}

fn session(state: &AppState) -> Option<Session> {
    Some(Session {
        connection_id: state.desktop_connection.clone()?,
        generation: state.navigator_value_search_session_generation?,
    })
}

fn target_current(state: &AppState, section: Section, target: &Target) -> bool {
    state.active == section
        && state.connect_loading.is_none()
        && session(state) == target.session
        && super::connection_menu::mounted_name(state, &target.id) == Some(target.name.as_str())
}

pub(super) fn scope(state: &AppState, id: &str, name: &str) -> Option<Target> {
    if !matches!(state.active, Section::Connections | Section::Workspace)
        || !state.desktop.supports_native_saved_object_filter()
        || !state.sql_disconnect_idle()
        || state.sql_close_request.is_some()
        || state.running_close_request.is_some()
        || state.connection_dialog_open
        || state.connection_rename.is_some()
        || state.import_dialog_open
        || state.install_wapp_open
        || state.workflow_confirm_request.is_some()
        || state.wapp_remove_request.is_some()
        || state.global_query_history_active()
        || state.native_object_search_is_current()
        || state.navigator_value_search_is_current()
        || state.active_cell_preview().is_some()
        || state.sql.composition().is_some()
        || super::saved_delete::in_flight(state)
        || crate::views::navigator::folder_live::blocks_keys(state)
        || super::connection_menu::mounted_name(state, id) != Some(name)
    {
        return None;
    }
    Some(Target {
        id: id.into(),
        name: name.into(),
        session: session(state),
    })
}

fn pending_is_current(state: &AppState, pending: &Pending) -> bool {
    target_current(state, pending.section, &pending.target)
        && !state.connection_dialog_open
        && state.connection_rename.is_none()
        && !state.import_dialog_open
        && !state.install_wapp_open
        && state.workflow_confirm_request.is_none()
        && state.wapp_remove_request.is_none()
        && !state.global_query_history_active()
        && !state.native_object_search_is_current()
        && !state.navigator_value_search_is_current()
        && state.active_cell_preview().is_none()
        && !crate::views::navigator::folder_live::blocks_keys(state)
        && !super::saved_delete::in_flight(state)
        && Rc::ptr_eq(
            &pending.inventory,
            &state.navigator_saved_delete.inventory_revision(),
        )
}

pub(super) fn available(state: &AppState) -> bool {
    state.navigator_saved_object_filter.pending.is_none()
}

pub(crate) fn blocks_keys(state: &AppState) -> bool {
    state
        .navigator_saved_object_filter
        .pending
        .as_ref()
        .is_some_and(|pending| {
            !pending.retired && matches!(pending.phase, Phase::Editing | Phase::Saving)
        })
}

pub(super) fn start(state: &mut AppState, shown: Target, inventory: Rc<()>, focus: FocusOrigin) {
    if !available(state)
        || scope(state, &shown.id, &shown.name).as_ref() != Some(&shown)
        || !Rc::ptr_eq(
            &inventory,
            &state.navigator_saved_delete.inventory_revision(),
        )
    {
        return;
    }
    // Same registered primary Navigator inventory as saved Delete.
    let Some(owner) = Owner::next(1) else {
        return;
    };
    let section = state.active;
    let slot = &mut state.navigator_saved_object_filter;
    slot.notice = None;
    slot.form_error = None;
    match state
        .desktop
        .begin_native_saved_object_filter(Request::Load {
            owner,
            target: shown.clone(),
        }) {
        Ok(()) => {
            slot.pending = Some(Pending {
                owner,
                target: shown,
                section,
                inventory,
                focus,
                phase: Phase::Loading,
                retired: false,
            });
            state.navigator_table_structure_menu = None;
        }
        Err(outcome) => slot.notice = Some((section, shown, message(&outcome))),
    }
}

pub(crate) fn retire(state: &mut AppState) {
    let slot = &mut state.navigator_saved_object_filter;
    if let Some(pending) = slot.pending.as_mut() {
        pending.retired = true;
    }
    slot.vm.close();
    slot.form_error = None;
    slot.notice = None;
}

fn editable(state: &AppState, owner: Owner) -> bool {
    state
        .navigator_saved_object_filter
        .pending
        .as_ref()
        .is_some_and(|pending| {
            pending.owner == owner
                && !pending.retired
                && pending.phase == Phase::Editing
                && pending_is_current(state, pending)
        })
}

fn dismiss(state: &mut AppState, owner: Owner, tx: &mut Tx) {
    if !editable(state, owner) {
        return;
    }
    if let Some(pending) = &state.navigator_saved_object_filter.pending {
        restore_focus(state, &pending.focus, tx);
    }
    retire(state);
}

fn restore_focus(state: &AppState, origin: &FocusOrigin, tx: &mut Tx) {
    // The active modal trap scopes "input" to this dialog's fields. A
    // non-dialog focus already acquired elsewhere must not be overridden.
    if state.navigator_connection_menu.is_none()
        && state.navigator_table_structure_menu.is_none()
        && tx
            .focused()
            .is_none_or(|key| key == "input" || key.starts_with("object-filter-"))
    {
        // Rune applies this only after remount and only to a shown focusable
        // node. A collapsed/filtered-away origin is not replaced by another row.
        tx.focus(
            origin.row.clone(),
            origin.ring || tx.by_keys() || tx.focus_visible(),
        );
    }
}

fn action(state: &mut AppState, owner: Owner, action: ObjectFilterAction) {
    if !editable(state, owner) {
        return;
    }
    if matches!(action, ObjectFilterAction::Close) {
        retire(state);
        return;
    }
    let Some(target) = state
        .navigator_saved_object_filter
        .pending
        .as_ref()
        .map(|p| p.target.clone())
    else {
        return;
    };
    match action {
        ObjectFilterAction::ToggleHide(value) => {
            state.navigator_saved_object_filter.vm.hide_system_schemas = value
        }
        ObjectFilterAction::Save(_) => {
            if !state.sql_disconnect_idle() || state.sql.composition().is_some() {
                state.navigator_saved_object_filter.form_error = Some(message(&Outcome::Busy));
                return;
            }
            let slot = &mut state.navigator_saved_object_filter;
            let Some(prefs) = BoundedPrefs::new(ObjectFilterPrefs {
                hide_system_schemas: Some(slot.vm.hide_system_schemas),
                table_name_include: Some(slot.vm.table_name_include.text.clone()),
                table_name_exclude: Some(slot.vm.table_name_exclude.text.clone()),
            }) else {
                slot.form_error = Some("Each filter pattern must be at most 4096 UTF-8 bytes.");
                return;
            };
            match state
                .desktop
                .begin_native_saved_object_filter(Request::Save {
                    owner,
                    target,
                    prefs,
                }) {
                Ok(()) => {
                    slot.pending.as_mut().expect("owns editing draft").phase = Phase::Saving;
                    slot.vm.saving = true;
                    slot.form_error = None;
                }
                Err(outcome) => slot.form_error = Some(message(&outcome)),
            }
        }
        ObjectFilterAction::Close => {}
    }
}

fn message(outcome: &Outcome) -> &'static str {
    match outcome {
        Outcome::Stale => {
            "This saved connection changed. Close and reopen it before editing its filter."
        }
        Outcome::Busy => "The connection is busy. No filter was changed.",
        Outcome::Unavailable => "Object Filter is unavailable for this connection.",
        _ => "Could not update the Object Filter.",
    }
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let mut changed = false;
    let invalid = state
        .navigator_saved_object_filter
        .pending
        .as_ref()
        .is_some_and(|pending| !pending.retired && !pending_is_current(state, pending));
    if invalid {
        retire(state);
        changed = true;
    }

    // Always drain even while another page/modal is showing. Delivery never
    // belongs to a newer UI owner, even on the same saved profile.
    if let Some(delivery) = state.desktop.poll_native_saved_object_filter() {
        changed = true;
        if let Some(matching) = state
            .navigator_saved_object_filter
            .pending
            .as_ref()
            .filter(|pending| pending.owner == delivery.owner && pending.target == delivery.target)
        {
            let current =
                !matching.retired && target_current(state, matching.section, &matching.target);
            if current {
                match (&delivery.outcome, matching.phase) {
                    (Outcome::Failed, Phase::Saving) => {
                        tx.focus("object-filter-save", tx.by_keys() || tx.focus_visible());
                    }
                    (Outcome::Loaded(_), Phase::Loading) => {}
                    (_, Phase::Saving | Phase::Loading) => {
                        restore_focus(state, &matching.focus, tx)
                    }
                    _ => {}
                }
            }
            let slot = &mut state.navigator_saved_object_filter;
            let pending = slot.pending.take().expect("matched scoped delivery");
            match (pending.phase, delivery.outcome) {
                (Phase::Loading, Outcome::Loaded(prefs)) => {
                    if current {
                        let prefs = prefs.prefs();
                        slot.vm.open(&FormPrefs {
                            hide_system_schemas: prefs.hide_system_schemas == Some(true),
                            table_name_include: prefs
                                .table_name_include
                                .clone()
                                .unwrap_or_default(),
                            table_name_exclude: prefs
                                .table_name_exclude
                                .clone()
                                .unwrap_or_default(),
                        });
                    }
                    slot.pending = Some(Pending {
                        phase: Phase::Editing,
                        ..pending
                    });
                }
                (Phase::Saving, Outcome::Saved(_)) => slot.vm.close(),
                (Phase::Saving, Outcome::Failed) if current => {
                    slot.vm.saving = false;
                    slot.form_error = Some(message(&Outcome::Failed));
                    slot.pending = Some(Pending {
                        phase: Phase::Editing,
                        ..pending
                    });
                }
                (Phase::Cancelling, _) => slot.vm.close(),
                (_, outcome) => {
                    slot.vm.close();
                    if current {
                        slot.notice = Some((pending.section, pending.target, message(&outcome)));
                    }
                }
            }
        }
    }

    // An accepted Save is not retractable; never enqueue a cancellation
    // ahead of its terminal. A failed cancel submission cannot enqueue a
    // write and a newer same-window Load can recover the harmless draft.
    let cancel = state
        .navigator_saved_object_filter
        .pending
        .as_ref()
        .filter(|pending| pending.retired && pending.phase == Phase::Editing)
        .map(|pending| (pending.owner, pending.target.clone()));
    if let Some((owner, target)) = cancel {
        changed = true;
        let slot = &mut state.navigator_saved_object_filter;
        match state
            .desktop
            .begin_native_saved_object_filter(Request::Cancel { owner, target })
        {
            Ok(()) => slot.pending.as_mut().expect("owns retired draft").phase = Phase::Cancelling,
            Err(_) => slot.pending = None,
        }
    }

    // The host publishes saved preferences for the live session. A busy
    // mailbox must not briefly expose objects already filtered out.
    let slot = &state.navigator_saved_object_filter;
    let current = session(state);
    let next = state
        .desktop
        .native_saved_object_filter_attachment()
        .filter(|attachment| Some(&attachment.session) == current.as_ref());
    let replace = match (&slot.projection, &next) {
        (old, Some(next)) => old.as_ref() != Some(next),
        (Some(old), None) => Some(&old.session) != current.as_ref(),
        (None, None) => false,
    };
    if replace {
        state.navigator_saved_object_filter.projection = next;
        super::object_structure::retire_stale(state);
        changed = true;
    }
    changed | super::connection_menu::retire_changed_filter_prefix(state)
}

fn attachment(state: &AppState) -> Option<&Attachment> {
    let projected = state.navigator_saved_object_filter.projection.as_ref()?;
    (state.desktop_connection.as_deref() == Some(projected.session.connection_id.as_str())
        && state.navigator_value_search_session_generation == Some(projected.session.generation))
    .then_some(projected)
}

pub(crate) fn projection(state: &AppState) -> Option<&ObjectFilterPrefs> {
    attachment(state).map(|projected| projected.prefs.prefs())
}

pub(crate) fn rendered_owner(state: &AppState) -> Option<Session> {
    attachment(state).map(|projected| projected.session.clone())
}

pub(crate) fn shows_relation(state: &AppState, database: &str, schema: &str, name: &str) -> bool {
    attachment(state).is_none_or(|value| value.shows_relation(database, schema, name))
}

pub(crate) fn may_open_rendered_leaf(
    state: &AppState,
    database: &str,
    schema: &str,
    name: &str,
) -> bool {
    !blocks_keys(state) && shows_relation(state, database, schema, name)
}

pub(crate) fn owns_rendered_leaf(state: &AppState, rendered: Option<&Session>) -> bool {
    rendered.is_none_or(|owner| session(state).as_ref() == Some(owner))
}

pub(crate) fn status(state: &AppState, theme: rune::tok::Theme) -> Option<El> {
    let slot = &state.navigator_saved_object_filter;
    let message = if slot.pending.as_ref().is_some_and(|pending| {
        !pending.retired && pending.phase == Phase::Loading && pending_is_current(state, pending)
    }) {
        t("common.loading")
    } else {
        let (section, target, notice) = slot.notice.as_ref()?;
        if !target_current(state, *section, target) {
            return None;
        }
        *notice
    };
    Some(
        col().w_full().child(
            text(message)
                .key("object-filter-status")
                .color(theme.text_secondary)
                .wrap(),
        ),
    )
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let slot = &state.navigator_saved_object_filter;
    let Some(pending) = slot.pending.as_ref().filter(|pending| {
        !pending.retired
            && matches!(pending.phase, Phase::Editing | Phase::Saving)
            && pending_is_current(state, pending)
    }) else {
        return;
    };
    let owner = pending.owner;
    let _ = ObjectFilterDialog::<AppState>::new(&slot.vm)
        .error(slot.form_error)
        .on_vm(move |state| {
            let current = editable(state, owner);
            let slot = &mut state.navigator_saved_object_filter;
            if current {
                &mut slot.vm
            } else {
                &mut slot.retired_input
            }
        })
        .on_action(move |state, intent| action(state, owner, intent))
        .on_dismiss_tx(move |state, tx| dismiss(state, owner, tx))
        .build(dark, layer);
}
