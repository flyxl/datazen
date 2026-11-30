//! Scoped reader for the Connections Home history dialog. It never connects to
//! a database, applies SQL, modifies history, or opens an OS file dialog.

use datazen_ui_api::{
    AdapterJob, GlobalQueryHistoryEpoch, GlobalQueryHistoryOrder, GlobalQueryHistoryPage,
    GlobalQueryHistoryRequest,
};
use rune::{El, TextEdit};

use crate::components::history::{
    global_query_history_dialog::{
        GlobalHistoryEntry, GlobalHistoryVm, GlobalQueryHistoryDialog, HistoryPageVm,
    },
    HistoryConnectionOption, HistoryEntryVm, HistoryFilterOpen, HistoryQueryState, HistoryRange,
    HistorySort,
};
use crate::{i18n::t, state_def::AppState, types::Section};

pub(crate) struct GlobalQueryHistoryState {
    vm: GlobalHistoryVm,
    search: TextEdit,
    epoch: GlobalQueryHistoryEpoch,
}

impl Default for GlobalQueryHistoryState {
    fn default() -> Self {
        Self {
            vm: GlobalHistoryVm::default(),
            search: TextEdit::new(""),
            epoch: GlobalQueryHistoryEpoch::default(),
        }
    }
}

impl GlobalQueryHistoryState {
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
            Err(_) => self.vm.error = Some(t("query.historyLoadFailed").to_owned()),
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
        history.vm.loading = self.desktop.begin_job(AdapterJob::ReadGlobalQueryHistory { epoch, request });
        if !history.vm.loading {
            history.vm.error = Some(t("query.historyLoadFailed").to_owned());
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

    pub(crate) fn tick_global_query_history(&mut self) -> bool {
        if !self.global_query_history.vm.open { return false; }
        if !self.global_query_history_active() {
            self.close_global_query_history();
        } else if self.global_query_history.vm.query.search != self.global_query_history.search.text {
            self.global_query_history.vm.query.search = self.global_query_history.search.text.clone();
            self.read_global_query_history();
        } else {
            return false;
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
    GlobalQueryHistoryDialog::<AppState>::new("global-query-history", &history.vm, &history.search)
        .read_only()
        .close_on_focused_enter()
        .on_close(move |s| s.close_global_query_history_for(open_epoch))
        .on_query(AppState::update_global_query_history)
        .on_filter_open(|s, open| {
            let current = &mut s.global_query_history.vm.filter_open;
            *current = if *current == open { HistoryFilterOpen::None } else { open };
        })
        .on_search_edit(|s| &mut s.global_query_history.search)
        .build(dark, layer);
}

#[cfg(test)]
mod tests {
    use super::*;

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
