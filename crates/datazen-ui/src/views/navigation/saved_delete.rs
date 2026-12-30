//! Saved-row Delete interaction state; never owns a repository or performs I/O.
use crate::ui::typography::KitText;
use datazen_ui_api::native_sql_close::{Outcome as CloseOutcome, Owner as LiveOwner};
use datazen_ui_api::{
    native_saved_delete::{Outcome, Owner, Request},
    DesktopAdapter,
};
use std::rc::Rc;

#[derive(Default)]
pub(crate) struct SavedDelete {
    phase: Option<Phase>,
    live: Option<LiveOwner>,
    workspace_notice: Option<WorkspaceNotice>,
    focus_origin: Option<FocusOrigin>,
    inventory_revision: Rc<()>,
}

struct FocusOrigin {
    inventory_revision: Rc<()>,
    row: String,
    section: Section,
    ring: bool,
}

struct WorkspaceNotice {
    owner: LiveOwner,
    detached: bool,
    message: String,
}

enum Phase {
    Preparing(Owner, String, String),
    Prompt(Owner, String, String),
    Committing(Owner, String, String, Rc<()>),
}

pub(crate) enum Settlement {
    Removed(String, String),
    Failed(String, Option<LiveOwner>),
    Connected(
        LiveOwner,
        CloseOutcome,
        Result<(), String>,
        Option<(String, String)>,
    ),
}

impl SavedDelete {
    pub(in crate::views) fn inventory_revision(&self) -> Rc<()> {
        Rc::clone(&self.inventory_revision)
    }

    /// Superseding user navigation may continue unrelated work but loses
    /// this confirmation's permission to move keyboard focus later.
    pub(crate) fn retire_focus_origin(&mut self) {
        self.focus_origin = None;
    }

    pub(crate) fn inventory_reloaded(&mut self) {
        self.inventory_revision = Rc::new(());
    }

    pub(crate) fn begin(
        &mut self,
        adapter: &mut dyn DesktopAdapter,
        window: u64,
        id: &str,
        visible_name: &str,
        live: Option<LiveOwner>,
    ) -> Result<(), String> {
        if self.phase.is_some() || id.is_empty() || !adapter.supports_native_saved_delete() {
            return Err(message(Outcome::Unavailable));
        }
        let owner = Owner::next(window).ok_or_else(|| message(Outcome::Unavailable))?;
        let request = match &live {
            Some(live) => Request::PrepareConnected {
                owner,
                id: id.into(),
                expected_name: visible_name.into(),
                live: live.clone(),
            },
            None => Request::Prepare {
                owner,
                id: id.into(),
                expected_name: visible_name.into(),
            },
        };
        adapter
            .begin_native_saved_delete(request)
            .map_err(message)?;
        self.live = live;
        self.phase = Some(Phase::Preparing(owner, id.into(), visible_name.into()));
        Ok(())
    }

    pub(crate) fn prompt(&self) -> Option<(Owner, &str, &str)> {
        match self.phase.as_ref()? {
            Phase::Prompt(owner, id, name) => Some((*owner, id, name)),
            _ => None,
        }
    }

    pub(crate) fn cancel(&mut self, adapter: &mut dyn DesktopAdapter, owner: Owner) {
        if matches!(self.phase, Some(Phase::Preparing(current, ..) | Phase::Prompt(current, ..)) if current == owner)
        {
            adapter.cancel_native_saved_delete(owner);
            self.phase = None;
            self.live = None;
        }
    }

    pub(crate) fn cancel_unconfirmed(&mut self, adapter: &mut dyn DesktopAdapter) {
        if let Some(Phase::Preparing(owner, ..) | Phase::Prompt(owner, ..)) = self.phase {
            self.cancel(adapter, owner);
        }
    }

    /// Called only from the actual destructive confirmation button. The
    /// caller must validate that the same inactive row is still current.
    pub(crate) fn confirm(
        &mut self,
        adapter: &mut dyn DesktopAdapter,
        owner: Owner,
        id: &str,
        still_current: bool,
    ) -> Result<(), String> {
        let Some((current, current_id, name)) = self.prompt() else {
            return Err(message(Outcome::Stale));
        };
        if owner != current || id != current_id {
            return Err(message(Outcome::Stale));
        }
        if !still_current {
            self.cancel(adapter, owner);
            return Err(message(Outcome::Stale));
        }
        let name = name.to_owned();
        let request = match &self.live {
            Some(live) => Request::ConfirmConnected {
                owner,
                id: id.into(),
                live: live.clone(),
            },
            None => Request::Confirm {
                owner,
                id: id.into(),
            },
        };
        if let Err(error) = adapter.begin_native_saved_delete(request) {
            self.cancel(adapter, owner);
            return Err(message(error));
        }
        self.phase = Some(Phase::Committing(
            owner,
            id.into(),
            name,
            Rc::clone(&self.inventory_revision),
        ));
        Ok(())
    }

