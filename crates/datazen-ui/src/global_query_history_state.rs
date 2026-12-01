//! Connections Home history reader and explicitly reviewed local clear.
//! Never connects to a database, executes SQL, or opens a file dialog.

use datazen_ui_api::{
    AdapterJob, GlobalQueryHistoryEpoch, GlobalQueryHistoryOrder, GlobalQueryHistoryPage,
    GlobalQueryHistoryRequest,
};
use rune::{El, TextEdit, Tx};
use datazen_ui_api::native_query_retention::{Choice, Nonce, Outcome, Owner, Request, Surface};

use crate::components::history::{
    global_query_history_dialog::{
        GlobalHistoryEntry, GlobalHistoryVm, GlobalQueryHistoryDialog, HistoryPageVm,
    },
    HistoryConnectionOption, HistoryEntryVm, HistoryFilterOpen, HistoryQueryState, HistoryRange,
    HistorySort,
};
use crate::{state_def::AppState, types::Section};

pub(crate) struct GlobalQueryHistoryState {
    vm: GlobalHistoryVm,
    search: TextEdit,
    epoch: GlobalQueryHistoryEpoch,
    clear: Option<ClearFlight>,
    clear_serial: u64,
}

enum ClearStage { Reviewing, Reviewed(Nonce), Confirming, Canceling }
struct ClearFlight { owner: Owner, stage: ClearStage, abandoned: bool }

impl Default for GlobalQueryHistoryState {
    fn default() -> Self {
        Self {
            vm: GlobalHistoryVm::default(),
            search: TextEdit::new(""),
            clear: None,
            clear_serial: 0,
            epoch: GlobalQueryHistoryEpoch::default(),
        }
    }
}

impl GlobalQueryHistoryState {
    fn matches_clear_opener(&self, epoch: u64, serial: u64) -> bool {
        self.vm.open && self.vm.open_epoch == epoch && self.clear_serial == serial && self.clear.is_none()
    }

    fn matches_clear_review(&self, owner: Owner, nonce: &Nonce) -> bool {
        self.vm.open && self.vm.confirm_clear && self.vm.open_epoch == owner.epoch
            && self.clear.as_ref().is_some_and(|f|
                !f.abandoned && f.owner == owner && matches!(&f.stage, ClearStage::Reviewed(current) if current == nonce))
    }

    fn invalidate(&mut self) -> GlobalQueryHistoryEpoch {
        self.epoch.0 = self.epoch.0.wrapping_add(1);
        self.epoch
    }

    fn deliver(&mut self, epoch: GlobalQueryHistoryEpoch, result: Result<GlobalQueryHistoryPage, String>) {
        if !self.vm.open || self.epoch != epoch || !self.vm.loading {
            return;
        }
        self.vm.loading = false;
        match result {
            Ok(page) => {
                self.vm.page.total = usize::try_from(page.total).unwrap_or(usize::MAX);
                self.vm.page.entries = page.entries.into_iter().map(|row| GlobalHistoryEntry {
                    connection_id: row.connection_id,
                    entry: HistoryEntryVm {
                        id: row.record.id,
                        executed_at: row.record.executed_at,
                        database: row.record.database,
                        schema: row.schema,
                        sql: row.record.sql,
                        success: row.record.success,
                        error_message: row.record.error_message,
                        execution_time_ms: row.execution_time_ms,
                        rows_affected: row.rows_affected,
                    },
                }).collect();
            }
            Err(_) => self.vm.error_key = Some("query.historyLoadFailed"),
        }
    }
}

impl AppState {
    pub(crate) fn global_query_history_active(&self) -> bool {
        self.global_query_history.vm.open && self.active == Section::Connections
            && self.home_slot.is_none()
    }

    pub(crate) fn open_global_query_history(&mut self) {
        if self.active != Section::Connections || self.home_slot.is_some()
            || !self.desktop.supports_global_query_history() || self.global_query_history.vm.open
        {
            return;
        }
        let connections = self.visible_connections().into_iter().map(|profile| {
            HistoryConnectionOption { id: profile.id, name: profile.name }
        }).collect();
        let history = &mut self.global_query_history;
        let open_epoch = history.invalidate().0;
        history.vm = GlobalHistoryVm { open: true, open_epoch, connections, ..Default::default() };
        history.search = TextEdit::new("");
        self.read_global_query_history();
    }

