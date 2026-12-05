//! Session-local Redis Overview history. Never records values, errors or regular key selection.
use std::{collections::VecDeque, time::Instant};

use datazen_ui_api::native_kv::{KvDetail, KvRead, KvReadKind, RedisKeyType};
use rune::{col, row, text, tok::{self, type_}, El, Tx};

use crate::state_def::AppState;

const CAP: usize = 10;
const VISIBLE: usize = 3;
const MAX_KEY_BYTES: usize = 1024;

fn valid_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= MAX_KEY_BYTES && !key.chars().any(char::is_control)
}

struct Entry {
    id: u64,
    db: u32,
    key: String,
    kind: RedisKeyType,
    visited: Instant,
}

#[derive(Default)]
pub(super) struct State {
    next_entry: u64,
    pending: Option<KvRead>,
    entries: VecDeque<Entry>,
}

impl State {
    /// Arm only after explicit Overview navigation has activated the exact DB tab.
    /// Caller retains the ordinary connection, generation and pane ownership checks.
    pub(super) fn begin(&mut self, request: &KvRead) {
        self.cancel();
        if request.db_index.is_some()
            && matches!(&request.kind, KvReadKind::Detail { key }
                if valid_key(key))
        {
            self.pending = Some(request.clone());
        }
    }

    /// Called only from the accepted foreground detail path; `None` denotes failure.
    pub(super) fn finish(&mut self, request: &KvRead, detail: Option<&KvDetail>, now: Instant) {
        if self.pending.as_ref() != Some(request) {
            return;
        }
        self.cancel();
        let (Some(db), KvReadKind::Detail { key }, Some(detail)) =
            (request.db_index, &request.kind, detail) else { return };
        let kind = match detail.key_type.as_str() {
            "none" | "" => return,
            "string" => RedisKeyType::String,
            "hash" => RedisKeyType::Hash,
            "list" => RedisKeyType::List,
            "set" => RedisKeyType::Set,
            "zset" => RedisKeyType::SortedSet,
            "stream" => RedisKeyType::Stream,
            _ => RedisKeyType::Any,
        };
        self.entries.retain(|item| item.db != db || item.key != *key);
        self.next_entry = self.next_entry.wrapping_add(1);
        self.entries.push_front(Entry { id: self.next_entry, db, key: key.clone(), kind, visited: now });
        self.entries.truncate(CAP);
    }

    /// Cancel whenever the foreground pane/explicit target changes before completion.
    pub(super) fn cancel(&mut self) {
        self.pending = None;
    }

    pub(super) fn clear(&mut self) {
        self.cancel();
        self.entries.clear();
        // Keep the sequence: a callback rendered before Clear cannot alias a new row.
    }

    /// Resolve within the current visible list, never in a stale captured key payload.
    pub(super) fn target(&self, id: u64) -> Option<(u32, &str)> {
        self.entries.iter().take(VISIBLE).find(|e| e.id == id)
            .map(|e| (e.db, e.key.as_str()))
    }
}

fn current_overview<'a>(app: &'a AppState, owner: (&str, u32)) -> Option<&'a super::KvWorkbench> {
    if app.active != crate::types::Section::Workspace || app.connect_loading.is_some()
        || app.desktop_connection.as_deref() != Some(owner.0)
        || app.navigator_value_search_session_generation != Some(owner.1)
    {
        return None;
    }
    app.native_kv.as_ref().filter(|vm| vm.tab_owner() == owner && vm.overview_visible)
}

impl AppState {
    /// Shared exact-key jump from Overview Big Keys or Recently browsed keys.
    /// Never called by the regular key-browser selection or a background read.
    pub(super) fn kv_jump_overview_key(&mut self, owner: (&str, u32), db: u32, key: String) -> bool {
        if !valid_key(&key) || !current_overview(self, owner)
            .is_some_and(|vm| (!vm.cluster || db == 0) && vm.databases.contains(&db))
        {
            return false;
        }
        self.kv_choose_db(db);
        let activated = self.native_kv.as_ref().is_some_and(|vm| {
            vm.tab_owner() == owner && !vm.overview_visible
                && vm.database_tabs().any(|(index, _, active)| index == db && active)
        });
        if !activated || !self.kv_show_tools(None) {
            return false;
        }
        let Some(vm) = self.native_kv.as_mut() else { return false };
        let request = vm.select(key);
        vm.overview_recent.begin(&request);
        self.dispatch_kv(request);
        true
    }
}

pub(super) fn mounted_view(state: &super::KvWorkbench, theme: tok::Theme, dark: bool) -> El {
    let (owner, generation) = state.tab_owner();
    let clear_owner = owner.to_owned();
    let row_owner = owner.to_owned();
    let epoch = state.overview_epoch;
    view(&state.overview_recent, theme, dark, Instant::now(), move |s, id, tx| {
        let owner = (row_owner.as_str(), generation);
        let target = current_overview(s, owner).filter(|vm| vm.overview_epoch == epoch)
            .and_then(|vm| vm.overview_recent.target(id))
            .map(|(db, key)| (db, key.to_owned()));
        if let Some((db, key)) = target {
            if s.kv_jump_overview_key(owner, db, key) {
                tx.focus("native-kv-tab-details", tx.by_keys());
            }
        }
    }, move |s, tx| {
        let owner = (clear_owner.as_str(), generation);
        if current_overview(s, owner).is_some_and(|vm| vm.overview_epoch == epoch) {
            if let Some(vm) = s.native_kv.as_mut() {
                vm.overview_recent.clear();
                tx.focus("native-kv-overview-refresh", tx.by_keys());
            }
        }
    })
}