    pub(crate) fn poll(&mut self, adapter: &mut dyn DesktopAdapter) -> Option<Settlement> {
        let delivery = adapter.poll_native_saved_delete()?;
        let active = match self.phase.as_ref()? {
            Phase::Preparing(owner, ..)
            | Phase::Prompt(owner, ..)
            | Phase::Committing(owner, ..) => *owner,
        };
        if active != delivery.owner {
            return None;
        }
        let phase = self.phase.take()?;
        match (phase, delivery.outcome) {
            (Phase::Preparing(owner, target, visible_name), Outcome::Prompt { id, name })
                if target == id && visible_name == name =>
            {
                self.phase = Some(Phase::Prompt(owner, id, name));
                None
            }
            (Phase::Committing(_, target, name, revision), Outcome::Removed { id })
                if target == id && self.live.is_none() =>
            {
                Rc::ptr_eq(&revision, &self.inventory_revision)
                    .then_some(Settlement::Removed(id, name))
            }
            (
                Phase::Committing(_, target, name, revision),
                Outcome::ConnectedFinished {
                    live,
                    close,
                    removal,
                },
            ) if target == live.connection_id && self.live.as_ref() == Some(&live) => {
                self.live = None;
                let projection = (close == CloseOutcome::Closed
                    && removal.is_ok()
                    && Rc::ptr_eq(&revision, &self.inventory_revision))
                .then_some((target, name));
                Some(Settlement::Connected(live, close, removal, projection))
            }
            (_, error) => {
                let owner = self.live.take();
                adapter.cancel_native_saved_delete(active);
                Some(Settlement::Failed(message(error), owner))
            }
        }
    }
}

fn message(outcome: Outcome) -> String {
    match outcome {
        Outcome::Active => "Close the connection before deleting its saved profile.".into(),
        Outcome::Unavailable => "Saved connection deletion is unavailable.".into(),
        Outcome::Failed(message) => message,
        Outcome::Stale
        | Outcome::Prompt { .. }
        | Outcome::Removed { .. }
        | Outcome::ConnectedFinished { .. } => {
            "The saved connection confirmation is no longer current.".into()
        }
    }
}

use crate::i18n::t;
use crate::state_def::AppState;
use crate::types::Section;
use crate::ui::{dialog::Dialog, kit::kit};
use rune::{icon, row, Tx};
use rune_kit::ButtonVariant;

fn may_prompt(state: &AppState) -> bool {
    state.grid.dirty_cells() == 0
        && state.active_cell_preview().is_none()
        && state.connect_loading.is_none()
        && state.sql_close_request.is_none()
        && state.running_close_request.is_none()
        && !state.connection_dialog_open
        && state.connection_rename.is_none()
        && !state.import_dialog_open
        && !state.install_wapp_open
        && state.workflow_confirm_request.is_none()
        && state.wapp_remove_request.is_none()
        && !crate::views::navigator::folder_live::blocks_keys(state)
}

pub(super) fn scope(state: &AppState, id: &str, name: &str) -> Option<Option<LiveOwner>> {
    if !may_prompt(state) || super::connection_menu::mounted_name(state, id) != Some(name) {
        return None;
    }
    if matches!(state.active, Section::Connections | Section::Workspace)
        && !state.connection_is_open(id)
    {
        return Some(None);
    }
    if !cfg!(unix) || state.active != Section::Workspace || state.desktop_catalog.is_none() {
        return None;
    }
    let live = state.desktop.native_connected_saved_delete_owner()?;
    (live.connection_id == id && owns_idle_workspace(state, &live)).then_some(Some(live))
}

