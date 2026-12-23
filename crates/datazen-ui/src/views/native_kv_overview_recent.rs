//! Redis Overview history, with a session-only fallback. Never records values, errors or regular key selection.
use std::{
    collections::VecDeque,
    time::{SystemTime, UNIX_EPOCH},
};

use datazen_ui_api::native_kv::{
    KvDetail, KvOverviewRecentEntry, KvOverviewRecentOp as Op, KvOverviewRecentReply as Reply,
    KvRead, KvReadKind, KvReply, RedisKeyType,
};
use rune::{
    col, row, text,
    tok::{self, type_},
    El, Tx,
};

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
    visited: u64,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Unknown,
    Durable,
    SessionOnly,
    Unavailable,
}

#[derive(Default)]
pub(super) struct State {
    next_entry: u64,
    pending: Option<KvRead>,
    entries: VecDeque<Entry>,
    mode: Mode,
    control: Option<KvRead>,
    confirm: Option<KvRead>,
    load_from: u64,
    notice: Option<&'static str>,
}

impl State {
    /// Arm only after explicit Overview navigation has activated the exact DB tab.
    /// Caller retains the ordinary connection, generation and pane ownership checks.
    pub(super) fn begin(&mut self, request: &KvRead) {
        self.cancel();
        if request.db_index.is_some()
            && matches!(&request.kind, KvReadKind::OverviewDetail { key }
                if valid_key(key))
        {
            self.pending = Some(request.clone());
        }
    }

    /// Called only from the accepted foreground detail path; `None` denotes failure.
    pub(super) fn finish(&mut self, request: &KvRead, detail: Option<&KvDetail>, now: u64) -> bool {
        if self.pending.as_ref() != Some(request) {
            return false;
        }
        self.cancel();
        let (Some(db), KvReadKind::OverviewDetail { key }, Some(detail)) =
            (request.db_index, &request.kind, detail)
        else {
            return false;
        };
        if detail.ttl == -2 {
            return false;
        }
        let kind = match detail.key_type.as_str() {
            "none" | "" => return false,
            "string" => RedisKeyType::String,
            "hash" => RedisKeyType::Hash,
            "list" => RedisKeyType::List,
            "set" => RedisKeyType::Set,
            "zset" => RedisKeyType::SortedSet,
            "stream" => RedisKeyType::Stream,
            _ => RedisKeyType::Any,
        };
        self.add(db, key.clone(), kind, now);
        matches!(self.mode, Mode::Unknown | Mode::Durable)
    }

    fn add(&mut self, db: u32, key: String, kind: RedisKeyType, visited: u64) {
        self.entries.retain(|item| item.db != db || item.key != key);
        self.next_entry = self.next_entry.wrapping_add(1);
        self.entries.push_front(Entry {
            id: self.next_entry,
            db,
            key,
            kind,
            visited,
        });
        self.entries.truncate(CAP);
    }

    pub(super) fn needs_load(&self) -> bool {
        self.mode == Mode::Unknown && self.control.is_none()
    }

    fn waiting_control(&self) -> bool {
        self.control.is_some()
    }

    fn clearing(&self) -> bool {
        self.control
            .as_ref()
            .is_some_and(|r| r.kind == KvReadKind::OverviewRecent(Op::Clear))
    }

    pub(super) fn suspend(&mut self) {
        self.cancel();
        self.mode = Mode::Unknown;
        self.control = None;
        self.confirm = None;
        self.notice = None;
    }

    fn start(&mut self, request: &KvRead, op: Op) {
        match op {
            Op::Load => {
                self.load_from = self.next_entry;
                self.control = Some(request.clone());
            }
            Op::Clear => {
                self.cancel();
                self.confirm = None;
                self.notice = None;
                self.control = Some(request.clone());
            }
            Op::ConfirmVisit { .. } => self.confirm = Some(request.clone()),
        }
    }

