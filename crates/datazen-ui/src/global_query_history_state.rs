//! Connections Home history reader and explicitly reviewed local clear.
//! Saving explicitly selected SQL never connects to a database or executes a query.

use crate::components::history::{
    global_query_history_dialog::visible_entries,
    history_query::{build_sql_export, export_file_name},
};
use datazen_ui_api::native_navigator_objects::Attachment;
use datazen_ui_api::native_query_retention::{Choice, Nonce, Outcome, Owner, Request, Surface};
use datazen_ui_api::{
    AdapterJob, GlobalQueryHistoryEpoch, GlobalQueryHistoryOrder, GlobalQueryHistoryPage,
    GlobalQueryHistoryRequest,
};
use rune::{El, FileDialogOptions, TextEdit, Tx};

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

const HOME_RECENT_LIMIT: usize = 3;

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

fn small_preview(text: &str, limit: usize) -> String {
    let mut chars = text.trim_start().chars();
    let mut preview: String = chars
        .by_ref()
        .take(limit)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if chars.next().is_some() {
        preview.push('…');
    }
    preview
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
    fn toggle_visible(&mut self, id: Option<String>) {
        let visible: Vec<_> = visible_entries(&self.vm)
            .into_iter()
            .map(|r| r.entry.id.clone())
            .collect();
        let selected = &mut self.vm.selected;
        if let Some(id) = id {
            if !visible.contains(&id) {
                return;
            }
            if selected.contains(&id) {
                selected.retain(|v| v != &id);
            } else {
                selected.push(id);
            }
        } else if visible.iter().all(|id| selected.contains(id)) {
            selected.retain(|id| !visible.contains(id));
        } else {
            for id in visible {
                if !selected.contains(&id) {
                    selected.push(id);
                }
            }
        }
    }

    fn export_snapshot(&self) -> Option<(usize, String)> {
        let rows: Vec<_> = visible_entries(&self.vm)
            .into_iter()
            .filter(|row| self.vm.selected.contains(&row.entry.id))
            .map(|row| row.entry.clone())
            .collect();
        (!rows.is_empty()).then(|| (rows.len(), build_sql_export(&rows, None)))
    }

    fn matches_clear_opener(&self, epoch: u64, serial: u64) -> bool {
        self.vm.open
            && self.vm.open_epoch == epoch
            && self.clear_serial == serial
            && self.clear.is_none()
    }

    fn matches_clear_review(&self, owner: Owner, nonce: &Nonce) -> bool {
        self.vm.open
            && self.vm.confirm_clear
            && self.vm.open_epoch == owner.epoch
            && self.clear.as_ref().is_some_and(|f| {
                !f.abandoned
                    && f.owner == owner
                    && matches!(&f.stage, ClearStage::Reviewed(current) if current == nonce)
            })
    }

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

    fn observe_home(
        &mut self,
        current: Option<Attachment>,
    ) -> Option<(GlobalQueryHistoryEpoch, GlobalQueryHistoryRequest)> {
        let Some(owner) = current else {
            self.home_recent = None;
            return None;
        };
        if self
            .home_recent
            .as_ref()
            .is_some_and(|recent| recent.owner == owner)
        {
            return None;
        }
        let epoch = self.issue_epoch();
        let request = GlobalQueryHistoryRequest {
            // An actual attachment id, not the global dialog's "all" sentinel.
            connection_id: Some(owner.connection.clone()),
            database: None,
            schema: None,
            search: String::new(),
            range_days: None,
            order: GlobalQueryHistoryOrder::Recent,
        };
        self.home_recent = Some(HomeRecent {
            owner,
            epoch,
            rows: HomeRecentRows::Pending,
        });
        Some((epoch, request))
    }

    fn deliver_home(
        &mut self,
        current: Option<&Attachment>,
        epoch: GlobalQueryHistoryEpoch,
        result: Result<GlobalQueryHistoryPage, String>,
    ) -> bool {
        let Some(recent) = self
            .home_recent
            .as_mut()
            .filter(|recent| recent.epoch == epoch)
        else {
            return false;
        };
        if current != Some(&recent.owner) {
            self.home_recent = None;
            return true;
        }
        if !matches!(recent.rows, HomeRecentRows::Pending) {
            return true;
        }
        recent.rows = match result {
            Ok(page) => {
                let mut ids = std::collections::HashSet::new();
                // Inspect all returned rows before picking the first three.
                // A mixed/unknown list is a bad response, not data to salvage.
                if page.entries.iter().any(|row| {
                    row.connection_id != recent.owner.connection
                        || row.record.id.is_empty()
                        || !ids.insert(row.record.id.as_str())
                }) {
                    HomeRecentRows::Failed
                } else {
                    HomeRecentRows::Loaded(
                        page.entries
                            .into_iter()
                            .take(HOME_RECENT_LIMIT)
                            .map(|row| HomeRecentRow {
                                sql_preview: small_preview(&row.record.sql, 180),
                                database: row
                                    .record
                                    .database
                                    .as_deref()
                                    .filter(|db| !db.is_empty())
                                    .map(|db| small_preview(db, 72)),
                                execution_time_ms: row.execution_time_ms,
                            })
                            .collect(),
                    )
                }
            }
            Err(_) => HomeRecentRows::Failed,
        };
        true
    }

    fn visible_home_rows(&self, current: &Attachment) -> Option<&HomeRecentRows> {
        self.home_recent
            .as_ref()
            .filter(|recent| &recent.owner == current)
            .map(|recent| &recent.rows)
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
                self.vm.page.entries = page
                    .entries
                    .into_iter()
                    .map(|row| GlobalHistoryEntry {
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
                    })
                    .collect();
            }
            Err(_) => self.vm.error_key = Some("query.historyLoadFailed"),
        }
    }
}