fn owns_idle_workspace(state: &AppState, owner: &LiveOwner) -> bool {
    if state.native_kv.is_none() {
        return state.owns_sql_close_target(owner) && state.sql_disconnect_idle();
    }
    state.desktop_connection.as_deref() == Some(owner.connection_id.as_str())
        && state.navigator_value_search_session_generation == Some(owner.session_generation)
        && state.connect_loading.is_none()
        && state.kv_saved_delete_idle()
}

fn current(state: &AppState, id: &str, name: &str) -> bool {
    scope(state, id, name).is_some_and(|live| live == state.navigator_saved_delete.live)
}

pub(crate) fn available(state: &AppState, id: &str, name: &str) -> bool {
    scope(state, id, name).is_some()
        && state.navigator_saved_delete.phase.is_none()
        && state.desktop.supports_native_saved_delete()
}

pub(crate) fn start(
    state: &mut AppState,
    id: &str,
    name: &str,
    row: String,
    ring: bool,
    shown_inventory: Rc<()>,
) {
    if !available(state, id, name) {
        return;
    }
    // The only registered mount is the main Connections inventory. Request
    // generations are independently allocated process-wide and never reused.
    let Some(live) = scope(state, id, name) else {
        return;
    };
    const MAIN_INVENTORY: u64 = 1;
    state.navigator_saved_delete.workspace_notice = None;
    let error = state
        .navigator_saved_delete
        .begin(&mut *state.desktop, MAIN_INVENTORY, id, name, live.clone())
        .err();
    // Focus authorization is narrower than action admission. A same-ID/name
    // row rendered from a previous inventory is not a known focus target.
    state.navigator_saved_delete.focus_origin = (error.is_none()
        && Rc::ptr_eq(
            &shown_inventory,
            &state.navigator_saved_delete.inventory_revision,
        ))
    .then_some(FocusOrigin {
        inventory_revision: shown_inventory,
        row,
        section: state.active,
        ring,
    });
    if let Some(live) = live {
        if let Some(error) = error {
            show_workspace_notice(state, live, false, error);
        }
    } else {
        state.desktop_error = error;
    }
}

/// Hold the shared connection mutation slot through Preparing, Prompt and Committing.
pub(crate) fn in_flight(state: &AppState) -> bool {
    state.navigator_saved_delete.phase.is_some()
}

pub(crate) fn closing_live(state: &AppState) -> bool {
    state.navigator_saved_delete.live.is_some()
        && matches!(
            state.navigator_saved_delete.phase,
            Some(Phase::Committing(..))
        )
}

pub(crate) fn blocks_keys(state: &AppState) -> bool {
    state.navigator_saved_delete.prompt().is_some()
}

fn notice_current(state: &AppState, notice: &WorkspaceNotice) -> bool {
    state.active == Section::Workspace
        && if notice.detached {
            state.desktop_connection.is_none()
                && state.desktop_catalog.is_none()
                && state.connect_loading.is_none()
        } else {
            owns_idle_workspace(state, &notice.owner)
        }
}

fn show_workspace_notice(state: &mut AppState, owner: LiveOwner, detached: bool, message: String) {
    let notice = WorkspaceNotice {
        owner,
        detached,
        message,
    };
    if notice_current(state, &notice) {
        state.navigator_saved_delete.workspace_notice = Some(notice);
    }
}

pub(crate) fn workspace_notice(state: &AppState) -> Option<&str> {
    state
        .navigator_saved_delete
        .workspace_notice
        .as_ref()
        .filter(|notice| notice_current(state, notice))
        .map(|notice| notice.message.as_str())
}

// Tx focus resolves against the newly committed tree, not the inert dialog.
fn restore_focus(state: &AppState, tx: &mut Tx, origin: FocusOrigin, tree: bool) {
    // The confirmed removal alters the current projection in place; it
    // does not renew this marker. A separate list reload always renews it
    // (even if a replacement has the same ID/name), so restore nothing.
    if !Rc::ptr_eq(
        &origin.inventory_revision,
        &state.navigator_saved_delete.inventory_revision,
    ) || state.active != origin.section
        || !may_prompt(state)
        || state.navigator_connection_menu.is_some()
        || tx
            .focused()
            .is_some_and(|key| !key.starts_with("navigator-delete-saved-"))
    {
        return;
    }
    let ring = tx.by_keys() || tx.focus_visible() || origin.ring;
    tx.focus(
        if tree {
            "navigator-connections".to_owned()
        } else {
            origin.row
        },
        ring,
    );
}

