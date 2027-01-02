//! Connections Home history reader and explicitly reviewed local clear.
//! Saving explicitly selected SQL never connects to a database or executes a query.

use crate::components::history::global_query_history_dialog::visible_entries;
use datazen_ui_api::native_navigator_objects::Attachment;
use datazen_ui_api::native_query_retention::{Nonce, Owner};
use datazen_ui_api::{
    AdapterJob, GlobalQueryHistoryEpoch, GlobalQueryHistoryOrder, GlobalQueryHistoryPage,
    GlobalQueryHistoryRequest,
};
use rune::{El, TextEdit};

use crate::components::history::{
    global_query_history_dialog::{
        GlobalHistoryEntry, GlobalHistoryVm, GlobalQueryHistoryDialog, HistoryPageVm,
    },
    HistoryConnectionOption, HistoryFilterOpen, HistoryQueryState, HistoryRange, HistorySort,
};
use crate::{state_def::AppState, types::Section};

mod clear;
mod home_recent;
mod row_actions;
mod sql_export;

pub(crate) struct GlobalQueryHistoryState {
    vm: GlobalHistoryVm,
    connected_owner: Option<Attachment>,
    search: TextEdit,
    epoch: GlobalQueryHistoryEpoch,
    issued_epoch: u64,
    home_recent: Option<HomeRecent>,
    clear: Option<ClearFlight>,
    clear_serial: u64,
    export_serial: u64,
    row_serial: u64,
    pending_open: Option<(u32, GlobalHistoryEntry)>,
    deleting: Option<(u64, u64, String)>,
    copied_until: Option<f64>,
    favorited: Vec<String>,
    picking: Option<u64>,
    saving: Option<(u64, usize)>,
}

pub(crate) struct HomeRecentRow {
    pub(crate) sql_preview: String,
    pub(crate) database: Option<String>,
    pub(crate) execution_time_ms: u64,
}

pub(crate) enum HomeRecentRows {
    Pending,
    Loaded(Vec<HomeRecentRow>),
    Failed,
}

struct HomeRecent {
    owner: Attachment,
    epoch: GlobalQueryHistoryEpoch,
    rows: HomeRecentRows,
}

enum ClearStage {
    Reviewing,
    Reviewed(Nonce),
    Confirming,
    Canceling,
}
struct ClearFlight {
    owner: Owner,
    stage: ClearStage,
    abandoned: bool,
}

impl Default for GlobalQueryHistoryState {
    fn default() -> Self {
        Self {
            vm: GlobalHistoryVm::default(),
            connected_owner: None,
            search: TextEdit::new(""),
            clear: None,
            clear_serial: 0,
            export_serial: 0,
            row_serial: 0,
            pending_open: None,
            deleting: None,
            copied_until: None,
            favorited: Vec::new(),
            picking: None,
            saving: None,
            epoch: GlobalQueryHistoryEpoch::default(),
            issued_epoch: 0,
            home_recent: None,
        }
    }
}

impl GlobalQueryHistoryState {
    fn issue_epoch(&mut self) -> GlobalQueryHistoryEpoch {
        self.issued_epoch = self
            .issued_epoch
            .checked_add(1)
            .expect("history request epoch exhausted");
        GlobalQueryHistoryEpoch(self.issued_epoch)
    }

    fn invalidate(&mut self) -> GlobalQueryHistoryEpoch {
        self.epoch = self.issue_epoch();
        self.epoch
    }

    fn deliver_history(
        &mut self,
        current_home: Option<&Attachment>,
        modal_active: bool,
        epoch: GlobalQueryHistoryEpoch,
        result: Result<GlobalQueryHistoryPage, String>,
    ) {
        if self
            .home_recent
            .as_ref()
            .is_some_and(|recent| recent.epoch == epoch)
        {
            self.deliver_home(current_home, epoch, result);
        } else if modal_active {
            self.deliver(epoch, result);
        }
    }

    fn deliver(
        &mut self,
        epoch: GlobalQueryHistoryEpoch,
        result: Result<GlobalQueryHistoryPage, String>,
    ) {
        if !self.vm.open || self.epoch != epoch || !self.vm.loading {
            return;
        }
        self.vm.loading = false;
        match result {
            Ok(page) => {
                self.vm.page.total = usize::try_from(page.total).unwrap_or(usize::MAX);
                self.vm.page.entries = page.entries;
            }
            Err(_) => self.vm.error_key = Some("query.historyLoadFailed"),
        }
    }
}

