//! Mounted stock Navigator object filter, scoped to the exact saved attachment.
use std::rc::Rc;

use datazen_ui_api::{
    ObjectFilterPrefs,
    native_saved_object_filter::{Attachment, BoundedPrefs, Outcome, Owner, Request},
    native_sql_close::Owner as LiveOwner,
};
use rune::{El, Tx, col, text};

use crate::{
    components::connection::object_filter_dialog::{ObjectFilterAction, ObjectFilterDialog,
        ObjectFilterPrefs as FormPrefs, ObjectFilterVm},
    i18n::t,
    state_def::AppState,
    types::Section,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase { Loading, Editing, Saving, Cancelling }

pub(super) struct FocusOrigin {
    pub(super) row: String,
    pub(super) ring: bool,
}

struct Pending {
    owner: Owner,
    live: LiveOwner,
    id: String,
    name: String,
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
    notice: Option<(LiveOwner, &'static str)>,
    form_error: Option<&'static str>,
}

fn canonical(state: &AppState) -> bool {
    let Some(catalog) = &state.desktop_catalog else { return false; };
    matches!(catalog.databases.as_slice(), [db] if db.name == "main"
        && matches!(db.schemas.as_slice(), [schema] if schema.name == "main"))
}

fn exact_attachment(state: &AppState, live: &LiveOwner) -> bool {
    canonical(state)
        && state.owns_sql_close_target(live)
        && state.desktop.native_sql_close_owner().as_ref() == Some(live)
}

pub(super) fn scope(state: &AppState, id: &str, name: &str) -> Option<LiveOwner> {
    if state.active != Section::Workspace || !state.sql_disconnect_idle()
        || state.sql_close_request.is_some() || state.running_close_request.is_some()
        || state.connection_dialog_open || state.connection_rename.is_some()
        || state.import_dialog_open || state.install_wapp_open
        || state.workflow_confirm_request.is_some() || state.wapp_remove_request.is_some()
        || state.global_query_history_active()
        || state.native_object_search_is_current() || state.navigator_value_search_is_current()
        || state.active_cell_preview().is_some() || state.sql.composition().is_some()
        || super::saved_delete::in_flight(state)
        || crate::views::navigator::folder_live::blocks_keys(state)
        || super::connection_menu::mounted_name(state, id) != Some(name)
    {
        return None;
    }
    let attachment = state.desktop.native_saved_object_filter_attachment()?;
    (attachment.live.connection_id == id && exact_attachment(state, &attachment.live))
        .then_some(attachment.live)
}

fn pending_is_current(state: &AppState, pending: &Pending) -> bool {
    state.active == Section::Workspace
        && !state.connection_dialog_open && state.connection_rename.is_none()
        && !state.import_dialog_open && !state.install_wapp_open
        && state.workflow_confirm_request.is_none() && state.wapp_remove_request.is_none()
        && !state.global_query_history_active() && !state.native_object_search_is_current()
        && !state.navigator_value_search_is_current() && state.active_cell_preview().is_none()
        && !crate::views::navigator::folder_live::blocks_keys(state)
        && !super::saved_delete::in_flight(state)
        && Rc::ptr_eq(&pending.inventory, &state.navigator_saved_delete.inventory_revision())
        && super::connection_menu::mounted_name(state, &pending.id) == Some(pending.name.as_str())
        && exact_attachment(state, &pending.live)
}

pub(super) fn available(state: &AppState) -> bool {
    state.navigator_saved_object_filter.pending.is_none()
}

pub(crate) fn blocks_keys(state: &AppState) -> bool {
    state.navigator_saved_object_filter.pending.as_ref()
        .is_some_and(|pending| !pending.retired && matches!(pending.phase, Phase::Editing | Phase::Saving))
}

pub(super) fn start(
    state: &mut AppState, id: &str, name: &str, shown: &LiveOwner, inventory: Rc<()>,
    focus: FocusOrigin,
) {
    if !available(state) || scope(state, id, name).as_ref() != Some(shown)
        || !Rc::ptr_eq(&inventory, &state.navigator_saved_delete.inventory_revision())
    {
        return;
    }
    // Same registered primary Navigator inventory as saved Delete.
    let Some(owner) = Owner::next(1) else { return; };
    let slot = &mut state.navigator_saved_object_filter;
    slot.notice = None;
    slot.form_error = None;
    match state.desktop.begin_native_saved_object_filter(Request::Load { owner, live: shown.clone() }) {
        Ok(()) => {
            slot.pending = Some(Pending {
                owner, live: shown.clone(), id: id.into(), name: name.into(),
                inventory, focus, phase: Phase::Loading, retired: false,
            });
            state.navigator_table_structure_menu = None;
        }
        Err(outcome) => slot.notice = Some((shown.clone(), message(&outcome))),
    }
}

pub(crate) fn retire(state: &mut AppState) {
    let slot = &mut state.navigator_saved_object_filter;
    if let Some(pending) = slot.pending.as_mut() { pending.retired = true; }
    slot.vm.close();
    slot.form_error = None;
    slot.notice = None;
}

fn editable(state: &AppState, owner: Owner) -> bool {
    state.navigator_saved_object_filter.pending.as_ref().is_some_and(|pending| pending.owner == owner
        && !pending.retired && pending.phase == Phase::Editing && pending_is_current(state, pending))
}

fn dismiss(state: &mut AppState, owner: Owner, tx: &mut Tx) {
    if !editable(state, owner) { return; }
    // The active modal trap scopes "input" to this dialog's fields. A
    // non-dialog focus already acquired elsewhere must not be overridden.
    let focus = state.navigator_saved_object_filter.pending.as_ref().filter(|_| {
        state.navigator_connection_menu.is_none() && state.navigator_table_structure_menu.is_none()
            && tx.focused().is_none_or(|key| key == "input" || key.starts_with("object-filter-"))
    }).map(|pending| (pending.focus.row.clone(), pending.focus.ring));
    retire(state);
    if let Some((row, ring)) = focus {
        // Rune applies this only after remount and only to a shown focusable
        // node. A collapsed/filtered-away origin is not replaced by another row.
        tx.focus(row, ring || tx.by_keys() || tx.focus_visible());
    }
}

fn action(state: &mut AppState, owner: Owner, action: ObjectFilterAction) {
    if !editable(state, owner) { return; }
    if matches!(action, ObjectFilterAction::Close) {
        retire(state);
        return;
    }
    let Some(live) = state.navigator_saved_object_filter.pending.as_ref().map(|p| p.live.clone()) else { return; };
    match action {
        ObjectFilterAction::ToggleHide(value) => state.navigator_saved_object_filter.vm.hide_system_schemas = value,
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
            match state.desktop.begin_native_saved_object_filter(Request::Save { owner, live, prefs }) {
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
        Outcome::Stale => "This saved connection changed. Close and reopen it before editing its filter.",
        Outcome::Busy => "The connection is busy. No filter was changed.",
        Outcome::Unavailable => "Object Filter is unavailable for this connection.",
        _ => "Could not update the Object Filter.",
    }
}

pub(crate) fn poll(state: &mut AppState) -> bool {
    let mut changed = false;
    let invalid = state.navigator_saved_object_filter.pending.as_ref()
        .is_some_and(|pending| !pending.retired && !pending_is_current(state, pending));
    if invalid { retire(state); changed = true; }

    // Always drain even while another page/modal is showing. Delivery never
    // belongs to a newer UI owner, even on the same saved profile.
    if let Some(delivery) = state.desktop.poll_native_saved_object_filter() {
        changed = true;
        let owns = state.navigator_saved_object_filter.pending.as_ref().is_some_and(|pending|
            pending.owner == delivery.owner && pending.live == delivery.live);
        let live_current = exact_attachment(state, &delivery.live);
        if owns {
            let slot = &mut state.navigator_saved_object_filter;
            let pending = slot.pending.take().expect("matched scoped delivery");
            match (pending.phase, delivery.outcome) {
                (Phase::Loading, Outcome::Loaded(prefs)) => {
                    if !pending.retired && live_current {
                        let prefs = prefs.prefs();
                        slot.vm.open(&FormPrefs {
                            hide_system_schemas: prefs.hide_system_schemas == Some(true),
                            table_name_include: prefs.table_name_include.clone().unwrap_or_default(),
                            table_name_exclude: prefs.table_name_exclude.clone().unwrap_or_default(),
                        });
                    }
                    slot.pending = Some(Pending { phase: Phase::Editing, ..pending });
                }
                (Phase::Saving, Outcome::Saved(prefs)) => {
                    slot.vm.close();
                    if live_current {
                        slot.projection = Some(Attachment { live: delivery.live, prefs });
                        super::object_structure::retire_stale(state);
                    }
                }
                (Phase::Cancelling, _) => slot.vm.close(),
                (_, outcome) => {
                    slot.vm.close();
                    if !pending.retired && live_current {
                        slot.notice = Some((delivery.live, message(&outcome)));
                    }
                }
            }
        }
    }

    // An accepted Save is not retractable; never enqueue a cancellation
    // ahead of its terminal. A failed cancel submission cannot enqueue a
    // write and a newer same-window Load can recover the harmless draft.
    let cancel = state.navigator_saved_object_filter.pending.as_ref()
        .filter(|pending| pending.retired && pending.phase == Phase::Editing)
        .map(|pending| (pending.owner, pending.live.clone()));
    if let Some((owner, live)) = cancel {
        changed = true;
        let slot = &mut state.navigator_saved_object_filter;
        match state.desktop.begin_native_saved_object_filter(Request::Cancel { owner, live }) {
            Ok(()) => slot.pending.as_mut().expect("owns retired draft").phase = Phase::Cancelling,
            Err(_) => slot.pending = None,
        }
    }

    // Never replace or clear a verified projection merely because the
    // worker mailbox is busy. The live owner predicate prevents use on
    // another attachment. Newly opened eligible connections seed prefs
    // without opening a form or consulting the saved-profile service.
    let slot = &state.navigator_saved_object_filter;
    let awaiting_save = slot.pending.as_ref().is_some_and(|pending| pending.phase == Phase::Saving);
    if !awaiting_save {
        let next = state.desktop.native_saved_object_filter_attachment()
            .filter(|attachment| exact_attachment(state, &attachment.live));
        let replace = match (&slot.projection, &next) {
            // For an already attached owner, only its matched Saved
            // delivery may update the displayed preference snapshot.
            (Some(old), Some(new)) => old.live != new.live,
            (None, Some(_)) => true,
            (Some(old), None) => !exact_attachment(state, &old.live),
            (None, None) => false,
        };
        if replace {
            state.navigator_saved_object_filter.projection = next;
            super::object_structure::retire_stale(state);
            changed = true;
        }
    }
    changed | super::connection_menu::retire_changed_filter_prefix(state)
}

pub(crate) fn projection(state: &AppState) -> Option<&ObjectFilterPrefs> {
    let projected = state.navigator_saved_object_filter.projection.as_ref()?;
    exact_attachment(state, &projected.live).then_some(projected.prefs.prefs())
}

pub(crate) fn rendered_owner(state: &AppState) -> Option<LiveOwner> {
    let stored = state.navigator_saved_object_filter.projection.as_ref()?;
    exact_attachment(state, &stored.live).then(|| stored.live.clone())
}

pub(crate) fn may_open_rendered_leaf(state: &AppState, database: &str, schema: &str, name: &str) -> bool {
    !blocks_keys(state) && projection(state).is_none_or(|prefs|
        datazen_ui_api::should_show_database(database, prefs)
        && datazen_ui_api::should_show_schema(schema, prefs)
        && datazen_ui_api::matches_table_name_filter(name, prefs))
}

pub(crate) fn owns_rendered_leaf(state: &AppState, rendered: Option<&LiveOwner>) -> bool {
    rendered.is_none_or(|owner| exact_attachment(state, owner))
}

pub(crate) fn status(state: &AppState, theme: rune::tok::Theme) -> Option<El> {
    let slot = &state.navigator_saved_object_filter;
    let message = if slot.pending.as_ref().is_some_and(|pending| !pending.retired
        && pending.phase == Phase::Loading && pending_is_current(state, pending))
    {
        t("common.loading")
    } else {
        let (owner, notice) = slot.notice.as_ref()?;
        if state.active != Section::Workspace || !exact_attachment(state, owner) { return None; }
        *notice
    };
    Some(col().w_full().child(text(message).key("object-filter-status").color(theme.text_secondary).wrap()))
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let slot = &state.navigator_saved_object_filter;
    let Some(pending) = slot.pending.as_ref().filter(|pending| !pending.retired
        && matches!(pending.phase, Phase::Editing | Phase::Saving) && pending_is_current(state, pending))
        else { return; };
    let owner = pending.owner;
    let _ = ObjectFilterDialog::<AppState>::new(&slot.vm)
        .error(slot.form_error)
        .on_vm(move |state| {
            let current = editable(state, owner);
            let slot = &mut state.navigator_saved_object_filter;
            if current { &mut slot.vm } else { &mut slot.retired_input }
        })
        .on_action(move |state, intent| action(state, owner, intent))
        .on_dismiss_tx(move |state, tx| dismiss(state, owner, tx))
        .build(dark, layer);
}