    fn close_global_query_history(&mut self) {
        self.cancel_global_history_clear();
        let history = &mut self.global_query_history;
        history.invalidate();
        history.vm = GlobalHistoryVm::default();
        history.search = TextEdit::new("");
    }

    fn close_global_query_history_for(&mut self, open_epoch: u64) {
        if self.global_query_history_active() && self.global_query_history.vm.open_epoch == open_epoch {
            self.close_global_query_history();
        }
    }

    fn read_global_query_history(&mut self) {
        let history = &mut self.global_query_history;
        let epoch = history.invalidate();
        let query = &history.vm.query;
        let optional = |text: &str| {
            let text = text.trim();
            (!text.is_empty()).then(|| text.to_owned())
        };
        let request = GlobalQueryHistoryRequest {
            connection_id: (query.connection_id != "all").then(|| query.connection_id.clone()),
            database: optional(&query.database),
            schema: optional(&query.schema),
            search: query.search.clone(),
            range_days: match query.range {
                HistoryRange::All => None,
                HistoryRange::Today => Some(1),
                HistoryRange::D7 => Some(7),
                HistoryRange::D30 => Some(30),
                HistoryRange::D90 => Some(90),
            },
            order: match query.sort {
                HistorySort::Recent => GlobalQueryHistoryOrder::Recent,
                HistorySort::Oldest => GlobalQueryHistoryOrder::Oldest,
                HistorySort::Slowest => GlobalQueryHistoryOrder::Slowest,
            },
        };
        history.vm.page = HistoryPageVm::default();
        history.vm.error = None;
        history.vm.error_key = None;
        history.vm.loading = self.desktop.begin_job(AdapterJob::ReadGlobalQueryHistory { epoch, request });
        if !history.vm.loading {
            history.vm.error_key = Some("query.historyLoadFailed");
        }
    }

    fn update_global_query_history(&mut self, query: HistoryQueryState) {
        if !self.global_query_history_active() { return; }
        let history = &mut self.global_query_history;
        if history.search.text != query.search {
            history.search = TextEdit::new(query.search.clone());
        }
        history.vm.filter_open = HistoryFilterOpen::None;
        history.vm.query = query;
        self.read_global_query_history();
    }

    fn start_global_history_clear(&mut self, painted_epoch: u64, painted_serial: u64) {
        if !self.global_query_history_active()
            || !self.desktop.supports_global_query_history_clear()
            || self.global_query_history.clear.is_some()
            || !self.global_query_history.matches_clear_opener(painted_epoch, painted_serial) { return; }
        let h = &mut self.global_query_history;
        h.clear_serial = h.clear_serial.wrapping_add(1);
        let owner = Owner { surface: Surface::GlobalHistory, epoch: h.vm.open_epoch,
            operation_serial: h.clear_serial };
        h.vm.notice = None;
        h.vm.notice_key = None;
        let request = Request::Review { choice: Choice::ClearAll };
        if self.desktop.begin_native_query_retention(owner, request).is_ok() {
            h.clear = Some(ClearFlight { owner, stage: ClearStage::Reviewing, abandoned: false });
        } else {
            h.vm.notice_key = Some("query.historyLoadFailed");
        }
    }

    fn confirm_global_history_clear(&mut self, owner: Owner, painted_nonce: &Nonce, tx: &mut Tx) {
        if !self.global_query_history_active() { return; }
        let h = &mut self.global_query_history;
        if !h.matches_clear_review(owner, painted_nonce) { return; }
        let Some(f) = h.clear.as_mut() else { return; };
        if self.desktop.begin_native_query_retention(f.owner, Request::Confirm { nonce: painted_nonce.clone() }).is_ok() {
            f.stage = ClearStage::Confirming;
            h.vm.confirm_clear = false;
            tx.focus("history-filter-bar-search-field", tx.by_keys());
        } else {
            h.vm.notice_key = Some("query.historyLoadFailed");
        }
    }