impl AppState {
    /// The connected no-panel Home owns this entry only while the exact
    /// live attachment is present. Never take over a tab, ER view or driver home.
    pub(crate) fn connected_global_history_owner(&self) -> Option<Attachment> {
        if self.active != Section::Workspace
            || self.tabs.selected().is_some()
            || self.visible_er_schema().is_some()
            || self.native_kv.is_some()
            || self.ai_chat_open
            || self.connect_loading.is_some()
            || self.desktop_catalog.is_none()
            || !self.desktop.supports_global_query_history()
        {
            return None;
        }
        let owner = self.desktop.native_navigator_objects_attachment()?;
        (self.desktop_connection.as_deref() == Some(owner.connection.as_str())).then_some(owner)
    }

    fn global_history_origin_current(&self, owner: Option<&Attachment>) -> bool {
        match owner {
            Some(owner) => self.connected_global_history_owner().as_ref() == Some(owner),
            None => self.sql_search_open() || self.active == Section::Connections,
        }
    }

    pub(crate) fn global_query_history_active(&self) -> bool {
        self.global_query_history.vm.open
            && self
                .global_history_origin_current(self.global_query_history.connected_owner.as_ref())
    }

    pub(crate) fn open_global_query_history(&mut self) {
        self.open_global_query_history_for(None);
    }

    pub(crate) fn open_connected_global_query_history(&mut self, painted: &Attachment) {
        self.open_global_query_history_for(Some(painted.clone()));
    }

    fn open_global_query_history_for(&mut self, owner: Option<Attachment>) {
        if !self.global_history_origin_current(owner.as_ref())
            || !self.desktop.supports_global_query_history()
            || self.global_query_history.vm.open
        {
            return;
        }
        let connections = self
            .visible_profiles()
            .iter()
            .map(|profile| HistoryConnectionOption {
                id: profile.id.clone(),
                name: profile.name.clone(),
            })
            .collect();
        let search = if self.sql_search_open() {
            self.library_search().to_owned()
        } else {
            String::new()
        };
        let history = &mut self.global_query_history;
        let open_epoch = history.invalidate().0;
        history.vm = GlobalHistoryVm {
            open: true,
            open_epoch,
            connections,
            ..Default::default()
        };
        if let Some(attachment) = owner.as_ref() {
            history.vm.query.connection_id = attachment.connection.clone();
        }
        history.connected_owner = owner;
        history.vm.query.search.clone_from(&search);
        history.search = TextEdit::new(search);
        self.read_global_query_history();
    }

    fn close_global_query_history(&mut self) {
        self.cancel_global_history_clear();
        let history = &mut self.global_query_history;
        history.invalidate();
        history.vm = GlobalHistoryVm::default();
        history.connected_owner = None;
        history.picking = None;
        history.saving = None;
        history.copied_until = None;
        history.favorited.clear();
        history.search = TextEdit::new("");
    }