    pub(super) fn receive(&mut self, request: &KvRead, result: Result<KvReply, String>) {
        let KvReadKind::OverviewRecent(op) = &request.kind else {
            return;
        };
        let reply = match result {
            Ok(KvReply::OverviewRecent(reply)) => reply,
            _ => Reply::Unavailable,
        };
        if matches!(op, Op::ConfirmVisit { .. }) {
            if self.confirm.as_ref() != Some(request) {
                return;
            }
            self.confirm = None;
            if !matches!(reply, Reply::VisitSaved | Reply::SessionOnly) {
                self.notice = Some("This visit could not be saved.");
            }
            return;
        }
        if self.control.as_ref() != Some(request) {
            return;
        }
        self.control = None;
        match (op, reply) {
            (Op::Load, Reply::Loaded(entries))
                if entries.len() <= CAP
                    && entries
                        .iter()
                        .all(|e| valid_key(&e.key) && e.visited_ms > 0) =>
            {
                self.mode = Mode::Durable;
                self.merge_load(entries);
            }
            (Op::Load, Reply::SessionOnly) => self.mode = Mode::SessionOnly,
            (Op::Load, _) => self.mode = Mode::Unavailable,
            (Op::Clear, Reply::Cleared) => self.clear(),
            // Do not report a successful durable Clear on storage errors.
            (Op::Clear, _) => {
                self.notice = Some("Saved recently browsed keys could not be cleared. Try again.")
            }
            _ => {}
        }
    }

    fn merge_load(&mut self, entries: Vec<KvOverviewRecentEntry>) {
        // Keep only visits completed after this load began, ahead of the
        // authoritative snapshot. In particular, a Clear during suspension
        // cannot be undone by rows left in this workbench's RAM.
        let fresh: Vec<_> = self
            .entries
            .drain(..)
            .filter(|e| e.id > self.load_from)
            .collect();
        for e in entries.into_iter().rev() {
            self.add(e.db, e.key, e.kind, e.visited_ms);
        }
        for e in fresh.into_iter().rev() {
            self.add(e.db, e.key, e.kind, e.visited);
        }
    }

    /// Cancel whenever the foreground pane/explicit target changes before completion.
    pub(super) fn cancel(&mut self) {
        self.pending = None;
    }

    pub(super) fn clear(&mut self) {
        self.cancel();
        self.entries.clear();
        self.notice = None;
        // Keep the sequence: a callback rendered before Clear cannot alias a new row.
    }

    /// Resolve within the current visible list, never in a stale captured key payload.
    pub(super) fn target(&self, id: u64) -> Option<(u32, &str)> {
        self.entries
            .iter()
            .take(VISIBLE)
            .find(|e| e.id == id)
            .map(|e| (e.db, e.key.as_str()))
    }
}

impl super::KvWorkbench {
    pub(super) fn recent_request(&mut self, op: Op) -> KvRead {
        let mut request = self.request(KvReadKind::OverviewRecent(op));
        request.db_index = None;
        self.overview_recent.start(&request, op);
        request
    }

    pub(super) fn load_overview_recent(&mut self) -> Option<KvRead> {
        (self.lease_confirmed && self.overview_visible && self.overview_recent.needs_load())
            .then(|| self.recent_request(Op::Load))
    }
}

fn current_overview<'a>(app: &'a AppState, owner: (&str, u32)) -> Option<&'a super::KvWorkbench> {
    if app.active != crate::types::Section::Workspace
        || app.connect_loading.is_some()
        || app.desktop_connection.as_deref() != Some(owner.0)
        || app.navigator_value_search_session_generation != Some(owner.1)
    {
        return None;
    }
    app.native_kv
        .as_ref()
        .filter(|vm| vm.tab_owner() == owner && vm.overview_visible)
}

impl AppState {
    /// Shared exact-key jump from Overview Big Keys or Recently browsed keys.
    /// Never called by the regular key-browser selection or a background read.
    pub(super) fn kv_jump_overview_key(
        &mut self,
        owner: (&str, u32),
        db: u32,
        key: String,
    ) -> bool {
        if !valid_key(&key)
            || !current_overview(self, owner).is_some_and(|vm| {
                !vm.overview_recent.clearing()
                    && (!vm.cluster || db == 0)
                    && vm.databases.contains(&db)
            })
        {
            return false;
        }
        self.kv_choose_db(db);
        let activated = self.native_kv.as_ref().is_some_and(|vm| {
            vm.tab_owner() == owner
                && !vm.overview_visible
                && vm
                    .database_tabs()
                    .any(|(index, _, active)| index == db && active)
        });
        if !activated || !self.kv_show_tools(None) {
            return false;
        }
        let Some(vm) = self.native_kv.as_mut() else {
            return false;
        };
        let mut request = vm.select(key.clone());
        request.kind = KvReadKind::OverviewDetail { key };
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
    view(
        &state.overview_recent,
        theme,
        dark,
        now_ms(),
        move |s, id, tx| {
            let owner = (row_owner.as_str(), generation);
            let target = current_overview(s, owner)
                .filter(|vm| vm.overview_epoch == epoch)
                .and_then(|vm| vm.overview_recent.target(id))
                .map(|(db, key)| (db, key.to_owned()));
            if let Some((db, key)) = target {
                if s.kv_jump_overview_key(owner, db, key) {
                    tx.focus("native-kv-tab-details", tx.by_keys());
                }
            }
        },
        move |s, tx| {
            let owner = (clear_owner.as_str(), generation);
            if current_overview(s, owner).is_some_and(|vm| vm.overview_epoch == epoch) {
                let Some(vm) = s.native_kv.as_mut() else {
                    return;
                };
                if vm.overview_recent.waiting_control() {
                    return;
                }
                if vm.overview_recent.mode == Mode::Durable {
                    let request = vm.recent_request(Op::Clear);
                    s.dispatch_kv(request);
                } else {
                    vm.overview_recent.clear();
                }
                tx.focus("native-kv-overview-refresh", tx.by_keys());
            }
        },
    )
    .padding(10.0)
}

pub(super) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|when| when.as_millis().min(u64::MAX as u128) as u64)
        .unwrap_or(0)
}