#[cfg(test)]
fn tick(state: &mut AppState) -> bool {
    tick_inner(state, None)
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    tick_inner(state, Some(tx))
}

fn tick_inner(state: &mut AppState, tx: Option<&mut Tx>) -> bool {
    let clear_notice = state.navigator_saved_delete.workspace_notice.is_some()
        && workspace_notice(state).is_none();
    if clear_notice {
        state.navigator_saved_delete.workspace_notice = None;
    }
    let invalid = match state.navigator_saved_delete.phase.as_ref() {
        Some(Phase::Prompt(_, id, name) | Phase::Preparing(_, id, name)) => {
            !current(state, id, name)
        }
        _ => false,
    };
    if invalid {
        state
            .navigator_saved_delete
            .cancel_unconfirmed(&mut *state.desktop);
        state.navigator_saved_delete.focus_origin = None;
    }
    let had_prompt = state.navigator_saved_delete.prompt().is_some();
    let settlement = state.navigator_saved_delete.poll(&mut *state.desktop);
    match settlement {
        Some(Settlement::Removed(id, name)) => {
            // Don't re-list (which can migrate credentials) and never remove a
            // different visible replacement that arrived while settling.
            remove_projection(state, &id, &name);
            if let (Some(tx), Some(origin)) = (tx, state.navigator_saved_delete.focus_origin.take())
            {
                restore_focus(state, tx, origin, true);
            }
            true
        }
        Some(Settlement::Connected(live, close, removal, projection)) => {
            match close {
                CloseOutcome::Closed | CloseOutcome::DetachedCleanupUnconfirmed => {
                    // A late receipt must not reset a replacement workspace or draft.
                    let detached = owns_idle_workspace(state, &live)
                        && state
                            .desktop
                            .native_connected_saved_delete_owner()
                            .is_none();
                    if detached {
                        state.disconnect();
                        if let (Some(tx), Some(origin)) =
                            (tx, state.navigator_saved_delete.focus_origin.take())
                        {
                            restore_focus(state, tx, origin, true);
                        }
                    }
                    if let Err(reason) = removal {
                        let message = if close == CloseOutcome::Closed {
                            format!("Connection closed; saved profile kept. {reason}")
                        } else {
                            "Session detached, but cleanup could not be confirmed. Saved profile kept.".into()
                        };
                        show_workspace_notice(state, live, detached, message);
                    }
                }
                _ => show_workspace_notice(
                    state,
                    live,
                    false,
                    "The session was not confirmed closed. Saved profile kept.".into(),
                ),
            }
            state.navigator_saved_delete.focus_origin = None;
            if let Some((id, name)) = projection {
                remove_projection(state, &id, &name);
            }
            true
        }
        Some(Settlement::Failed(message, live)) => {
            let origin = state.navigator_saved_delete.focus_origin.take();
            if let Some(live) = live {
                show_workspace_notice(state, live, false, message);
            } else {
                state.desktop_error = Some(message);
                if let (Some(tx), Some(origin)) = (tx, origin) {
                    restore_focus(state, tx, origin, false);
                }
            }
            true
        }
        None => {
            clear_notice || invalid || had_prompt != state.navigator_saved_delete.prompt().is_some()
        }
    }
}

fn remove_projection(state: &mut AppState, id: &str, name: &str) {
    if super::connection_menu::mounted_name(state, id) == Some(name) {
        state.forget_parked_redis(id);
        if let Some(rows) = &mut state.desktop_connections {
            rows.retain(|profile| profile.id != id);
        }
        state
            .recent_connection_ids
            .retain(|saved_id| saved_id != id);
    }
}