    fn close_global_query_history_for(&mut self, open_epoch: u64) {
        if self.global_query_history_active()
            && self.global_query_history.vm.open_epoch == open_epoch
        {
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
        history.vm.loading = self
            .desktop
            .begin_job(AdapterJob::ReadGlobalQueryHistory { epoch, request });
        if !history.vm.loading {
            history.vm.error_key = Some("query.historyLoadFailed");
        }
    }

    fn update_global_query_history(&mut self, query: HistoryQueryState) {
        if !self.global_query_history_active() {
            return;
        }
        let history = &mut self.global_query_history;
        if history.search.text != query.search {
            history.search = TextEdit::new(query.search.clone());
        }
        history.vm.filter_open = HistoryFilterOpen::None;
        history.vm.query = query;
        self.read_global_query_history();
    }

    fn history_epoch_active(&self, epoch: u64) -> bool {
        self.global_query_history_active() && self.global_query_history.vm.open_epoch == epoch
    }

    pub(crate) fn tick_global_query_history(&mut self, now: f64) -> bool {
        let mut changed = self.poll_global_history_clear();
        if self
            .global_query_history
            .copied_until
            .is_some_and(|until| now >= until)
        {
            self.global_query_history.copied_until = None;
            self.global_query_history.vm.copied_id = None;
            changed = true;
        }
        if !self.global_query_history.vm.open {
            return changed;
        }
        if !self.global_query_history_active() {
            self.close_global_query_history();
        } else if self.global_query_history.vm.query.search != self.global_query_history.search.text
        {
            self.global_query_history.vm.query.search =
                self.global_query_history.search.text.clone();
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
        let owner = crate::views::connected_home_recent_owner(self);
        let modal = self.global_query_history_active();
        self.global_query_history
            .deliver_history(owner.as_ref(), modal, epoch, result);
    }
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let history = &state.global_query_history;
    let open_epoch = history.vm.open_epoch;
    let mut dialog = GlobalQueryHistoryDialog::<AppState>::new(
        "global-query-history",
        &history.vm,
        &history.search,
    )
    .read_only()
    .compact_connections_panel()
    .close_on_focused_enter()
    .on_close(move |s| s.close_global_query_history_for(open_epoch))
    .on_query(AppState::update_global_query_history)
    .on_filter_open(|s, open| {
        let current = &mut s.global_query_history.vm.filter_open;
        *current = if *current == open {
            HistoryFilterOpen::None
        } else {
            open
        };
    })
    .on_search_edit(|s| &mut s.global_query_history.search);
    if state.desktop.supports_history_sql_export() {
        let serial = history.export_serial;
        // The event callback runs outside the app view's locale scope.
        let picker_title = crate::i18n::t("query.historyExport").to_owned();
        dialog = dialog
            .on_copy(move |s, id, tx| {
                if s.history_epoch_active(open_epoch) {
                    let h = &s.global_query_history;
                    let Some(row) = visible_entries(&h.vm).find(|r| r.record.id == id) else {
                        return;
                    };
                    tx.copy(row.record.sql.clone());
                    s.global_query_history.vm.copied_id = Some(id);
                    s.global_query_history.copied_until = Some(tx.clock() + 2.0);
                    tx.wake_after(std::time::Duration::from_secs(2));
                }
            })
            .on_select_query(move |s, id| s.open_history_row(open_epoch, id))
            .on_action(move |s, action, id| {
                use crate::components::history::HistoryEntryAction::*;
                match action {
                    Favorite => s.favorite_history_row(open_epoch, id),
                    Delete => s.delete_history_row(open_epoch, id),
                    _ => {}
                }
            })
            .on_toggle_select(move |s, id| {
                if s.history_epoch_active(open_epoch) {
                    s.global_query_history.toggle_visible(Some(id));
                }
            })
            .on_toggle_all(move |s| {
                if s.history_epoch_active(open_epoch) {
                    s.global_query_history.toggle_visible(None);
                }
            })
            .on_export_tx(
                history.picking.is_some() || history.saving.is_some() || history.clear.is_some(),
                move |s, tx| s.begin_history_export(open_epoch, serial, &picker_title, tx),
            )
            .on_dismiss_notice(move |s| {
                if s.history_epoch_active(open_epoch) {
                    s.global_query_history.vm.exported_count = None;
                    s.global_query_history.vm.notice = None;
                    s.global_query_history.vm.notice_key = None;
                }
            });
    }
    if state.desktop.supports_global_query_history_clear() {
        match history.clear.as_ref() {
            None => {
                let serial = history.clear_serial;
                dialog = dialog.on_clear(move |s| s.start_global_history_clear(open_epoch, serial));
            }
            Some(ClearFlight {
                owner,
                stage: ClearStage::Reviewed(nonce),
                abandoned: false,
            }) if history.vm.confirm_clear => {
                let owner = *owner;
                let (confirm, cancel) = (nonce.clone(), nonce.clone());
                dialog = dialog
                    .on_confirm_clear_tx(move |s, tx| {
                        s.confirm_global_history_clear(owner, &confirm, tx)
                    })
                    .on_cancel_clear_tx(move |s, tx| {
                        s.cancel_painted_global_history_clear(owner, &cancel, tx)
                    });
            }
            _ => {}
        }
    }
    dialog.build(dark, layer);
}

#[cfg(test)]
mod tests;