fn elapsed_label(now: u64, visited: u64) -> String {
    let seconds = now.saturating_sub(visited) / 1000;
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
    now: u64,
    open: impl Fn(&mut AppState, u64, &mut Tx) + Clone + 'static,
    clear: impl Fn(&mut AppState, &mut Tx) + Clone + 'static,
) -> El {
    let kit = crate::ui::kit::kit(dark);
    let heading = row().w_full().min_w(0.0).gap(4.0).center_y().child(
        text("Recently browsed keys")
            .key("native-kv-overview-recent-heading")
            .font(rune::TextStyle::new(11.0, 600.0).lh(14.0).tracking(0.45))
            .text_case(rune::TextCase::Uppercase)
            .color(kit.c.text_base)
            .min_w(0.0)
            .grow(1.0)
            .truncate(),
    );
    let result = col()
        .key("native-kv-overview-recent")
        .w_full()
        .min_w(0.0)
        .gap(6.0);
    let notice = state.notice.or_else(|| {
        if state.clearing() {
            Some("Clearing saved recently browsed keys…")
        } else if state.mode == Mode::Unavailable {
            Some("Saved history is unavailable. Showing this session’s keys.")
        } else {
            None
        }
    });
    let result = result.children(notice.map(|message| {
        text(message)
            .key("native-kv-overview-recent-status")
            .color(kit.c.text_muted)
            .wrap()
    }));
    if state.entries.is_empty() {
        return result.child(heading).child(
            text("Keys you open will be listed here for quick access.")
                .key("native-kv-overview-recent-empty")
                .color(kit.c.text_muted)
                .wrap(),
        );
    }
    let clear_key = "native-kv-overview-recent-clear";
    let clear_theme = tok::Theme {
        text: kit.c.text_base,
        control_off: kit.c.surface_raised,
        ..theme
    };
    let clear_button = super::control(clear_key, "Clear", clear_theme)
        .focus_ring(2.0, 0.0, kit.c.border_focus)
        .on_press_tx(clear.clone());
    let heading = if state.waiting_control() {
        heading
    } else {
        heading.child(crate::ui::dialog::focused_enter(
            clear_button,
            clear_key.to_owned(),
            clear,
        ))
    };
    let mut result = result.child(heading);
    for entry in state.entries.iter().take(VISIBLE) {
        let id = entry.id;
        let key = format!("native-kv-overview-recent-{id}");
        let kind = entry.kind.token().unwrap_or("unknown");
        let db = format!("DB {}", entry.db);
        let age = elapsed_label(now, entry.visited);
        let click = open.clone();
        let action = move |s: &mut AppState, tx: &mut Tx| click(s, id, tx);
        let item = row()
            .key(key.clone())
            .role("button")
            .focusable(true)
            .label(format!("Open {} in {db}, {kind}, {age}", entry.key))
            .h(27.0)
            .w_full()
            .min_w(0.0)
            .px(4.0)
            .gap(4.0)
            .center_y()
            .hover(kit.c.surface_raised)
            .focus_ring(2.0, 0.0, kit.c.border_focus)
            .child(
                text(entry.key.clone())
                    .color(kit.c.text_base)
                    .min_w(0.0)
                    .grow(1.0)
                    .truncate(),
            )
            .child(
                text(format!("{kind} · {db} · {age}"))
                    .font(type_::LABEL)
                    .color(kit.c.text_muted),
            )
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
            kind: KvReadKind::OverviewDetail { key: key.into() },
        }
    }

    fn detail() -> KvDetail {
        KvDetail {
            key_type: "string".into(),
            ttl: -1,
            preview: "not retained".into(),
            string_edit: None,
            string_hex: None,
            list_has_next: false,
            collection_preview: None,
            hash_fields: vec![],
            collection_edits: vec![],
        }
    }

    fn visit(state: &mut State, id: u64, db: u32, key: &str) {
        let r = request(id, db, key);
        state.begin(&r);
        state.finish(&r, Some(&detail()), now_ms());
    }

    #[test]
    fn exact_admission_only_once() {
        let mut state = State::default();
        let r = request(1, 2, " real key ");
        let now = now_ms();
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

    fn control(id: u64, op: Op) -> KvRead {
        let mut r = request(id, 0, "not copied");
        r.db_index = None;
        r.kind = KvReadKind::OverviewRecent(op);
        r
    }

    #[test]
    fn durable_clear_needs_exact_ack_and_stale_load_cannot_restore_rows() {
        let mut state = State::default();
        let load = control(1, Op::Load);
        state.start(&load, Op::Load);
        state.receive(
            &load,
            Ok(KvReply::OverviewRecent(Reply::Loaded(vec![
                KvOverviewRecentEntry {
                    db: 2,
                    key: "existing".into(),
                    kind: RedisKeyType::String,
                    visited_ms: 1,
                },
            ]))),
        );
        let clear = control(2, Op::Clear);
        state.start(&clear, Op::Clear);
        assert!(state.clearing());
        state.receive(
            &control(3, Op::Clear),
            Ok(KvReply::OverviewRecent(Reply::Cleared)),
        );
        assert_eq!(state.entries.len(), 1);
        state.receive(&clear, Ok(KvReply::OverviewRecent(Reply::Unavailable)));
        assert_eq!(state.entries.len(), 1);
        assert!(state.notice.is_some());
        let clear = control(4, Op::Clear);
        state.start(&clear, Op::Clear);
        state.receive(&clear, Ok(KvReply::OverviewRecent(Reply::Cleared)));
        state.receive(
            &load,
            Ok(KvReply::OverviewRecent(Reply::Loaded(Vec::new()))),
        );
        assert!(state.entries.is_empty());
        assert!(state.notice.is_none());
    }

    #[test]
    fn load_merges_only_fresh_visits_and_session_only_still_records() {
        let mut state = State::default();
        visit(&mut state, 1, 0, "old paused row");
        state.suspend();
        let load = control(2, Op::Load);
        state.start(&load, Op::Load);
        visit(&mut state, 3, 0, "fresh key");
        state.receive(
            &load,
            Ok(KvReply::OverviewRecent(Reply::Loaded(vec![
                KvOverviewRecentEntry {
                    db: 2,
                    key: "persisted".into(),
                    kind: RedisKeyType::Hash,
                    visited_ms: 1,
                },
            ]))),
        );
        assert_eq!(
            state
                .entries
                .iter()
                .map(|e| e.key.as_str())
                .collect::<Vec<_>>(),
            vec!["fresh key", "persisted"]
        );
        state.suspend();
        let load = control(4, Op::Load);
        state.start(&load, Op::Load);
        state.receive(&load, Ok(KvReply::OverviewRecent(Reply::SessionOnly)));
        let r = request(5, 2, "ram");
        state.begin(&r);
        assert!(!state.finish(&r, Some(&detail()), now_ms()));
        assert_eq!(state.entries.front().unwrap().key, "ram");
    }

    #[test]
    fn rejects_failed_control_and_cancelled() {
        let mut state = State::default();
        let r = request(1, 0, "allowed");
        let now = now_ms();
        state.begin(&r);
        state.finish(&r, None, now);
        state.finish(&r, Some(&detail()), now);
        state.begin(&r);
        state.clear();
        state.finish(&r, Some(&detail()), now);
        state.begin(&r);
        let missing = KvDetail {
            ttl: -2,
            ..detail()
        };
        assert!(!state.finish(&r, Some(&missing), now));
        visit(&mut state, 2, 0, "not\nallowed");
        visit(&mut state, 3, 0, &"中".repeat(350));
        assert!(state.entries.is_empty());
    }
}
