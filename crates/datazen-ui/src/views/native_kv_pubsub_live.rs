//! Foreground snapshots are always attributed to the exact local pane incarnation.
use super::{AppState, KvPubSubAction, KvRead, KvReadKind, KvReply, TextEdit};
use datazen_ui_api::native_kv::{KvPubSubGroup, KvPubSubMessage};
use rune::Tx;
use std::{collections::BTreeSet, time::Duration};

type Pane = (u32, u64);

#[derive(Default)]
pub(super) struct Live {
    pub(super) rows: Vec<KvPubSubMessage>,
    pub(super) groups: Vec<KvPubSubGroup>,
    pub(super) filter: TextEdit,
    pub(super) error: Option<String>,
    owner: Option<Pane>,
    opened: BTreeSet<Pane>,
    high_water: u64,
    cleared_through: u64,
    pending: Option<KvRead>,
    due: Option<f64>,
}

impl Live {
    pub(super) fn opened(&self, db: u32, pane: u64) -> bool { self.opened.contains(&(db, pane)) }
    pub(super) fn forget(&mut self, db: u32, pane: u64) {
        self.opened.remove(&(db, pane));
        if self.owner == Some((db, pane)) { self.show(None); }
    }
    pub(super) fn operation_pending(&self) -> bool {
        self.pending.as_ref().is_some_and(|r| !matches!(&r.kind,
            KvReadKind::PubSubGroups { action: KvPubSubAction::Read, .. }))
    }
    pub(super) fn show(&mut self, owner: Option<Pane>) {
        if self.owner != owner {
            self.owner = owner;
            self.groups.clear();
            self.rows.clear();
            self.filter = TextEdit::default();
            self.error = None;
            self.high_water = 0;
            self.cleared_through = 0;
            self.due = owner.filter(|pane| self.opened.contains(pane)).map(|_| 0.0);
        }
    }
    pub(super) fn start(&mut self, request: KvRead, pane: Pane) {
        self.show(Some(pane));
        self.opened.insert(pane);
        // An explicit FIFO operation supersedes a pending read visually.
        self.pending = Some(request);
        self.error = None;
    }
    pub(super) fn clear(&mut self) {
        self.cleared_through = self.high_water;
        self.rows.clear();
    }
    pub(super) fn receive(&mut self, request: &KvRead, pane: u64, owner: Option<Pane>, result: Result<KvReply, String>) {
        if self.pending.as_ref() != Some(request) { return; }
        self.pending = None;
        if request.db_index.map(|db| (db, pane)) != owner || self.owner != owner {
            // Re-read authority if the user navigates back.
            self.due = self.owner.filter(|pane| self.opened.contains(pane)).map(|_| 0.0);
            return;
        }
        match result {
            Ok(KvReply::PubSubGroups(snapshot)) => {
                self.groups = snapshot.groups;
                self.high_water = self.high_water.max(snapshot.messages.high_water);
                self.rows = snapshot.messages.rows.into_iter().filter(|row| row.id > self.cleared_through).collect();
                self.due = (!self.groups.is_empty()).then_some(0.0);
                self.error = None;
            }
            Err(error) => { self.due = None; self.error = Some(error); }
            _ => { self.due = None; self.error = Some("Unexpected Redis subscription response.".into()); }
        }
    }
}

pub(crate) fn poll(state: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    let Some(vm) = &mut state.native_kv else { return false; };
    let active = state.active == crate::types::Section::Workspace
        && state.connect_loading.is_none()
        && state.desktop_connection.as_ref() == Some(&vm.connection_id)
        && state.navigator_value_search_session_generation == Some(vm.session_generation);
    let owner = active.then(|| vm.pubsub_pane()).flatten();
    vm.pubsub.show(owner);
    let (Some((db, pane)), Some(due)) = (owner, vm.pubsub.due) else { return false; };
    if vm.pubsub.pending.is_some() { tx.wake_after(Duration::from_millis(100)); return false; }
    if due == 0.0 {
        vm.pubsub.due = Some(now + 0.5);
        tx.wake_after(Duration::from_millis(500));
        return false;
    }
    if now < due { tx.wake_after(Duration::from_secs_f64(due - now)); return false; }
    let mut request = vm.request(KvReadKind::PubSubGroups { pane, action: KvPubSubAction::Read });
    request.db_index = Some(db);
    vm.pubsub.start(request.clone(), (db, pane));
    state.dispatch_kv(request);
    tx.wake_after(Duration::from_millis(100));
    true
}