fn elapsed_label(now: Instant, visited: Instant) -> String {
    let seconds = now.saturating_duration_since(visited).as_secs();
    match seconds {
        0..=4 => "just now".into(),
        5..=59 => format!("{seconds}s ago"),
        60..=3599 => format!("{}m ago", seconds / 60),
        3600..=86399 => format!("{}h ago", seconds / 3600),
        _ => format!("{}d ago", seconds / 86400),
    }
}

/// Row and Clear handlers must revalidate the mounted Overview/connection owner.
/// An opaque row ID permits lookup after validation without copying a key into a callback.
pub(super) fn view(
    state: &State,
    theme: tok::Theme,
    dark: bool,
    now: Instant,
    open: impl Fn(&mut AppState, u64, &mut Tx) + Clone + 'static,
    clear: impl Fn(&mut AppState, &mut Tx) + Clone + 'static,
) -> El {
    let kit = crate::ui::kit::kit(dark);
    let heading = row().w_full().min_w(0.0).gap(4.0).center_y()
        .child(text("Recently browsed keys").font(type_::LABEL).min_w(0.0).grow(1.0).truncate());
    let result = col().key("native-kv-overview-recent").w_full().min_w(0.0).gap(4.0);
    if state.entries.is_empty() {
        return result.child(heading).child(text("No recently browsed keys.").color(theme.text_secondary).wrap());
    }
    let clear_key = "native-kv-overview-recent-clear";
    let clear_button = super::control(clear_key, "Clear", theme).on_press_tx(clear.clone());
    let heading = heading.child(crate::ui::dialog::focused_enter(clear_button, clear_key.to_owned(), clear));
    let mut result = result.child(heading);
    for entry in state.entries.iter().take(VISIBLE) {
        let id = entry.id;
        let key = format!("native-kv-overview-recent-{id}");
        let kind = entry.kind.token().unwrap_or("unknown");
        let db = format!("DB {}", entry.db);
        let age = elapsed_label(now, entry.visited);
        let click = open.clone();
        let action = move |s: &mut AppState, tx: &mut Tx| click(s, id, tx);
        let item = row().key(key.clone()).role("button").focusable(true)
            .label(format!("Open {} in {db}, {kind}, {age}", entry.key))
            .h(27.0).w_full().min_w(0.0).px(4.0).gap(4.0).center_y()
            .hover(kit.c.surface_raised).focus_ring(2.0, 0.0, kit.c.border_focus)
            .child(text(entry.key.clone()).min_w(0.0).grow(1.0).truncate())
            .child(text(format!("{kind} · {db} · {age}")).font(type_::LABEL).color(theme.text_secondary))
            .on_press_tx(action.clone());
        result = result.child(crate::ui::dialog::focused_enter(item, key, action));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(id: u64, db: u32, key: &str) -> KvRead {
        KvRead {
            connection_id: "fixture".into(),
            session_generation: 1,
            request_id: id,
            db_index: Some(db),
            kind: KvReadKind::Detail { key: key.into() },
        }
    }

    fn detail() -> KvDetail {
        KvDetail {
            key_type: "string".into(), ttl: -1, preview: "not retained".into(),
            string_edit: None, string_hex: None, list_has_next: false,
            collection_preview: None, hash_fields: vec![], collection_edits: vec![],
        }
    }

    fn visit(state: &mut State, id: u64, db: u32, key: &str) {
        let r = request(id, db, key);
        state.begin(&r);
        state.finish(&r, Some(&detail()), Instant::now());
    }

    #[test]
    fn exact_admission_only_once() {
        let mut state = State::default();
        let r = request(1, 2, " real key ");
        let now = Instant::now();
        state.finish(&r, Some(&detail()), now);
        assert!(state.entries.is_empty());
        state.begin(&r);
        let mut stale = r.clone();
        stale.session_generation += 1;
        state.finish(&stale, Some(&detail()), now);
        assert!(state.entries.is_empty());
        state.finish(&r, Some(&detail()), now);
        state.finish(&r, Some(&detail()), now);
        assert_eq!(state.entries.len(), 1);
        assert_eq!(state.target(1), Some((2, " real key ")));
    }

    #[test]
    fn caps_rows_deduplicates_only_same_db_and_clear_retires_old_rows() {
        let mut state = State::default();
        visit(&mut state, 1, 0, "shared");
        visit(&mut state, 2, 2, "shared");
        visit(&mut state, 3, 2, "shared");
        assert_eq!(state.entries.len(), 2);
        assert_eq!(state.target(3), Some((2, "shared")));
        assert_eq!(state.target(1), Some((0, "shared")));
        for n in 4..=14 {
            visit(&mut state, n, 0, &format!("key-{n}"));
        }
        assert_eq!(state.entries.len(), 10);
        assert!(state.target(11).is_none());
        assert!(state.target(12).is_some());
        state.clear();
        visit(&mut state, 15, 0, "new");
        assert!(state.target(14).is_none());
        assert_eq!(state.target(15), Some((0, "new")));
    }

    #[test]
    fn rejects_failed_control_and_cancelled() {
        let mut state = State::default();
        let r = request(1, 0, "allowed");
        let now = Instant::now();
        state.begin(&r);
        state.finish(&r, None, now);
        state.finish(&r, Some(&detail()), now);
        state.begin(&r);
        state.clear();
        state.finish(&r, Some(&detail()), now);
        visit(&mut state, 2, 0, "not\nallowed");
        visit(&mut state, 3, 0, &"中".repeat(350));
        assert!(state.entries.is_empty());
    }
}