const HISTORY_PROFILE_UNAVAILABLE: &str = "query.historyOpenConnectionUnavailable";
const HISTORY_TARGET_UNSUPPORTED: &str = "query.historyOpenTargetUnsupported";

fn history_schema_supported(row: &GlobalHistoryEntry) -> bool {
    // A Native query draft cannot pin a schema except for the already-supported
    // explicit SQLite main/main case. Never fall back to an unpinned draft.
    row.entry
        .schema
        .as_deref()
        .is_none_or(|schema| schema == "main" && row.entry.database.as_deref() == Some("main"))
}

impl AppState {
    /// The connected no-panel Home owns this entry only while the exact
    /// live attachment is present. Never take over a tab, ER view or driver home.
    pub(crate) fn connected_global_history_owner(&self) -> Option<Attachment> {
        if self.active != Section::Workspace
            || self.tabs.selected().is_some()
            || self.visible_er_schema().is_some()
            || self.home_slot.is_some()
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
            None => {
                self.sql_search_open()
                    || (self.active == Section::Connections && self.home_slot.is_none())
            }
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
            .visible_connections()
            .into_iter()
            .map(|profile| HistoryConnectionOption {
                id: profile.id,
                name: profile.name,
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

    fn open_history_row(&mut self, epoch: u64, id: String) {
        if !self.history_epoch_active(epoch) || self.connect_loading.is_some() {
            return;
        }
        let h = &self.global_query_history;
        if h.clear.is_some() || h.vm.loading {
            return;
        }
        let Some(row) = visible_entries(&h.vm)
            .into_iter()
            .find(|r| r.entry.id == id)
            .cloned()
        else {
            return;
        };
        let blocked = match self
            .visible_connections()
            .into_iter()
            .find(|c| c.id == row.connection_id)
        {
            None => Some(HISTORY_PROFILE_UNAVAILABLE),
            Some(c)
                if datazen_ui_api::native_kv::native_kv_driver(&c.engine).is_some()
                    || !history_schema_supported(&row)
                    || (c.engine.eq_ignore_ascii_case("sqlite")
                        && row
                            .entry
                            .database
                            .as_deref()
                            .is_some_and(|database| database != "main")) =>
            {
                Some(HISTORY_TARGET_UNSUPPORTED)
            }
            Some(_) => None,
        };
        if let Some(message) = blocked {
            self.global_query_history.vm.notice_key = Some(message);
            return;
        }

        if self.desktop_connection.as_deref() == Some(row.connection_id.as_str())
            && self.native_kv.is_none()
        {
            if self.open_history_editor(&row) {
                self.close_global_query_history();
            } else {
                self.global_query_history.vm.notice_key = Some(HISTORY_TARGET_UNSUPPORTED);
            }
            return;
        }
        self.open_connection(&row.connection_id);
        if let Some(generation) = self.connect_loading {
            self.global_query_history.pending_open = Some((generation, row));
            self.close_global_query_history();
        }
    }

    fn open_history_editor(&mut self, row: &GlobalHistoryEntry) -> bool {
        let database = row.entry.database.as_deref();
        let mut target = self.desktop.native_query_database_context();
        if let Some(context) = target.as_mut() {
            if context.current.connection_id != row.connection_id {
                return false;
            }
            if let Some(database) = database {
                if !context.choices.iter().any(|choice| choice == database) {
                    return false;
                }
                context.current.database = database.to_owned();
            }
        }
        if !history_schema_supported(row) {
            return false;
        }
        let Some(tab) = self.open_query_tab("Query") else {
            return false;
        };
        if let Some(context) = target {
            self.query_database_targets.insert(tab, context.current);
        }
        self.sql = crate::sql_editor::SqlEditor::from_doc(row.entry.sql.clone());
        self.active = Section::Workspace;
        true
    }

    pub(crate) fn finish_history_row_open(
        &mut self,
        generation: u32,
        connection_id: &str,
        success: bool,
    ) -> bool {
        if self
            .global_query_history
            .pending_open
            .as_ref()
            .is_none_or(|(g, _)| *g != generation)
        {
            return false;
        }
        let Some((_, row)) = self.global_query_history.pending_open.take() else {
            return false;
        };
        success
            && self.active == Section::Workspace
            && row.connection_id == connection_id
            && self.open_history_editor(&row)
    }

    fn delete_history_row(&mut self, epoch: u64, id: String) {
        if !self.history_epoch_active(epoch) {
            return;
        }
        let h = &mut self.global_query_history;
        if h.clear.is_some()
            || h.deleting.is_some()
            || h.vm.loading
            || !visible_entries(&h.vm).into_iter().any(|r| r.entry.id == id)
        {
            return;
        }
        let Some(request) = h.row_serial.checked_add(1) else {
            return;
        };
        h.row_serial = request;
        if self.desktop.begin_job(AdapterJob::DeleteHistoryRow {
            request,
            id: id.clone(),
        }) {
            h.deleting = Some((request, epoch, id));
        } else {
            h.vm.notice_key = Some("query.historyLoadFailed");
        }
    }

    pub(crate) fn finish_history_row_delete(&mut self, request: u64, result: Result<u64, String>) {
        let h = &mut self.global_query_history;
        if !h.deleting.as_ref().is_some_and(|d| d.0 == request) {
            return;
        }
        let Some((_, epoch, id)) = h.deleting.take() else {
            return;
        };
        if !self.global_query_history_active() {
            return;
        }
        if result.is_ok() {
            if self.history_epoch_active(epoch) {
                self.global_query_history.vm.selected.retain(|v| v != &id);
            }
            self.read_global_query_history();
        } else if self.history_epoch_active(epoch) {
            self.global_query_history.vm.notice_key = Some("query.historyLoadFailed");
        }
    }

    fn favorite_history_row(&mut self, epoch: u64, id: String) {
        if !self.history_epoch_active(epoch) {
            return;
        }
        let h = &mut self.global_query_history;
        if h.clear.is_some() || h.favorited.contains(&id) {
            return;
        }
        let Some(row) = visible_entries(&h.vm)
            .into_iter()
            .find(|r| r.entry.id == id)
        else {
            return;
        };
        let name =
            h.vm.connections
                .iter()
                .find(|c| c.id == row.connection_id)
                .map_or(row.connection_id.as_str(), |c| c.name.as_str());
        let saved = self
            .desktop
            .save_favorite(&row.connection_id, name, &row.entry.sql);
        h.vm.exported_count = None;
        h.vm.notice_key = Some(match saved {
            Ok(_) => {
                h.favorited.push(id);
                "query.historyFavoriteSaved"
            }
            Err(_) => "query.historyLoadFailed",
        });
    }

    // SQL file saves share one host delivery channel with history exports.
    pub(crate) fn next_sql_export_id(&mut self) -> Option<u64> {
        let serial = &mut self.global_query_history.export_serial;
        *serial = serial.checked_add(1)?;
        Some(*serial)
    }

    fn begin_history_export(&mut self, epoch: u64, serial: u64, title: &str, tx: &mut Tx) {
        if !self.history_epoch_active(epoch) || !self.desktop.supports_history_sql_export() {
            return;
        }
        let h = &mut self.global_query_history;
        if h.export_serial != serial
            || h.picking.is_some()
            || h.saving.is_some()
            || h.clear.is_some()
            || h.vm.loading
        {
            return;
        }
        let Some((count, body)) = h.export_snapshot() else {
            return;
        };
        let Some(id) = self.next_sql_export_id() else {
            return;
        };
        let h = &mut self.global_query_history;
        h.picking = Some(id);
        h.vm.notice = None;
        h.vm.notice_key = None;
        h.vm.exported_count = None;
        let options = FileDialogOptions {
            title: title.to_owned(),
            file_name: Some(export_file_name(count)),
            ..Default::default()
        }
        .filter("SQL", &["sql"]);
        tx.save_file(options, move |s: &mut AppState, answer, _| {
            if !s.history_epoch_active(epoch) || s.global_query_history.picking != Some(id) {
                return;
            }
            let h = &mut s.global_query_history;
            h.picking = None;
            match answer {
                Ok(Some(destination)) => {
                    if s.desktop.begin_job(AdapterJob::SaveHistorySql {
                        export_id: id,
                        body,
                        destination,
                    }) {
                        h.saving = Some((id, count));
                    } else {
                        h.vm.notice_key = Some("common.exportFailed");
                    }
                }
                Ok(None) => {}
                Err(_) => h.vm.notice_key = Some("common.exportFailed"),
            }
        });
    }

    pub(crate) fn finish_global_history_export(&mut self, id: u64, result: Result<(), String>) {
        if !self.global_query_history_active() {
            return;
        }
        let h = &mut self.global_query_history;
        let Some((saving_id, count)) = h.saving else {
            return;
        };
        if saving_id != id {
            return;
        }
        h.saving = None;
        if result.is_ok() {
            h.vm.exported_count = Some(count);
        } else {
            h.vm.notice_key = Some("common.exportFailed");
        }
    }

    fn start_global_history_clear(&mut self, painted_epoch: u64, painted_serial: u64) {
        if !self.global_query_history_active()
            || !self.desktop.supports_global_query_history_clear()
            || self.global_query_history.clear.is_some()
            || !self
                .global_query_history
                .matches_clear_opener(painted_epoch, painted_serial)
        {
            return;
        }
        let h = &mut self.global_query_history;
        h.picking = None; // A newly reviewed clear supersedes any unanswered export picker.
        h.clear_serial = h.clear_serial.wrapping_add(1);
        let owner = Owner {
            surface: Surface::GlobalHistory,
            epoch: h.vm.open_epoch,
            operation_serial: h.clear_serial,
        };
        h.vm.notice = None;
        h.vm.notice_key = None;
        h.vm.exported_count = None;
        let request = Request::Review {
            choice: Choice::ClearAll,
        };
        if self
            .desktop
            .begin_native_query_retention(owner, request)
            .is_ok()
        {
            h.clear = Some(ClearFlight {
                owner,
                stage: ClearStage::Reviewing,
                abandoned: false,
            });
        } else {
            h.vm.notice_key = Some("query.historyLoadFailed");
        }
    }

    fn confirm_global_history_clear(&mut self, owner: Owner, painted_nonce: &Nonce, tx: &mut Tx) {
        if !self.global_query_history_active() {
            return;
        }
        let h = &mut self.global_query_history;
        if !h.matches_clear_review(owner, painted_nonce) {
            return;
        }
        let Some(f) = h.clear.as_mut() else {
            return;
        };
        if self
            .desktop
            .begin_native_query_retention(
                f.owner,
                Request::Confirm {
                    nonce: painted_nonce.clone(),
                },
            )
            .is_ok()
        {
            f.stage = ClearStage::Confirming;
            h.vm.confirm_clear = false;
            tx.focus("history-filter-bar-search-field", tx.by_keys());
        } else {
            h.vm.notice_key = Some("query.historyLoadFailed");
        }
    }

    fn cancel_painted_global_history_clear(&mut self, owner: Owner, nonce: &Nonce, tx: &mut Tx) {
        if self.global_query_history_active()
            && self.global_query_history.matches_clear_review(owner, nonce)
        {
            self.cancel_global_history_clear();
            tx.focus("history-filter-bar-search-field", tx.by_keys());
        }
    }

    fn cancel_global_history_clear(&mut self) {
        let h = &mut self.global_query_history;
        h.vm.confirm_clear = false;
        let Some(f) = h.clear.as_mut() else {
            return;
        };
        f.abandoned = true;
        let nonce = match &f.stage {
            ClearStage::Reviewing => None,
            ClearStage::Reviewed(nonce) => Some(nonce.clone()),
            ClearStage::Confirming | ClearStage::Canceling => return,
        };
        if self
            .desktop
            .begin_native_query_retention(f.owner, Request::Cancel { nonce })
            .is_ok()
        {
            f.stage = ClearStage::Canceling;
        }
    }

    fn poll_global_history_clear(&mut self) -> bool {
        if self
            .global_query_history
            .clear
            .as_ref()
            .is_some_and(|f| f.abandoned && matches!(f.stage, ClearStage::Reviewed(_)))
        {
            self.cancel_global_history_clear();
        }
        let Some(delivery) = self
            .desktop
            .poll_native_query_retention(Surface::GlobalHistory)
        else {
            return false;
        };
        let active = self.global_query_history_active();
        let h = &mut self.global_query_history;
        if !h.clear.as_ref().is_some_and(|f| f.owner == delivery.owner) {
            return false;
        }
        let mut f = h
            .clear
            .take()
            .expect("matched exact Global History receipt");
        let visible = active && h.vm.open_epoch == f.owner.epoch && !f.abandoned;
        match (f.stage, delivery.result) {
            (
                ClearStage::Reviewing,
                Ok(Outcome::Reviewed {
                    nonce: Some(nonce),
                    cutoff_utc: None,
                    count,
                }),
            ) if count > 0 => {
                f.stage = ClearStage::Reviewed(nonce);
                f.abandoned |= !visible;
                h.vm.confirm_clear = visible;
                h.clear = Some(f);
                if !visible {
                    self.cancel_global_history_clear();
                }
            }
            (
                ClearStage::Reviewing,
                Ok(Outcome::Reviewed {
                    nonce: None,
                    cutoff_utc: None,
                    count: 0,
                }),
            ) if visible => {
                self.read_global_query_history();
            }
            (ClearStage::Confirming, Ok(Outcome::Committed { .. })) if active => {
                if visible {
                    h.vm.selected.clear();
                }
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

    pub(crate) fn tick_home_recent_queries(&mut self, tx: &mut Tx) -> bool {
        let current = crate::views::connected_home_recent_owner(self);
        let had_recent = self.global_query_history.home_recent.is_some();
        let owner_absent = current.is_none();
        let next = self.global_query_history.observe_home(current);
        let requested = next.is_some();
        if let Some((epoch, request)) = next {
            // Recheck the exact painted owner immediately before dispatch.
            let owner = crate::views::connected_home_recent_owner(self);
            let current = self
                .global_query_history
                .home_recent
                .as_ref()
                .is_some_and(|recent| owner.as_ref() == Some(&recent.owner));
            if !current
                || !self
                    .desktop
                    .begin_job(AdapterJob::ReadGlobalQueryHistory { epoch, request })
            {
                self.global_query_history
                    .deliver_home(owner.as_ref(), epoch, Err(String::new()));
            }
        }
        if self
            .global_query_history
            .home_recent
            .as_ref()
            .is_some_and(|recent| matches!(recent.rows, HomeRecentRows::Pending))
        {
            tx.wake_after(std::time::Duration::from_millis(40));
        }
        requested || (had_recent && owner_absent)
    }

    pub(crate) fn rendered_home_recent_queries(&self) -> Option<&HomeRecentRows> {
        let owner = crate::views::connected_home_recent_owner(self)?;
        self.global_query_history.visible_home_rows(&owner)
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
                    let Some(row) = visible_entries(&h.vm)
                        .into_iter()
                        .find(|r| r.entry.id == id)
                    else {
                        return;
                    };
                    tx.copy(row.entry.sql.clone());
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
mod tests {
    use super::*;

    fn attachment(connection: &str, generation: u32, token: &str) -> Attachment {
        Attachment {
            connection: connection.into(),
            generation,
            attachment_token: token.into(),
            engine: "sqlite".into(),
            quote_char: '"',
            default_database: Some("main".into()),
            object_kinds: vec![],
            object_databases: vec![],
            database_counts: false,
            relation_reads: true,
            batch_export: false,
            sqlite_csv_import: false,
            server_status: false,
            process_list: false,
            terminate_process: false,
            privileges: false,
            grant_options: Vec::new(),
            revoke_table_privilege: false,
            drop_privilege_role: false,
            document_reads: false,
            document_writes: false,
        }
    }

    fn preview_page(rows: &[(&str, &str)]) -> GlobalQueryHistoryPage {
        use datazen_ui_api::{GlobalQueryHistoryEntry, QueryHistoryRecord};
        GlobalQueryHistoryPage {
            total: rows.len() as u64,
            entries: rows
                .iter()
                .map(|(owner, id)| GlobalQueryHistoryEntry {
                    connection_id: (*owner).into(),
                    record: QueryHistoryRecord {
                        id: (*id).into(),
                        executed_at: "2026-11-29T00:00:00Z".into(),
                        database: Some("main".into()),
                        sql: format!("SELECT '{id}'"),
                        success: true,
                        error_message: None,
                    },
                    schema: None,
                    execution_time_ms: 7,
                    rows_affected: Some(1),
                })
                .collect(),
        }
    }

    #[test]
    fn history_reopens_sql_without_running_it_from_every_entry_point() {
        use datazen_ui_api::{AdapterDelivery, Catalog};
        for section in [Section::Connections, Section::Workspace] {
            let mut state = AppState::default();
            state.active = section;
            if section == Section::Workspace {
                state.open_sql_search();
            }
            let h = &mut state.global_query_history;
            h.vm.open = true;
            h.vm.loading = true;
            h.deliver(h.epoch, Ok(preview_page(&[("local", "prior")])));
            let generation = state.read_generation;
            h.pending_open = Some((generation, h.vm.page.entries[0].clone()));
            h.vm.open = false;
            state.deliver_host_job(AdapterDelivery::ConnectionOpened {
                generation,
                id: "local".into(),
                catalog: Ok(Catalog { databases: vec![] }),
            });
            assert_eq!(state.active, Section::Workspace);
            assert_eq!(state.sql.doc(), "SELECT 'prior'");
            assert!(state.query_loading.is_none());
            assert!(state.global_query_history.pending_open.is_none());
        }
    }

    #[test]
    fn home_read_is_exact_and_modal_stays_independent_during_owner_switch() {
        let mut h = GlobalQueryHistoryState::default();
        let a = attachment("all", 1, "A");
        let b = attachment("b", 2, "B");
        let (stale, a_request) = h.observe_home(Some(a.clone())).unwrap();
        assert_eq!(a_request.connection_id.as_deref(), Some("all"));
        assert_eq!(a_request.order, GlobalQueryHistoryOrder::Recent);
        h.vm.open = true;
        h.vm.loading = true;
        let modal = h.invalidate();
        let (live, b_request) = h.observe_home(Some(b.clone())).unwrap();
        assert_eq!(b_request.connection_id.as_deref(), Some("b"));
        assert!(stale.0 < modal.0 && modal.0 < live.0);
        assert_eq!(h.epoch, modal);
        assert!(h.observe_home(Some(b.clone())).is_none());
        h.deliver_history(
            Some(&b),
            true,
            stale,
            Ok(preview_page(&[("all", "a-secret")])),
        );
        assert!(h.visible_home_rows(&a).is_none());
        assert!(matches!(
            h.visible_home_rows(&b),
            Some(HomeRecentRows::Pending)
        ));
        h.deliver_history(
            Some(&b),
            true,
            live,
            Ok(preview_page(&[
                ("b", "newest"),
                ("b", "second"),
                ("b", "third"),
                ("b", "fourth"),
            ])),
        );
        let Some(HomeRecentRows::Loaded(rows)) = h.visible_home_rows(&b) else {
            panic!("B not loaded")
        };
        assert_eq!(
            rows.iter()
                .map(|r| r.sql_preview.as_str())
                .collect::<Vec<_>>(),
            ["SELECT 'newest'", "SELECT 'second'", "SELECT 'third'"]
        );
        assert!(h.vm.loading && h.vm.page.entries.is_empty());
        h.deliver_history(
            Some(&b),
            true,
            modal,
            Ok(preview_page(&[("all", "modal-row")])),
        );
        assert_eq!(h.vm.page.entries[0].entry.id, "modal-row");
        assert!(
            matches!(h.visible_home_rows(&b), Some(HomeRecentRows::Loaded(rows)) if rows.len() == 3)
        );
    }

    #[test]
    fn home_reentry_and_same_id_reconnect_never_reuse_a_pending_delivery() {
        let mut h = GlobalQueryHistoryState::default();
        let first = attachment("same", 1, "old");
        let old = h.observe_home(Some(first.clone())).unwrap().0;
        assert!(h.observe_home(None).is_none());
        let again = h.observe_home(Some(first.clone())).unwrap().0;
        assert_ne!(old, again);
        h.deliver_history(
            Some(&first),
            false,
            old,
            Ok(preview_page(&[("same", "old")])),
        );
        assert!(matches!(
            h.visible_home_rows(&first),
            Some(HomeRecentRows::Pending)
        ));
        let replacement = attachment("same", 1, "fresh-token");
        h.deliver_history(
            Some(&replacement),
            false,
            again,
            Ok(preview_page(&[("same", "earlier")])),
        );
        assert!(h.visible_home_rows(&first).is_none());
        let fresh = h.observe_home(Some(replacement.clone())).unwrap().0;
        h.deliver_history(Some(&replacement), false, fresh, Ok(preview_page(&[])));
        assert!(
            matches!(h.visible_home_rows(&replacement), Some(HomeRecentRows::Loaded(rows)) if rows.is_empty())
        );
    }

    #[test]
    fn home_mixed_or_failed_deliveries_publish_no_rows() {
        let a = attachment("a", 7, "owned");
        let mut h = GlobalQueryHistoryState::default();
        for result in [
            Ok(preview_page(&[
                ("a", "one"),
                ("a", "two"),
                ("a", "three"),
                ("", "unknown"),
            ])),
            Ok(preview_page(&[("a", "one"), ("other", "secret")])),
            Ok(preview_page(&[("a", "duplicate"), ("a", "duplicate")])),
            Err("host failure with raw content".into()),
        ] {
            h.observe_home(None);
            let next = h.observe_home(Some(a.clone())).unwrap().0;
            h.deliver_history(Some(&a), false, next, result);
            assert!(matches!(
                h.visible_home_rows(&a),
                Some(HomeRecentRows::Failed)
            ));
        }
    }

    #[test]
    fn painted_global_clear_dispatch_rejects_reopened_and_replaced_reviews() {
        // Same gate invoked by real painted Confirm and Cancel closures.
        let mut h = GlobalQueryHistoryState::default();
        h.vm.open = true;
        h.vm.open_epoch = 10;
        assert!(h.matches_clear_opener(10, 0));
        h.vm.open_epoch = 11;
        assert!(!h.matches_clear_opener(10, 0));
        let a = Owner {
            surface: Surface::GlobalHistory,
            epoch: 10,
            operation_serial: 1,
        };
        let b = Owner {
            surface: Surface::GlobalHistory,
            epoch: 11,
            operation_serial: 2,
        };
        let n_a = Nonce::from_host_bytes([1; 16]);
        let n_b = Nonce::from_host_bytes([2; 16]);
        h.vm.confirm_clear = true;
        h.clear = Some(ClearFlight {
            owner: b,
            stage: ClearStage::Reviewed(n_b.clone()),
            abandoned: false,
        });
        let dispatches =
            [(&a, &n_a), (&b, &n_a), (&b, &n_b)].map(|(o, n)| h.matches_clear_review(*o, n));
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
        history.deliver(
            epoch,
            Ok(GlobalQueryHistoryPage {
                entries: vec![make_row("known", Some(u64::MAX)), make_row("unknown", None)],
                total: 2,
            }),
        );
        assert_eq!(history.vm.page.entries[0].entry.execution_time_ms, u64::MAX);
        assert_eq!(
            history.vm.page.entries[0].entry.rows_affected,
            Some(u64::MAX)
        );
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
        history.vm = GlobalHistoryVm {
            open: true,
            loading: true,
            ..Default::default()
        };
        let reopened = history.invalidate();
        history.deliver(filtering, Err("previous dialog".into()));
        assert!(history.vm.loading && history.vm.error.is_none());
        history.deliver(
            reopened,
            Ok(GlobalQueryHistoryPage {
                entries: vec![],
                total: 0,
            }),
        );
        assert!(!history.vm.loading && history.vm.error.is_none());
    }
}