pub(crate) fn dialog(state: &AppState, dark: bool) -> Option<Dialog> {
    let (owner, id, name) = state.navigator_saved_delete.prompt()?;
    if !current(state, id, name) {
        return None;
    }
    let target = id.to_owned();
    let displayed = name.to_owned();
    let cancel_target = target.clone();
    let cancel_name = displayed.clone();
    let message = if crate::i18n::has("main.ctx.confirmDeleteConnection") {
        t("main.ctx.confirmDeleteConnection").replace("{name}", name)
    } else {
        format!("Delete the saved connection \"{name}\"? This cannot be undone.")
    };
    let live = state.navigator_saved_delete.live.clone();
    let message = if live.is_some() {
        let engine = state
            .desktop_connections
            .as_ref()
            .and_then(|rows| rows.iter().find(|row| row.id == id))
            .map(|row| row.engine.as_str());
        let notice = if engine == Some("sqlite") {
            "The current SQLite session will be closed first."
        } else {
            "The current database session will be closed first."
        };
        format!("{message} {notice}")
    } else {
        message
    };
    let k = kit(dark);
    let cancel = move |state: &mut AppState, tx: &mut Tx| {
        if !state
            .navigator_saved_delete
            .prompt()
            .is_some_and(|(active, _, _)| active == owner)
        {
            return;
        }
        let same = current(state, &cancel_target, &cancel_name);
        state
            .navigator_saved_delete
            .cancel(&mut *state.desktop, owner);
        if let Some(origin) = state.navigator_saved_delete.focus_origin.take() {
            if same {
                restore_focus(state, tx, origin, false);
            }
        }
    };
    let cancel_label = t("common.cancel");
    let confirm_label = t("common.confirm");
    let cancel_key = "navigator-delete-saved-cancel";
    let confirm_key = "navigator-delete-saved-confirm";
    let confirm = move |state: &mut AppState| {
        if !state
            .navigator_saved_delete
            .prompt()
            .is_some_and(|(active, _, _)| active == owner)
        {
            return;
        }
        let valid = current(state, &target, &displayed);
        if let Err(error) =
            state
                .navigator_saved_delete
                .confirm(&mut *state.desktop, owner, &target, valid)
        {
            if let Some(live) = &live {
                show_workspace_notice(state, live.clone(), false, error);
            } else {
                state.desktop_error = Some(error);
            }
        }
    };
    use crate::ui::{
        confirm_dialog::{desktop_footer_button, desktop_warning_footer_button},
        dialog::focused_enter,
    };
    let cancel_button = desktop_footer_button(
        crate::ui::button::regular(cancel_label, ButtonVariant::Ghost),
        cancel_label,
        k,
    )
    .key(cancel_key)
    .on_press_tx(cancel.clone());
    let confirm_button = desktop_warning_footer_button(
        crate::ui::button::regular(confirm_label, ButtonVariant::Danger).on_press(confirm.clone()),
        confirm_label,
        k,
    )
    .key(confirm_key);
    let cancel_from_keyboard = cancel.clone();
    Some(
        Dialog::new(
            "navigator-delete-saved-dialog",
            t("common.deleteConnection"),
        )
        .open(true)
        .open_epoch(owner.generation())
        .width(512.0)
        .fit()
        .header_pad((20.0, 17.5))
        .body_pad((20.0, 16.0))
        .footer_height(57.0)
        .body_max_height(448.0)
        .child(
            row()
                .w_full()
                .items_start()
                .gap(12.0)
                .child(
                    icon(&crate::icons::ICON_ALERT_TRIANGLE, 20.0)
                        .mt(2.0)
                        .color(k.c.warning.fg),
                )
                .child(
                    k.muted_text(message, crate::ui::typography::BODY)
                        .key("navigator-delete-saved-message")
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        )
        .footer(focused_enter(
            cancel_button,
            cancel_key.to_owned(),
            cancel_from_keyboard,
        ))
        .footer(focused_enter(
            confirm_button,
            confirm_key.to_owned(),
            move |state, _| confirm(state),
        ))
        .on_close_tx(cancel),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{
        native_saved_delete::Delivery, ColumnFilter, ColumnSort, ConnectionProfile, TablePage,
    };
    use rune::{Env, Runtime};
    use std::{cell::RefCell, rc::Rc};

    #[derive(Default)]
    struct Probe {
        receipt: Option<Delivery>,
        confirms: Vec<String>,
        cancels: usize,
        fail: bool,
        next_inventory: Option<Vec<ConnectionProfile>>,
    }

    struct Port(Rc<RefCell<Probe>>);
    datazen_ui_api::default_desktop_ports!(Port);

    impl datazen_ui_api::ports::ConnectionPort for Port {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(self
                .0
                .borrow_mut()
                .next_inventory
                .take()
                .expect("only the explicitly requested synthetic reload may list profiles"))
        }

        fn supports_native_saved_delete(&self) -> bool {
            true
        }

        fn begin_native_saved_delete(&mut self, request: Request) -> Result<(), Outcome> {
            let mut probe = self.0.borrow_mut();
            let owner = request.owner();
            let outcome = match request {
                Request::Prepare {
                    id, expected_name, ..
                } => Outcome::Prompt {
                    id,
                    name: expected_name,
                },
                Request::PrepareConnected { .. } | Request::ConfirmConnected { .. } => {
                    panic!("not a live fixture")
                }
                Request::Confirm { id, .. } => {
                    probe.confirms.push(id.clone());
                    if probe.fail {
                        Outcome::Failed("synthetic store failure".into())
                    } else {
                        Outcome::Removed { id }
                    }
                }
            };
            probe.receipt = Some(Delivery { owner, outcome });
            Ok(())
        }

        fn poll_native_saved_delete(&mut self) -> Option<Delivery> {
            self.0.borrow_mut().receipt.take()
        }

        fn cancel_native_saved_delete(&mut self, _: Owner) {
            self.0.borrow_mut().cancels += 1;
        }
    }

    impl datazen_ui_api::ports::TablePort for Port {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("must not read a table")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("must not write a table")
        }
    }

    impl DesktopAdapter for Port {}

    fn render(rt: &mut Runtime<AppState>) {
        for _ in 0..4 {
            rt.invalidate();
            rt.frame(1.0 / 60.0);
        }
    }

    fn press(rt: &mut Runtime<AppState>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        render(rt);
    }

    #[test]
    fn mounted_saved_delete_requires_current_confirmation_and_actual_success_receipt() {
        for scenario in ["cancel", "owner-changed", "failed", "removed", "reloaded"] {
            let mut app = AppState::default();
            app.desktop_connections = Some(
                ["decoy", "target"]
                    .map(|id| ConnectionProfile {
                        id: id.into(),
                        name: "Same name".into(),
                        engine: "sqlite".into(),
                        host: None,
                    })
                    .into_iter()
                    .collect(),
            );
            let mut rt = Runtime::new(
                app,
                crate::view,
                (1440.0, 900.0),
                Env {
                    system_dark: false,
                    scale: 1.0,
                },
            );
            render(&mut rt);
            let probe = Rc::new(RefCell::new(Probe {
                fail: scenario == "failed",
                ..Default::default()
            }));
            rt.state.desktop = Box::new(Port(probe.clone()));
            render(&mut rt);
            let (x, y) = rt.find("nav-conn-target").expect("mounted saved target");
            rt.secondary_down(x, y);
            rt.secondary_up(x, y);
            rt.settle_all();
            render(&mut rt);
            press(&mut rt, "navigator-connection-context-item0");
            assert!(tick(&mut rt.state));
            render(&mut rt);
            assert!(rt.find("navigator-delete-saved-confirm").is_some());
            assert!(probe.borrow().confirms.is_empty());
            match scenario {
                "cancel" => press(&mut rt, "navigator-delete-saved-cancel"),
                "owner-changed" => {
                    rt.state.active = Section::Settings;
                    assert!(tick(&mut rt.state));
                }
                _ => press(&mut rt, "navigator-delete-saved-confirm"),
            }
            // Before an actual terminal response, neither row can disappear.
            assert_eq!(rt.state.desktop_connections.as_ref().unwrap().len(), 2);
            if scenario == "reloaded" {
                // A newer successful list projection can legitimately contain
                // a replacement with the same literal ID and display name.
                let mut rows = rt.state.desktop_connections.clone().unwrap();
                rows[1].host = Some("synthetic-new-projection".into());
                probe.borrow_mut().next_inventory = Some(rows);
                rt.state.sync_desktop_connections();
            }
            tick(&mut rt.state);
            let rows = rt.state.desktop_connections.as_ref().unwrap();
            assert!(rows.iter().any(|row| row.id == "decoy"));
            assert_eq!(
                rows.iter().any(|row| row.id == "target"),
                scenario != "removed"
            );
            assert_eq!(
                probe
                    .borrow()
                    .confirms
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .as_slice(),
                if matches!(scenario, "removed" | "failed" | "reloaded") {
                    &["target"] as &[&str]
                } else {
                    &[]
                }
            );
            if scenario == "reloaded" {
                assert_eq!(rows[1].host.as_deref(), Some("synthetic-new-projection"));
            }
            if scenario == "failed" {
                assert_eq!(
                    rt.state.desktop_error.as_deref(),
                    Some("synthetic store failure")
                );
            }
            if matches!(scenario, "cancel" | "owner-changed") {
                assert_eq!(probe.borrow().cancels, 1);
            }
        }
    }
}