    fn cancel_painted_global_history_clear(&mut self, owner: Owner, nonce: &Nonce, tx: &mut Tx) {
        if self.global_query_history_active() && self.global_query_history.matches_clear_review(owner, nonce) {
            self.cancel_global_history_clear();
            tx.focus("history-filter-bar-search-field", tx.by_keys());
        }
    }

    fn cancel_global_history_clear(&mut self) {
        let h = &mut self.global_query_history;
        h.vm.confirm_clear = false;
        let Some(f) = h.clear.as_mut() else { return; };
        f.abandoned = true;
        let nonce = match &f.stage {
            ClearStage::Reviewing => None,
            ClearStage::Reviewed(nonce) => Some(nonce.clone()),
            ClearStage::Confirming | ClearStage::Canceling => return,
        };
        if self.desktop.begin_native_query_retention(f.owner, Request::Cancel { nonce }).is_ok() {
            f.stage = ClearStage::Canceling;
        }
    }

    fn poll_global_history_clear(&mut self) -> bool {
        if self.global_query_history.clear.as_ref().is_some_and(|f|
            f.abandoned && matches!(f.stage, ClearStage::Reviewed(_)))
        {
            self.cancel_global_history_clear();
        }
        let Some(delivery) = self.desktop.poll_native_query_retention(Surface::GlobalHistory) else { return false; };
        let active = self.global_query_history_active();
        let h = &mut self.global_query_history;
        if !h.clear.as_ref().is_some_and(|f| f.owner == delivery.owner) { return false; }
        let mut f = h.clear.take().expect("matched exact Global History receipt");
        let visible = active && h.vm.open_epoch == f.owner.epoch && !f.abandoned;
        match (f.stage, delivery.result) {
            (ClearStage::Reviewing, Ok(Outcome::Reviewed { nonce: Some(nonce), cutoff_utc: None, count })) if count > 0 => {
                f.stage = ClearStage::Reviewed(nonce);
                f.abandoned |= !visible;
                h.vm.confirm_clear = visible;
                h.clear = Some(f);
                if !visible { self.cancel_global_history_clear(); }
            }
            (ClearStage::Reviewing, Ok(Outcome::Reviewed { nonce: None, cutoff_utc: None, count: 0 })) if visible => {
                self.read_global_query_history();
            }
            (ClearStage::Confirming, Ok(Outcome::Committed { .. })) if active => {
                // Exact old confirm already committed; refresh a reopened Global History
                // without replacing its query, focus, or open epoch.
                self.read_global_query_history();
            }
            (_, Err(_)) if visible => {
                h.vm.notice_key = Some("query.historyLoadFailed");
            }
            _ => {}
        }
        true
    }

    pub(crate) fn tick_global_query_history(&mut self) -> bool {
        let changed = self.poll_global_history_clear();
        if !self.global_query_history.vm.open { return changed; }
        if !self.global_query_history_active() {
            self.close_global_query_history();
        } else if self.global_query_history.vm.query.search != self.global_query_history.search.text {
            self.global_query_history.vm.query.search = self.global_query_history.search.text.clone();
            self.read_global_query_history();
        } else {
            return changed;
        }
        true
    }

    pub(crate) fn deliver_global_query_history(
        &mut self,
        epoch: GlobalQueryHistoryEpoch,
        result: Result<GlobalQueryHistoryPage, String>,
    ) {
        if self.global_query_history_active() {
            self.global_query_history.deliver(epoch, result);
        }
    }
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let history = &state.global_query_history;
    let open_epoch = history.vm.open_epoch;
    let mut dialog = GlobalQueryHistoryDialog::<AppState>::new("global-query-history", &history.vm, &history.search)
        .read_only()
        .compact_connections_panel()
        .close_on_focused_enter()
        .on_close(move |s| s.close_global_query_history_for(open_epoch))
        .on_query(AppState::update_global_query_history)
        .on_filter_open(|s, open| {
            let current = &mut s.global_query_history.vm.filter_open;
            *current = if *current == open { HistoryFilterOpen::None } else { open };
        })
        .on_search_edit(|s| &mut s.global_query_history.search);
    if state.desktop.supports_global_query_history_clear() {
        match history.clear.as_ref() {
            None => {
                let serial = history.clear_serial;
                dialog = dialog.on_clear(move |s| s.start_global_history_clear(open_epoch, serial));
            }
            Some(ClearFlight { owner, stage: ClearStage::Reviewed(nonce), abandoned: false })
                if history.vm.confirm_clear => {
                let owner = *owner;
                let (confirm, cancel) = (nonce.clone(), nonce.clone());
                dialog = dialog.on_confirm_clear_tx(move |s, tx| s.confirm_global_history_clear(owner, &confirm, tx))
                    .on_cancel_clear_tx(move |s, tx| s.cancel_painted_global_history_clear(owner, &cancel, tx));
            }
            _ => {}
        }
    }
    dialog.build(dark, layer);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn painted_global_clear_dispatch_rejects_reopened_and_replaced_reviews() {
        // Same gate invoked by real painted Confirm and Cancel closures.
        let mut h = GlobalQueryHistoryState::default();
        h.vm.open = true;
        h.vm.open_epoch = 10;
        assert!(h.matches_clear_opener(10, 0));
        h.vm.open_epoch = 11;
        assert!(!h.matches_clear_opener(10, 0));
        let a = Owner { surface: Surface::GlobalHistory, epoch: 10, operation_serial: 1 };
        let b = Owner { surface: Surface::GlobalHistory, epoch: 11, operation_serial: 2 };
        let n_a = Nonce::from_host_bytes([1; 16]);
        let n_b = Nonce::from_host_bytes([2; 16]);
        h.vm.confirm_clear = true;
        h.clear = Some(ClearFlight { owner: b, stage: ClearStage::Reviewed(n_b.clone()), abandoned: false });
        let dispatches = [(&a, &n_a), (&b, &n_a), (&b, &n_b)].map(|(o,n)| h.matches_clear_review(*o,n));
        assert_eq!(dispatches, [false, false, true]);
        h.clear.as_mut().unwrap().abandoned = true;
        assert!(!h.matches_clear_review(b, &n_b));
    }

    #[test]
    fn preserves_full_native_metric_range_and_unknown_rows() {
        use datazen_ui_api::{GlobalQueryHistoryEntry, QueryHistoryRecord};

        let mut history = GlobalQueryHistoryState::default();
        history.vm.open = true;
        history.vm.loading = true;
        let epoch = history.invalidate();
        let make_row = |id: &str, rows_affected| GlobalQueryHistoryEntry {
            connection_id: "fixture".into(),
            record: QueryHistoryRecord {
                id: id.into(),
                database: None,
                executed_at: "2026-11-29T00:00:00Z".into(),
                sql: "SELECT 1".into(),
                success: true,
                error_message: None,
            },
            schema: None,
            execution_time_ms: u64::MAX,
            rows_affected,
        };
        history.deliver(epoch, Ok(GlobalQueryHistoryPage {
            entries: vec![make_row("known", Some(u64::MAX)), make_row("unknown", None)],
            total: 2,
        }));
        assert_eq!(history.vm.page.entries[0].entry.execution_time_ms, u64::MAX);
        assert_eq!(history.vm.page.entries[0].entry.rows_affected, Some(u64::MAX));
        assert_eq!(history.vm.page.entries[1].entry.rows_affected, None);
    }

    #[test]
    fn read_cannot_land_after_filter_change_or_modal_reopen() {
        let mut history = GlobalQueryHistoryState::default();
        history.vm.open = true;
        history.vm.loading = true;
        let stale = history.invalidate();
        let filtering = history.invalidate();
        history.deliver(stale, Err("stale".into()));
        assert!(history.vm.loading && history.vm.error.is_none());
        history.vm = GlobalHistoryVm { open: true, loading: true, ..Default::default() };
        let reopened = history.invalidate();
        history.deliver(filtering, Err("previous dialog".into()));
        assert!(history.vm.loading && history.vm.error.is_none());
        history.deliver(reopened, Ok(GlobalQueryHistoryPage { entries: vec![], total: 0 }));
        assert!(!history.vm.loading && history.vm.error.is_none());
    }
}
