//! Native KV workbench contribution. The frame renders cached state only.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::{Deref, DerefMut};

use datazen_ui_api::{
    native_kv::{
        KvChange, KvCollectionEdit, KvDetail, KvFolderChild, KvFolderPage, KvKey, KvOverview,
        KvPubSubAction, KvRead, KvReadKind, KvReply, KvTool, NativeKvDriver, RedisKeyType,
        KV_EDIT_MAX_BYTES, KV_TTL_MAX_SECONDS,
    },
    AdapterJob,
};
use rune::{
    row, text,
    tok::{self, type_},
    El, TextEdit,
};

use crate::state_def::AppState;
use crate::ui::field::TextField;

#[path = "native_kv_collection_preview.rs"]
mod collection_preview;
#[path = "native_kv_folders.rs"]
mod folders;
#[path = "native_kv_hash_scan.rs"]
mod hash_scan;
#[path = "native_kv_hex.rs"]
mod hex;
#[path = "native_kv_list_page.rs"]
mod list_page;
#[path = "native_kv_loaded_marks.rs"]
mod loaded_marks;
#[path = "native_kv_overview_action.rs"]
mod overview_action;
#[path = "native_kv_overview_big_keys.rs"]
mod overview_big_keys;
#[path = "native_kv_overview_recent.rs"]
mod overview_recent;
#[path = "native_kv_render.rs"]
mod render;
#[path = "native_kv_set_scan.rs"]
mod set_scan;
#[path = "native_kv_slowlog.rs"]
mod slowlog;
#[path = "native_kv_stream_groups.rs"]
mod stream_groups;
#[path = "native_kv_tools.rs"]
mod tools;
#[path = "native_kv_console_transcript.rs"]
mod transcript;
#[path = "native_kv_tree.rs"]
mod tree;
#[path = "native_kv_typed_create.rs"]
mod typed_create;
#[path = "native_kv_zip_pattern.rs"]
mod zip_pattern;

#[path = "native_kv_string_search.rs"]
mod string_search;
pub(crate) use string_search::poll as poll_string_search;

#[path = "native_kv_split.rs"]
mod split;

#[path = "native_kv_pubsub_live.rs"]
mod pubsub_live;
pub(crate) use pubsub_live::poll as poll_pubsub;

pub(super) fn typed_create_dialog(
    state: &AppState,
    theme: rune::tok::Theme,
    dark: bool,
) -> Option<crate::ui::dialog::Dialog> {
    typed_create::dialog(state, theme, dark)
}

const MAX_KEYS: usize = 1024;

#[derive(Clone)]
enum EditMode {
    String,
    Hash(String),
    Ttl(String),
    Collection(KvCollectionEdit, String),
}

struct Draft {
    mode: EditMode,
    original: String,
    value: TextEdit,
}

impl Draft {
    fn change(&self) -> Result<KvChange, &'static str> {
        let value = self.value.text.clone();
        if matches!(self.mode, EditMode::Ttl(_)) {
            let seconds = value
                .trim()
                .parse::<i64>()
                .map_err(|_| "Enter a positive number of seconds, or -1 for no expiry.")?;
            if seconds != -1 && !(1..=KV_TTL_MAX_SECONDS).contains(&seconds) {
                return Err("TTL must be 1 to 31536000 seconds, or -1 for no expiry.");
            }
            if let EditMode::Ttl(key_type) = &self.mode {
                return Ok(KvChange::Ttl {
                    expected_type: key_type.clone(),
                    seconds,
                });
            }
        }
        if value.len() > KV_EDIT_MAX_BYTES || value.contains(['\n', '\r', '\0']) {
            return Err("Use a single line of text (at most 4096 bytes).");
        }
        Ok(match &self.mode {
            EditMode::String => KvChange::String {
                expected: self.original.clone(),
                value,
            },
            EditMode::Hash(field) => KvChange::Hash {
                field: field.clone(),
                expected: self.original.clone(),
                value,
            },
            EditMode::Collection(target, _) => KvChange::Collection {
                target: target.clone(),
                expected: self.original.clone(),
                value,
            },
            EditMode::Ttl(_) => return Err("Invalid TTL."),
        })
    }
}

/// A descriptor has no active handle, request, payload or draft. It can
/// eventually be rehydrated by a new session without carrying a live lease.
#[derive(Clone, Debug, PartialEq, Eq)]
struct DatabaseToolRoute {
    connection: String,
    generation: u32,
    pane_id: String,
    view_epoch: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DatabasePickerKind {
    Export,
    ExportPattern,
    Import,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DatabasePicker {
    kind: DatabasePickerKind,
    token: u64,
    route: DatabaseToolRoute,
}

struct DatabaseTab {
    database: u32,
    incarnation: u64,
    id: String,
}

pub(crate) struct DatabasePane {
    create_typed_keys: bool,
    db_index: Option<u32>,
    filter: TextEdit,
    pattern: String,
    key_type: RedisKeyType,
    persistent: bool,
    tree_mode: bool,
    server_folders: Option<folders::State>,
    collapsed_folders: BTreeSet<String>,
    draft: Option<Draft>,
    edit_request: Option<u64>,
    edit_notice: Option<String>,
    cursor: u64,
    started: bool,
    scoped_scan_accepted: bool,
    mark_scan_epoch: u64,
    first_attach_scan: Option<u64>,
    keys: Vec<KvKey>,
    seen: BTreeSet<String>,
    scan_request: Option<u64>,
    detail_request: Option<u64>,
    selected: Option<String>,
    detail: Option<KvDetail>,
    member_scan: set_scan::State,
    hash_scan: hash_scan::State,
    list_pager: list_page::State,
    groups: stream_groups::State,
    string_view: hex::State,
    scan_error: Option<String>,
    detail_error: Option<String>,
    transcript: transcript::State,
    tools: tools::DatabaseToolState,
    slowlog: slowlog::Panel,
    slowlog_pending: Option<KvRead>,
}

impl DatabasePane {
    fn new(db_index: Option<u32>) -> Self {
        Self {
            create_typed_keys: false,
            db_index,
            filter: TextEdit::new(""),
            pattern: "*".into(),
            key_type: RedisKeyType::Any,
            persistent: false,
            tree_mode: false,
            server_folders: None,
            collapsed_folders: BTreeSet::new(),
            draft: None,
            edit_request: None,
            edit_notice: None,
            cursor: 0,
            started: false,
            scoped_scan_accepted: false,
            mark_scan_epoch: 0,
            first_attach_scan: None,
            keys: Vec::new(),
            seen: BTreeSet::new(),
            scan_request: None,
            detail_request: None,
            selected: None,
            detail: None,
            member_scan: Default::default(),
            hash_scan: Default::default(),
            list_pager: list_page::State::default(),
            groups: Default::default(),
            string_view: hex::State::default(),
            scan_error: None,
            detail_error: None,
            transcript: Default::default(),
            tools: tools::DatabaseToolState::default(),
            slowlog: slowlog::Panel::default(),
            slowlog_pending: None,
        }
    }

    fn receive_page(
        &mut self,
        page: datazen_ui_api::native_kv::KvPage,
        request_db: Option<u32>,
        replace_bootstrap: bool,
    ) {
        let exact_scope = request_db == Some(page.db_index);
        self.scoped_scan_accepted |= exact_scope;
        self.create_typed_keys = exact_scope && page.writable && page.create_typed_keys;
        if replace_bootstrap {
            // Replace only the list snapshot, not selections/editors. A jump
            // from Overview may already have selected a key while SCAN ran.
            self.keys.clear();
            self.seen.clear();
        }
        self.started = true;
        self.db_index = Some(page.db_index);
        self.cursor = page.cursor;
        for key in page.keys {
            if self.keys.len() == MAX_KEYS {
                break;
            }
            if self.seen.insert(key.key.clone()) {
                self.keys.push(key);
            }
        }
    }

    fn receive_detail(&mut self, result: Result<KvReply, String>) {
        self.detail_request = None;
        match result {
            Ok(KvReply::Detail(detail)) => self.detail = Some(detail),
            Err(error) => self.detail_error = Some(error),
            _ => self.detail_error = Some("Unexpected key detail response.".into()),
        }
    }

    // An inactive but still open tab may finish an owned read. A closed tab's
    // pane is dropped, so reopening the same database cannot adopt its result.
    fn receive_parked_read(&mut self, request: KvRead, result: Result<KvReply, String>) {
        match request.kind {
            KvReadKind::Scan { .. } if self.scan_request == Some(request.request_id) => {
                self.scan_request = None;
                let replace_bootstrap = self.first_attach_scan.take() == Some(request.request_id);
                match result {
                    Ok(KvReply::Page(page)) if Some(page.db_index) == self.db_index => {
                        self.receive_page(page, request.db_index, replace_bootstrap);
                    }
                    Err(error) => self.scan_error = Some(error),
                    _ => self.scan_error = Some("Unexpected key list response.".into()),
                }
            }
            KvReadKind::Detail { key } | KvReadKind::OverviewDetail { key }
                if self.detail_request == Some(request.request_id)
                    && self.selected.as_ref() == Some(&key) =>
            {
                self.receive_detail(result);
            }
            KvReadKind::Folder { prefix, .. } => {
                if let Some(folder) = self.server_folders.as_mut() {
                    folder.receive(request.request_id, &prefix, result);
                }
            }
            _ => {}
        }
    }
}

pub(crate) struct KvWorkbench {
    pane: DatabasePane,
    database_tabs: Vec<DatabaseTab>,
    parked: BTreeMap<u32, DatabasePane>,
    tab_sequence: u64,
    tool_view_epoch: u64,
    string_view_epoch: u64,
    string_search: string_search::Search,
    string_search_reconnect: bool,
    picker_sequence: u64,
    typed_create: typed_create::State,
    pending_picker: Option<DatabasePicker>,
    zip_pattern: zip_pattern::State,
    cluster: bool,
    databases: Vec<u32>,
    db_picker_open: bool,
    tools: tools::ToolPanel,
    pubsub: pubsub_live::Live,
    slowlog_visible: bool,
    overview_recent: overview_recent::State,
    overview_visible: bool,
    overview_epoch: u64,
    overview_pending: Option<(u64, KvRead)>,
    overview_result: Option<Result<KvOverview, String>>,
    writable: bool,
    driver: NativeKvDriver,
    connection_id: String,
    session_generation: u32,
    lease_confirmed: bool,
    sequence: u64,
}

// Keep existing workbench renderers and input callbacks on the current pane;
// no layout worker needs to change how it reads the active key state.
impl Deref for KvWorkbench {
    type Target = DatabasePane;

    fn deref(&self) -> &Self::Target {
        &self.pane
    }
}

impl DerefMut for KvWorkbench {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.pane
    }
}

impl KvWorkbench {
    pub(crate) fn navigator_databases(&self) -> impl Iterator<Item = String> + '_ {
        self.databases.iter().map(|index| format!("db{index}"))
    }

    pub(crate) fn navigator_database_is_selected(&self, name: &str) -> bool {
        !self.overview_visible
            && self
                .db_index
                .is_some_and(|index| name == format!("db{index}"))
    }

    pub(crate) fn new(
        driver: NativeKvDriver,
        connection_id: String,
        session_generation: u32,
    ) -> Self {
        Self {
            pane: DatabasePane::new(None),
            database_tabs: Vec::new(),
            parked: BTreeMap::new(),
            tab_sequence: 0,
            tool_view_epoch: 0,
            string_view_epoch: 0,
            string_search: string_search::Search::default(),
            string_search_reconnect: false,
            picker_sequence: 0,
            typed_create: Default::default(),
            pending_picker: None,
            zip_pattern: Default::default(),
            cluster: false,
            databases: Vec::new(),
            db_picker_open: false,
            tools: tools::ToolPanel::default(),
            pubsub: Default::default(),
            slowlog_visible: false,
            overview_recent: Default::default(),
            overview_visible: true,
            overview_epoch: 0,
            overview_pending: None,
            overview_result: None,
            writable: false,
            driver,
            connection_id,
            session_generation,
            lease_confirmed: false,
            sequence: 0,
        }
    }

    // Retain the ordered panel identities and per-DB browsing preferences,
    // not a snapshot of live results, pending callbacks, editors or confirmations.
    // Keep monotonic request and route counters (an old reply might still arrive).
    fn suspend_connection(&mut self) {
        self.overview_recent.suspend();
        self.retire_database_picker();
        self.retire_slowlog();
        self.overview_epoch = self.overview_epoch.wrapping_add(1);
        self.pane.member_scan.cancel();
        self.pane.hash_scan.cancel();
        self.pane.list_pager.cancel();
        self.string_view_epoch = self.string_view_epoch.wrapping_add(1);
        self.overview_pending = None;
        self.overview_result = None;
        self.db_picker_open = false;
        self.tools = Default::default();
        self.pubsub = Default::default();
        for pane in std::iter::once(&mut self.pane).chain(self.parked.values_mut()) {
            let mut clean = DatabasePane::new(pane.db_index);
            std::mem::swap(&mut clean.filter, &mut pane.filter);
            std::mem::swap(&mut clean.pattern, &mut pane.pattern);
            clean.key_type = pane.key_type;
            clean.persistent = pane.persistent;
            clean.tree_mode = pane.tree_mode;
            *pane = clean;
        }
    }

    fn resume_connection(&mut self) -> Option<KvRead> {
        if let Some(first) = self.database_tabs.first().map(|tab| tab.database) {
            self.activate_database(first, true)
        } else {
            self.set_overview_visible(true);
            self.next_page()
        }
    }

    fn tab_owner(&self) -> (&str, u32) {
        (&self.connection_id, self.session_generation)
    }

    fn database_tabs(&self) -> impl Iterator<Item = (u32, &str, bool)> {
        self.database_tabs.iter().map(|tab| {
            (
                tab.database,
                tab.id.as_str(),
                !self.overview_visible && self.pane.db_index == Some(tab.database),
            )
        })
    }

    fn pubsub_pane(&self) -> Option<(u32, u64)> {
        if self.overview_visible || self.tools.section != tools::Section::PubSub || !self.tools.open
        {
            return None;
        }
        let db = self.pane.db_index?;
        self.database_tabs
            .iter()
            .find(|tab| tab.database == db)
            .map(|tab| (db, tab.incarnation))
    }

    fn database_tool_route(&self) -> Option<DatabaseToolRoute> {
        if self.overview_visible || !self.tools.open {
            return None;
        }
        let database = self.pane.db_index?;
        let tab = self
            .database_tabs
            .iter()
            .find(|tab| tab.database == database)?;
        Some(DatabaseToolRoute {
            connection: self.connection_id.clone(),
            generation: self.session_generation,
            pane_id: tab.id.clone(),
            view_epoch: self.tool_view_epoch,
        })
    }

    fn retire_database_picker(&mut self) {
        self.tools.retire_delete_review();
        self.zip_pattern.retire();
        self.typed_create.retire();
        self.pending_picker = None;
        self.groups.cancel();
        self.tool_view_epoch = self.tool_view_epoch.wrapping_add(1);
    }

    fn open_database_picker(&mut self, kind: DatabasePickerKind) -> Option<DatabasePicker> {
        if (kind == DatabasePickerKind::Import && !self.writable)
            || self.tools.section != tools::Section::All
            || self.tools.request.is_some()
        {
            return None;
        }
        let route = self.database_tool_route()?;
        self.picker_sequence = self.picker_sequence.checked_add(1)?;
        self.tools.retire_delete_review();
        let ticket = DatabasePicker {
            kind,
            token: self.picker_sequence,
            route,
        };
        // A second launch supersedes the first even in the exact same view.
        self.pending_picker = Some(ticket.clone());
        Some(ticket)
    }

    fn take_database_picker(&mut self, ticket: &DatabasePicker, kind: DatabasePickerKind) -> bool {
        if self.pending_picker.as_ref() != Some(ticket) {
            return false;
        }
        self.pending_picker = None;
        ticket.kind == kind
            && self.database_tool_route().as_ref() == Some(&ticket.route)
            && self.tools.section == tools::Section::All
            && (kind != DatabasePickerKind::Import || self.writable)
    }

    fn activate_database(&mut self, db: u32, keep_previous: bool) -> Option<KvRead> {
        self.db_picker_open = false;
        self.set_overview_visible(false);
        let first_attach = !self.database_tabs.iter().any(|tab| tab.database == db);
        if first_attach {
            self.tab_sequence += 1;
            self.database_tabs.push(DatabaseTab {
                database: db,
                incarnation: self.tab_sequence,
                id: format!("kv-{}-{}", self.session_generation, self.tab_sequence),
            });
        }
        if self.pane.db_index != Some(db) {
            let incoming = self
                .parked
                .remove(&db)
                .unwrap_or_else(|| DatabasePane::new(Some(db)));
            self.replace_database_pane(incoming, keep_previous);
        }
        if first_attach
            && self.writable
            && !self.cluster
            && self.pane.started
            && !self.pane.scoped_scan_accepted
            && self.pane.scan_request.is_none()
        {
            // An Overview bootstrap page is not attached-DB authorization.
            // Ask once on first attachment, even if its cached cursor is 0.
            let request = self.scan_at(0);
            self.pane.first_attach_scan = Some(request.request_id);
            Some(request)
        } else if self.pane.started {
            None
        } else {
            self.next_page()
        }
    }

    fn replace_database_pane(&mut self, mut incoming: DatabasePane, keep_previous: bool) {
        self.overview_recent.cancel();
        self.retire_database_picker();
        self.retire_slowlog();
        self.pane.member_scan.cancel();
        self.pane.hash_scan.cancel();
        self.pane.list_pager.cancel();
        self.string_view_epoch = self.string_view_epoch.wrapping_add(1);
        // Swap out once into the old lease, then move in only the new
        // database tools; connection-wide Pub/Sub inputs never move.
        self.tools.swap_database_tools(&mut self.pane.tools);
        self.tools.swap_database_tools(&mut incoming.tools);
        let previous = std::mem::replace(&mut self.pane, incoming);
        if let Some(db) = previous.db_index {
            if keep_previous && self.database_tabs.iter().any(|tab| tab.database == db) {
                self.parked.insert(db, previous);
            }
        }
    }

    fn close_database_tab(&mut self, id: &str) -> Option<KvRead> {
        let position = self.database_tabs.iter().position(|tab| tab.id == id)?;
        let db = self.database_tabs[position].database;
        if self.pane.db_index != Some(db) {
            self.database_tabs.remove(position);
            self.parked.remove(&db);
            return None;
        }
        if self.tools.request.is_some() || !self.can_change_view() {
            return None;
        }
        self.database_tabs.remove(position);
        if self.overview_visible {
            self.replace_database_pane(DatabasePane::new(Some(db)), false);
            None
        } else if let Some(next) = self
            .database_tabs
            .get(position)
            .or_else(|| self.database_tabs.last())
            .map(|tab| tab.database)
        {
            self.activate_database(next, false)
        } else {
            self.replace_database_pane(DatabasePane::new(Some(db)), false);
            self.set_overview_visible(true);
            self.next_overview()
        }
    }

    fn request(&mut self, kind: KvReadKind) -> KvRead {
        self.sequence += 1;
        KvRead {
            connection_id: self.connection_id.clone(),
            session_generation: self.session_generation,
            request_id: self.sequence,
            db_index: self.db_index,
            kind,
        }
    }

    fn retire_slowlog(&mut self) {
        self.pane.slowlog_pending = None;
        self.pane.slowlog = slowlog::Panel::default();
        self.slowlog_visible = false;
    }

    fn start_slowlog(&mut self) -> Option<KvRead> {
        if !self.slowlog_visible || self.overview_visible || self.pane.slowlog_pending.is_some() {
            return None;
        }
        self.pane.db_index?;
        let request = self.request(KvReadKind::SlowLog);
        self.pane.slowlog_pending = Some(request.clone());
        self.pane.slowlog.begin();
        Some(request)
    }

    fn next_overview(&mut self) -> Option<KvRead> {
        if !self.overview_visible
            || self.scan_request.is_some()
            || self.overview_pending.is_some()
            || self.overview_result.is_some()
            || self.tools.request.is_some()
        {
            return None;
        }
        let request = self.request(KvReadKind::Tool(KvTool::Overview));
        self.overview_pending = Some((self.overview_epoch, request.clone()));
        Some(request)
    }

    fn set_overview_visible(&mut self, visible: bool) {
        if self.overview_visible != visible {
            self.overview_recent.cancel();
            self.overview_epoch = self.overview_epoch.wrapping_add(1);
            self.retire_database_picker();
            self.retire_slowlog();
            self.pane.member_scan.cancel();
            self.pane.hash_scan.cancel();
            self.pane.list_pager.cancel();
            self.string_view_epoch = self.string_view_epoch.wrapping_add(1);
            self.overview_visible = visible;
            self.overview_result = None;
        }
    }

    fn next_page(&mut self) -> Option<KvRead> {
        if self.scan_request.is_some()
            || (self.started && self.cursor == 0)
            || self.keys.len() == MAX_KEYS
        {
            return None;
        }
        Some(self.scan_at(self.cursor))
    }

    fn scan_at(&mut self, cursor: u64) -> KvRead {
        self.tools.retire_delete_review();
        self.pane.mark_scan_epoch = self.pane.mark_scan_epoch.wrapping_add(1);
        self.scan_error = None;
        let request = self.request(KvReadKind::Scan {
            cursor,
            pattern: self.pattern.clone(),
            key_type: self.key_type,
            persistent: self.persistent,
        });
        self.scan_request = Some(request.request_id);
        request
    }

    fn can_refresh_keys(&self) -> bool {
        !self.overview_visible
            && self.pane.db_index.is_some()
            && self.server_folders.is_none()
            && self.scan_request.is_none()
            && self.detail_request.is_none()
            && self.tools.request.is_none()
            && self.edit_request.is_none()
    }

    fn refresh_keys(&mut self) -> Option<KvRead> {
        if !self.can_refresh_keys() || !self.can_leave() {
            return None;
        }
        // Refresh the applied scan; the search field may contain an unapplied draft.
        self.reset_scan();
        self.next_page()
    }

    fn select(&mut self, key: String) -> KvRead {
        self.overview_recent.cancel();
        self.pane.member_scan = Default::default();
        self.pane.hash_scan = Default::default();
        self.pane.list_pager = list_page::State::default();
        self.selected = Some(key.clone());
        self.detail = None;
        self.detail_error = None;
        let request = self.request(KvReadKind::Detail { key });
        self.pane.member_scan.owner = request.request_id;
        self.pane.hash_scan.owner = request.request_id;
        self.groups = stream_groups::State::new(request.request_id);
        self.string_view = hex::State::new(request.request_id);
        self.detail_request = Some(request.request_id);
        request
    }

    fn reset_scan(&mut self) {
        self.pane.mark_scan_epoch = self.pane.mark_scan_epoch.wrapping_add(1);
        self.started = false;
        self.cursor = 0;
        self.keys.clear();
        self.seen.clear();
        self.collapsed_folders.clear();
        self.server_folders = None;
        self.tools.clear_marked();
        self.pane.member_scan = Default::default();
        self.pane.hash_scan = Default::default();
        self.pane.list_pager = list_page::State::default();
        self.selected = None;
        self.groups = Default::default();
        self.string_view = hex::State::default();
        self.scan_request = None;
        self.pane.first_attach_scan = None;
        self.detail_request = None;
        self.detail = None;
        self.detail_error = None;
    }

    fn can_change_view(&mut self) -> bool {
        if self.edit_request.is_some() {
            self.edit_notice = Some("Wait for Redis to confirm the save.".into());
            return false;
        }
        if self
            .draft
            .as_ref()
            .is_some_and(|draft| draft.value.text != draft.original)
        {
            self.edit_notice = Some("Unsaved changes. Save or discard them before leaving.".into());
            return false;
        }
        true
    }

    fn can_leave(&mut self) -> bool {
        if !self.can_change_view() {
            return false;
        }
        self.draft = None;
        self.edit_notice = None;
        true
    }

    fn begin_edit(&mut self, mode: EditMode, original: String) {
        if self.writable && self.edit_request.is_none() && self.can_leave() {
            self.draft = Some(Draft {
                mode,
                value: TextEdit::new(original.clone()),
                original,
            });
        }
    }

    fn submit(&mut self) -> Option<KvRead> {
        if !self.writable || self.edit_request.is_some() {
            return None;
        }
        let draft = self.draft.as_ref()?;
        if draft.value.text == draft.original {
            return None;
        }
        let key = self.selected.clone()?;
        let change = match draft.change() {
            Ok(change) => change,
            Err(error) => {
                self.edit_notice = Some(error.into());
                return None;
            }
        };
        let request = self.request(KvReadKind::Edit { key, change });
        self.edit_request = Some(request.request_id);
        self.edit_notice = None;
        Some(request)
    }

    fn receive(&mut self, request: KvRead, result: Result<KvReply, String>) -> Option<KvRead> {
        if request.connection_id != self.connection_id
            || request.session_generation != self.session_generation
        {
            return None;
        }
        if matches!(request.kind, KvReadKind::ZipPatternPage { .. }) {
            zip_pattern::receive(self, request, result);
            return None;
        }
        if matches!(request.kind, KvReadKind::OverviewRecent(_)) {
            if request.db_index.is_none() {
                self.overview_recent.receive(&request, result);
            }
            return None;
        }
        if matches!(request.kind, KvReadKind::HashScan { .. }) {
            hash_scan::receive(self, request, result);
            return None;
        }
        if matches!(request.kind, KvReadKind::MemberScan { .. }) {
            set_scan::receive(self, request, result);
            return None;
        }
        if matches!(request.kind, KvReadKind::ListPage { .. }) {
            self.receive_list_page(request, result);
            return None;
        }
        if let KvReadKind::PubSubGroups { pane, action } = &request.kind {
            if matches!(action, KvPubSubAction::Close) {
                if let Err(error) = result {
                    self.edit_notice = Some(error);
                }
            } else {
                let owner = self.pubsub_pane();
                self.pubsub.receive(&request, *pane, owner, result);
            }
            return None;
        }
        if matches!(request.kind, KvReadKind::StreamGroups { .. }) {
            stream_groups::receive(self, request, result);
            return None;
        }
        if matches!(request.kind, KvReadKind::SlowLog) {
            if self.slowlog_visible
                && !self.overview_visible
                && request.db_index == self.pane.db_index
                && self.pane.slowlog_pending.as_ref() == Some(&request)
            {
                self.pane.slowlog_pending = None;
                match result {
                    Ok(KvReply::SlowLog(entries)) => self.pane.slowlog.succeed(entries),
                    Err(error) => self.pane.slowlog.fail(&error),
                    _ => self.pane.slowlog.fail("Unexpected slow log response"),
                }
            }
            return None;
        }
        // The selected database may have changed while this exact Overview
        // request was in flight. Retire its transport slot before applying the
        // normal database guard, but paint only the view instance that sent it.
        if let Some((epoch, expected)) = &self.overview_pending {
            if *expected == request {
                let current = *epoch == self.overview_epoch && self.overview_visible;
                self.overview_pending = None;
                if current {
                    self.overview_result = Some(match result {
                        Ok(KvReply::Overview(report)) => Ok(report),
                        // Legacy adapters/test doubles may still supply the same
                        // display summary, with genuinely unavailable memory bytes.
                        Ok(KvReply::Tool(summary)) => Ok(KvOverview {
                            summary,
                            ..Default::default()
                        }),
                        Err(error) => Err(error),
                        _ => Err("Unexpected Redis overview response.".into()),
                    });
                }
                return self.next_overview();
            }
        }
        if request.db_index.is_some() && request.db_index != self.pane.db_index {
            if let Some(pane) = request.db_index.and_then(|db| self.parked.get_mut(&db)) {
                pane.receive_parked_read(request, result);
            }
            return None;
        }
        match request.kind {
            KvReadKind::Scan { .. } if self.scan_request == Some(request.request_id) => {
                self.scan_request = None;
                let replace_bootstrap =
                    self.pane.first_attach_scan.take() == Some(request.request_id);
                match result {
                    Ok(KvReply::Page(page))
                        if request.db_index.is_none()
                            || request.db_index == Some(page.db_index) =>
                    {
                        self.writable = page.writable;
                        self.databases.clone_from(&page.databases);
                        self.cluster = page.cluster;
                        self.pane
                            .receive_page(page, request.db_index, replace_bootstrap);
                    }
                    Err(message) => self.scan_error = Some(message),
                    _ => self.scan_error = Some("Unexpected key list response.".into()),
                }
                typed_create::overview::finish_overview_attach(self, request.request_id);
                // Do not start INFO until the initial SCAN has completed, even
                // if SCAN is not allowed. The capabilities are independent.
                return self.next_overview();
            }
            KvReadKind::Folder { prefix, .. } => {
                if let Some(folder) = self.server_folders.as_mut() {
                    folder.receive(request.request_id, &prefix, result);
                }
            }
            KvReadKind::Detail { ref key } | KvReadKind::OverviewDetail { ref key }
                if self.detail_request == Some(request.request_id)
                    && self.selected.as_ref() == Some(key) =>
            {
                let detail = match &result {
                    Ok(KvReply::Detail(detail)) if !self.overview_visible => Some(detail),
                    _ => None,
                };
                let confirmed =
                    self.overview_recent
                        .finish(&request, detail, overview_recent::now_ms());
                self.pane.receive_detail(result);
                if confirmed {
                    return Some(self.recent_request(
                        datazen_ui_api::native_kv::KvOverviewRecentOp::ConfirmVisit {
                            detail_request_id: request.request_id,
                        },
                    ));
                }
            }
            KvReadKind::Edit { key, .. }
                if self.edit_request == Some(request.request_id)
                    && self.selected.as_ref() == Some(&key) =>
            {
                self.edit_request = None;
                match result {
                    Ok(KvReply::Edited) => {
                        self.draft = None;
                        let refresh = self.select(key);
                        self.edit_notice = Some("Saved to Redis.".into());
                        return Some(refresh);
                    }
                    Err(error) => self.edit_notice = Some(error),
                    _ => self.edit_notice = Some("Redis did not confirm the save.".into()),
                }
            }
            KvReadKind::Tool(op) if self.tools.request == Some(request.request_id) => {
                self.tools.request = None;
                if matches!(op, KvTool::CreateString { .. }) {
                    if let Some(created) = self.finish_dialog_string(request.request_id, &result) {
                        if created {
                            self.reset_scan();
                            return self.next_page();
                        }
                        return None;
                    }
                }
                if matches!(op, KvTool::CreateTypedKey { .. }) {
                    if self.typed_create.finish(&result) {
                        self.reset_scan();
                        return self.next_page();
                    }
                    return None;
                }
                let refresh = result.is_ok()
                    && matches!(
                        op,
                        KvTool::CreateString { .. }
                            | KvTool::RenameKey { .. }
                            | KvTool::DeleteKey { .. }
                            | KvTool::DeleteMarked { .. }
                            | KvTool::Import { .. }
                    );
                if let Some(count) = match &op {
                    KvTool::Console(_) => Some(1),
                    KvTool::ConsoleBatch(commands) => Some(commands.len()),
                    _ => None,
                } {
                    transcript::record(self, request.request_id, count, result);
                    return None;
                }
                self.tools.output = match result {
                    Ok(KvReply::Tool(output)) => output,
                    Ok(KvReply::Overview(report)) if matches!(op, KvTool::Overview) => {
                        report.summary
                    }
                    Err(error) => error,
                    _ => "Unexpected Redis tool response.".into(),
                };
                if refresh {
                    self.reset_scan();
                    return self.next_page();
                }
            }
            _ => {} // Replies to an older key, scan, or connection never update the workbench.
        }
        None
    }
}

impl AppState {
    pub(crate) fn kv_can_handoff(&mut self) -> bool {
        self.native_kv.as_mut().is_none_or(|vm| {
            if vm.tools.request.is_some() {
                vm.edit_notice = Some(
                    "Wait for the pending Redis operation before switching connections.".into(),
                );
                return false;
            }
            // Leave the existing foreground (including a clean editor) intact
            // until the destination really opens; a failed open is not a switch.
            vm.can_change_view()
        })
    }

    pub(crate) fn kv_saved_delete_idle(&self) -> bool {
        self.native_kv
            .as_ref()
            .is_some_and(|vm| vm.lease_confirmed && vm.edit_request.is_none() && vm.draft.is_none())
    }

    pub(crate) fn kv_can_leave(&mut self) -> bool {
        self.native_kv.as_mut().is_none_or(KvWorkbench::can_leave)
    }

    pub(crate) fn bind_kv_workspace(
        &mut self,
        kind: Option<NativeKvDriver>,
        id: &str,
        open_generation: u32,
    ) -> Option<KvRead> {
        // This is called only on the already generation-checked successful open.
        let lease = kind.and_then(|_| {
            self.desktop
                .native_redis_lease_generation(id, open_generation)
        });
        string_search::retire(self);
        if let Some(mut previous) = self.native_kv.take() {
            if previous.lease_confirmed {
                previous.suspend_connection();
                self.parked_redis
                    .insert(previous.connection_id.clone(), previous);
            }
        }
        let previous = self.parked_redis.remove(id);
        let kind = kind?;
        // The host only reuses this lease for an identical saved Redis config.
        // A retargeted profile gets a fresh workspace, including Recent Keys.
        let mut vm = previous
            .filter(|vm| Some(vm.session_generation) == lease)
            .unwrap_or_else(|| {
                KvWorkbench::new(kind, id.to_owned(), lease.unwrap_or(open_generation))
            });
        vm.lease_confirmed = lease.is_some();
        let request = vm.resume_connection();
        self.native_kv = Some(vm);
        request
    }

    pub(crate) fn reconcile_failed_kv_open(&mut self, id: &str) {
        if self.native_kv.as_ref().is_some_and(|vm| {
            vm.lease_confirmed
                && vm.connection_id == id
                && self.desktop_connection.as_deref() == Some(id)
                && self.navigator_value_search_session_generation == Some(vm.session_generation)
                && self.desktop.native_redis_foreground_generation(id)
                    != Some(vm.session_generation)
        }) {
            self.clear_disconnected_workspace();
        }
    }

    pub(crate) fn forget_parked_redis(&mut self, id: &str) {
        if let Some(active) = self.native_kv.as_mut().filter(|vm| vm.connection_id == id) {
            active.overview_recent.suspend();
            active.overview_recent.clear();
        }
        if let Some(vm) = self.parked_redis.remove(id) {
            self.desktop.begin_job(AdapterJob::CloseKv {
                connection_id: vm.connection_id,
                session_generation: vm.session_generation,
            });
        }
    }

    pub(crate) fn kv_lease_generation(&self) -> Option<u32> {
        self.native_kv.as_ref().map(|vm| vm.session_generation)
    }

    pub(crate) fn close_kv_workbench(&mut self) {
        string_search::retire(self);
        if let Some(workbench) = self.native_kv.take() {
            self.desktop.begin_job(AdapterJob::CloseKv {
                connection_id: workbench.connection_id,
                session_generation: workbench.session_generation,
            });
        }
    }

    pub(crate) fn kv_next_page(&mut self) {
        if let Some(request) = self.native_kv.as_mut().and_then(KvWorkbench::next_page) {
            self.dispatch_kv(request);
        }
    }

    fn kv_switch_db(&mut self, offset: isize) {
        let Some(vm) = self.native_kv.as_ref() else {
            return;
        };
        let Some(index) = vm.databases.iter().position(|n| Some(*n) == vm.db_index) else {
            return;
        };
        if let Some(new) = index
            .checked_add_signed(offset)
            .and_then(|idx| vm.databases.get(idx))
            .copied()
        {
            self.kv_choose_db(new);
        }
    }

    pub(crate) fn kv_choose_db(&mut self, db: u32) {
        if self.connect_loading.is_some() {
            return;
        }
        let Some(vm) = self.native_kv.as_mut() else {
            return;
        };
        if !vm.databases.contains(&db) || vm.tools.request.is_some() || !vm.can_change_view() {
            return;
        }
        if let Some(request) = vm.activate_database(db, true) {
            self.dispatch_kv(request);
        }
    }

    pub(crate) fn retire_kv_database_picker(&mut self) {
        if let Some(vm) = self.native_kv.as_mut() {
            vm.retire_database_picker();
            vm.retire_slowlog();
            // This AppState hook runs at the confirmed Workspace hide seams.
            vm.overview_recent.cancel();
            vm.pane.member_scan.cancel();
            vm.pane.hash_scan.cancel();
            vm.pane.list_pager.cancel();
            vm.string_view_epoch = vm.string_view_epoch.wrapping_add(1);
        }
    }

    fn begin_kv_database_picker(&mut self, kind: DatabasePickerKind) -> Option<DatabasePicker> {
        let vm = self.native_kv.as_mut()?;
        let (owner, generation) = vm.tab_owner();
        if self.active != crate::types::Section::Workspace
            || self.connect_loading.is_some()
            || self.desktop_connection.as_deref() != Some(owner)
            || self.navigator_value_search_session_generation != Some(generation)
        {
            return None;
        }
        vm.open_database_picker(kind)
    }

    fn finish_kv_database_picker(
        &mut self,
        ticket: &DatabasePicker,
        kind: DatabasePickerKind,
    ) -> bool {
        // Consume exact current ticket even on cancel, error, or a now
        // inaccessible route; a stale ticket never consumes a newer one.
        self.native_kv
            .as_mut()
            .is_some_and(|vm| vm.take_database_picker(ticket, kind))
            && self.active == crate::types::Section::Workspace
            && self.connect_loading.is_none()
            && self.desktop_connection.as_deref() == Some(ticket.route.connection.as_str())
            && self.navigator_value_search_session_generation == Some(ticket.route.generation)
    }

    fn kv_database_tab_action(
        &mut self,
        owner: (&str, u32),
        action: crate::views::panel_tab_bar::PanelTabAction,
    ) {
        use crate::views::panel_tab_bar::PanelTabAction;
        if self.connect_loading.is_some()
            || self.active != crate::types::Section::Workspace
            || self.desktop_connection.as_deref() != Some(owner.0)
            || self.navigator_value_search_session_generation != Some(owner.1)
        {
            return;
        }
        let Some(vm) = self.native_kv.as_mut().filter(|vm| vm.tab_owner() == owner) else {
            return;
        };
        match action {
            PanelTabAction::Select(id) => {
                if let Some(database) = vm
                    .database_tabs
                    .iter()
                    .find(|tab| tab.id == id)
                    .map(|tab| tab.database)
                {
                    self.kv_choose_db(database);
                }
            }
            PanelTabAction::Close(id) => {
                let closed = vm
                    .database_tabs
                    .iter()
                    .find(|tab| tab.id == id)
                    .map(|tab| (tab.database, tab.incarnation));
                let next = vm.close_database_tab(&id);
                let cleanup = closed.and_then(|(db, pane)| {
                    (!vm.database_tabs.iter().any(|tab| tab.id == id) && vm.pubsub.opened(db, pane))
                        .then(|| {
                            vm.pubsub.forget(db, pane);
                            let mut request = vm.request(KvReadKind::PubSubGroups {
                                pane,
                                action: KvPubSubAction::Close,
                            });
                            request.db_index = Some(db);
                            request
                        })
                });
                if let Some(request) = cleanup {
                    self.dispatch_kv(request);
                }
                if let Some(request) = next {
                    self.dispatch_kv(request);
                }
            }
            PanelTabAction::ContextMenu(_) => {}
        }
    }

    fn kv_apply_pattern(&mut self) {
        if !self.kv_can_leave() || self.connect_loading.is_some() {
            return;
        }
        let Some(vm) = &mut self.native_kv else {
            return;
        };
        let pattern = vm.filter.text.trim();
        vm.pattern = if pattern.is_empty() {
            "*".into()
        } else {
            pattern.into()
        };
        vm.reset_scan();
        self.kv_next_page();
    }

    fn kv_lookup_exact_key(&mut self) {
        if !self.kv_can_leave() || self.connect_loading.is_some() {
            return;
        }
        let Some(vm) = self.native_kv.as_mut() else {
            return;
        };
        let key = vm.filter.text.clone();
        if key.is_empty() || key.len() > 1024 || key.chars().any(char::is_control) {
            vm.scan_error = Some("Enter an exact key name between 1 and 1024 bytes.".into());
            return;
        }
        vm.scan_error = None;
        let request = vm.select(key);
        self.dispatch_kv(request);
    }

    fn kv_adjust_scan(&mut self, change_type: bool) {
        if !self.kv_can_leave() || self.connect_loading.is_some() {
            return;
        }
        if let Some(vm) = self.native_kv.as_mut() {
            if change_type {
                vm.key_type = vm.key_type.next();
            } else {
                vm.persistent = !vm.persistent;
            }
            vm.reset_scan();
            self.kv_next_page();
        }
    }

    fn kv_open_overview(&mut self) -> bool {
        if self.connect_loading.is_some() {
            return false;
        }
        let Some(vm) = self.native_kv.as_mut() else {
            return false;
        };
        if vm.tools.request.is_some() || !vm.can_change_view() {
            return false;
        }
        vm.set_overview_visible(true);
        let info = vm.next_overview();
        let recent = vm.load_overview_recent();
        for request in info.into_iter().chain(recent) {
            self.dispatch_kv(request);
        }
        true
    }

    fn kv_refresh_overview(&mut self) {
        if self.connect_loading.is_some() {
            return;
        }
        let Some(vm) = self.native_kv.as_mut() else {
            return;
        };
        if !vm.overview_visible || vm.overview_pending.is_some() || vm.scan_request.is_some() {
            return;
        }
        vm.overview_result = None;
        let request = if vm.databases.is_empty() && vm.scan_error.is_some() {
            vm.next_page()
        } else {
            vm.next_overview()
        };
        if let Some(request) = request {
            self.dispatch_kv(request);
        }
    }

    fn kv_pubsub(&mut self, action: KvPubSubAction) {
        if self.connect_loading.is_some() {
            return;
        }
        let Some(vm) = &mut self.native_kv else {
            return;
        };
        let Some((db, pane)) = vm.pubsub_pane() else {
            return;
        };
        if vm.pubsub.operation_pending() {
            return;
        }
        let mut request = vm.request(KvReadKind::PubSubGroups { pane, action });
        request.db_index = Some(db);
        vm.pubsub.start(request.clone(), (db, pane));
        self.dispatch_kv(request);
    }

    fn kv_tool(&mut self, tool: KvTool) {
        let Some(vm) = &mut self.native_kv else {
            return;
        };
        if vm.tools.request.is_some() || vm.overview_visible || self.connect_loading.is_some() {
            return;
        }
        if let KvTool::Console(command) = &tool {
            vm.tools.record_console(command);
        }
        let request = vm.request(KvReadKind::Tool(tool));
        vm.tools.request = Some(request.request_id);
        self.dispatch_kv(request);
    }

    fn kv_toggle_tools(&mut self) {
        let already_open = self.native_kv.as_ref().is_some_and(|vm| vm.tools.open);
        self.kv_show_tools((!already_open).then_some(tools::Section::All));
    }

    fn kv_show_slowlog(&mut self) {
        if self.connect_loading.is_some() || !self.kv_can_leave() {
            return;
        }
        let Some(vm) = self.native_kv.as_mut() else {
            return;
        };
        if vm.overview_visible
            || vm.pane.db_index.is_none()
            || vm.tools.request.is_some()
            || vm.slowlog_visible
        {
            return;
        }
        vm.retire_database_picker();
        vm.pane.member_scan.cancel();
        vm.pane.hash_scan.cancel();
        vm.pane.list_pager.cancel();
        vm.tools.open = false;
        vm.slowlog_visible = true;
        self.kv_refresh_slowlog();
    }

    fn kv_refresh_slowlog(&mut self) {
        if self.connect_loading.is_none() {
            if let Some(request) = self.native_kv.as_mut().and_then(KvWorkbench::start_slowlog) {
                self.dispatch_kv(request);
            }
        }
    }

    fn kv_show_tools(&mut self, section: Option<tools::Section>) -> bool {
        if !self.kv_can_leave() {
            return false;
        }
        let Some(vm) = self.native_kv.as_mut() else {
            return false;
        };
        if vm.tools.request.is_some() {
            return false;
        }
        if vm.tools.open != section.is_some()
            || section.is_some_and(|section| vm.tools.section != section)
        {
            vm.retire_database_picker();
        }
        if vm.slowlog_visible {
            vm.retire_slowlog();
        }
        if section.is_some() {
            vm.pane.member_scan.cancel();
            vm.pane.hash_scan.cancel();
            vm.pane.list_pager.cancel();
        }
        vm.tools.open = section.is_some();
        if let Some(section) = section {
            vm.tools.change_section(section);
        }
        true
    }

    fn kv_select(&mut self, key: String) {
        if !self.kv_can_leave() {
            return;
        }
        if let Some(workbench) = &mut self.native_kv {
            let request = workbench.select(key);
            self.dispatch_kv(request);
        }
    }

    pub(crate) fn dispatch_kv(&mut self, request: KvRead) {
        if !self.desktop.begin_job(AdapterJob::ReadKv(request.clone())) {
            self.receive_kv(
                request,
                Err("The native key browser is unavailable.".into()),
            );
        }
    }

    pub(crate) fn receive_kv(&mut self, request: KvRead, result: Result<KvReply, String>) {
        use datazen_ui_api::native_kv::{KvReadKind, KvTool};
        let typed_create_succeeded = matches!(
            &result,
            Ok(KvReply::CreatedTypedKey(
                datazen_ui_api::native_kv::KvCreateKeyOutcome::Created
            ))
        ) && self.native_kv.as_ref().is_some_and(|vm| {
            vm.tab_owner() == (request.connection_id.as_str(), request.session_generation)
                && vm.pane.db_index == request.db_index
                && vm.tools.request == Some(request.request_id)
        }) && matches!(
            &request.kind,
            KvReadKind::Tool(KvTool::CreateTypedKey { .. })
        );
        let affects_counts = (typed_create_succeeded
            || result.is_ok()
                && matches!(
                    &request.kind,
                    KvReadKind::Tool(
                        KvTool::Import { .. }
                            | KvTool::CreateString { .. }
                            | KvTool::RenameKey { .. }
                            | KvTool::DeleteKey { .. }
                            | KvTool::DeleteMarked { .. }
                            | KvTool::Console(_)
                            | KvTool::ConsoleBatch(_)
                    )
                ))
            && self.desktop_connection.as_ref() == Some(&request.connection_id)
            && self.navigator_value_search_session_generation == Some(request.session_generation);
        if affects_counts {
            crate::views::navigator::native_objects::refresh_counts(self);
        }
        let routes_current = self.active == crate::types::Section::Workspace
            && self.connect_loading.is_none()
            && self.desktop_connection.as_deref() == Some(request.connection_id.as_str())
            && self.navigator_value_search_session_generation == Some(request.session_generation);
        if let Some(workbench) = &mut self.native_kv {
            if !routes_current
                && matches!(request.kind, KvReadKind::OverviewDetail { .. })
                && workbench.tab_owner()
                    == (request.connection_id.as_str(), request.session_generation)
            {
                workbench.overview_recent.cancel();
            }
            let follow = workbench.receive(request, result);
            let load = routes_current
                .then(|| workbench.load_overview_recent())
                .flatten();
            for request in follow.into_iter().chain(load) {
                self.dispatch_kv(request);
            }
        }
    }

    fn kv_begin_edit(&mut self, mode: EditMode, original: String) {
        if let Some(vm) = &mut self.native_kv {
            if self.connect_loading.is_some() {
                vm.edit_notice = Some("Wait for the pending connection to open.".into());
                return;
            }
            if !vm.pane.list_pager.browse_only()
                && !vm.pane.member_scan.browsing
                && !vm.pane.hash_scan.browsing
            {
                vm.begin_edit(mode, original);
            }
        }
    }

    fn native_kv_edit_input(&mut self) -> &mut TextEdit {
        self.native_kv
            .as_mut()
            .and_then(|vm| vm.draft.as_mut())
            .map(|draft| &mut draft.value)
            .unwrap_or(&mut self.native_kv_unused_input)
    }

    fn kv_save(&mut self) {
        if let Some(request) = self.native_kv.as_mut().and_then(KvWorkbench::submit) {
            self.dispatch_kv(request);
        }
    }

    fn kv_discard(&mut self) {
        if let Some(vm) = &mut self.native_kv {
            if vm.edit_request.is_some() {
                return;
            }
            vm.draft = None;
            vm.edit_notice = None;
        }
    }
}

/// The KV contribution owns the database projection and translates the
/// neutral tab action port back into a fenced workbench action.
pub(super) fn workbench_tab_strip(state: &AppState, dark: bool) -> Option<El> {
    use super::panel_tab_bar::{self, PanelTabAction, PanelTabVm, PanelType};
    use std::rc::Rc;
    let kv = state.native_kv.as_ref()?;
    let (connection, generation) = kv.tab_owner();
    let connection_name = state
        .visible_connections()
        .into_iter()
        .find(|profile| profile.id == connection)?
        .name;
    let active = kv
        .database_tabs()
        .find(|(_, _, selected)| *selected)
        .map(|(_, id, _)| id);
    let panels: Vec<_> = kv
        .database_tabs()
        .map(|(db, id, _)| {
            let name = format!("db{db}");
            PanelTabVm {
                id: id.into(),
                panel_type: PanelType::RedisDb,
                database: Some(name.clone()),
                name,
                connection_name: connection_name.clone(),
                session_database: None,
            }
        })
        .collect();
    let connection = connection.to_owned();
    panel_tab_bar::build(
        &panels,
        active,
        Some(Rc::new(move |s: &mut AppState, action: PanelTabAction| {
            s.kv_database_tab_action((&connection, generation), action);
        })),
        dark,
    )
}

pub(crate) fn workbench_view(
    app: &AppState,
    state: &KvWorkbench,
    theme: tok::Theme,
    dark: bool,
) -> El {
    match state.driver {
        NativeKvDriver::Redis => render::redis_workbench(app, state, theme, dark),
    }
}

fn control(key: &str, label: &str, theme: tok::Theme) -> El {
    row()
        .key(key)
        .h(28.0)
        .px(8.0)
        .center_y()
        .radius(crate::ui::BUTTON_RADIUS)
        .fill(theme.control_off)
        .hover(theme.press)
        .label(label)
        .role("button")
        .focusable(true)
        .child(text(label.to_owned()).font(type_::LABEL).color(theme.text))
}

#[cfg(test)]
#[path = "native_kv_tests.rs"]
mod tests;

#[cfg(test)]
mod overview_tests {
    use super::*;
    use datazen_ui_api::native_kv::KvPage;

    #[test]
    fn overview_waits_for_scan_and_isolated_epoch_never_paints_stale_output() {
        let mut vm = KvWorkbench::new(NativeKvDriver::Redis, "owner".into(), 4);
        vm.tools.output = "console retained".into();
        let scan = vm.next_page().expect("initial SCAN");
        assert!(vm.next_overview().is_none());
        let old = vm
            .receive(
                scan,
                Ok(KvReply::Page(KvPage {
                    cursor: 0,
                    create_typed_keys: false,
                    keys: vec![],
                    truncated: false,
                    writable: false,
                    db_index: 0,
                    databases: vec![0, 2],
                    cluster: false,
                })),
            )
            .expect("completed SCAN schedules exact existing Overview");
        assert_eq!(old.kind, KvReadKind::Tool(KvTool::Overview));
        assert!(vm.detail_request.is_none());
        let mut wrong = old.clone();
        wrong.connection_id = "other".into();
        assert!(vm
            .receive(wrong, Ok(KvReply::Tool("wrong owner".into())))
            .is_none());
        let mut wrong = old.clone();
        wrong.session_generation -= 1;
        assert!(vm
            .receive(wrong, Ok(KvReply::Tool("wrong generation".into())))
            .is_none());
        vm.set_overview_visible(false);
        vm.set_overview_visible(true);
        assert!(vm.next_overview().is_none());
        let current = vm
            .receive(old.clone(), Ok(KvReply::Tool("late old view".into())))
            .expect("only current view's exact new request");
        assert_ne!(old.request_id, current.request_id);
        assert!(vm.overview_result.is_none());
        assert!(vm
            .receive(old, Ok(KvReply::Tool("duplicate old view".into())))
            .is_none());
        let report = KvOverview {
            summary: "current".into(),
            memory: datazen_ui_api::native_kv::KvOverviewMemory {
                used_bytes: Some(5),
                max_bytes: Some(10),
            },
            ..Default::default()
        };
        assert!(vm
            .receive(current, Ok(KvReply::Overview(report.clone())))
            .is_none());
        assert_eq!(vm.overview_result, Some(Ok(report)));
        assert_eq!(vm.tools.output, "console retained");
    }

    #[test]
    fn denied_scan_does_not_invent_databases_or_block_allowed_overview() {
        let mut vm = KvWorkbench::new(NativeKvDriver::Redis, "owner".into(), 4);
        let scan = vm.next_page().unwrap();
        let overview = vm.receive(scan, Err("SCAN denied".into())).unwrap();
        assert!(vm.databases.is_empty());
        assert_eq!(vm.scan_error.as_deref(), Some("SCAN denied"));
        assert!(vm
            .receive(overview, Ok(KvReply::Tool("INFO allowed".into())))
            .is_none());
        assert_eq!(
            vm.overview_result,
            Some(Ok(KvOverview {
                summary: "INFO allowed".into(),
                ..Default::default()
            }))
        );
    }
}

#[cfg(test)]
mod database_tab_tests {
    use super::*;
    use datazen_ui_api::native_kv::KvPage;

    fn page(db: u32) -> Result<KvReply, String> {
        Ok(KvReply::Page(KvPage {
            cursor: 0,
            create_typed_keys: false,
            keys: vec![],
            truncated: false,
            writable: true,
            db_index: db,
            databases: vec![0, 2],
            cluster: false,
        }))
    }

    fn connected() -> KvWorkbench {
        let mut vm = KvWorkbench::new(NativeKvDriver::Redis, "owner".into(), 4);
        let scan = vm.next_page().unwrap();
        let overview = vm.receive(scan, page(0)).unwrap();
        vm.receive(overview, Ok(KvReply::Tool("owned overview".into())));
        vm
    }

    #[test]
    fn writable_bootstrap_gets_one_exact_first_attach_scan_without_losing_jump() {
        let mut vm = connected();
        assert!(vm.pane.started && !vm.pane.scoped_scan_accepted);
        assert!(!vm.pane.create_typed_keys);
        vm.filter = TextEdit::new("unapplied draft");
        vm.keys.push(KvKey {
            key: "stale bootstrap".into(),
            key_type: "string".into(),
            ttl: -1,
        });
        vm.seen.insert("stale bootstrap".into());

        let scan = vm
            .activate_database(0, true)
            .expect("exact scan despite exhausted bootstrap");
        assert_eq!(scan.db_index, Some(0));
        assert!(matches!(scan.kind, KvReadKind::Scan { cursor: 0, .. }));
        assert!(vm.activate_database(0, true).is_none());
        assert_eq!(vm.keys[0].key, "stale bootstrap");
        assert!(!vm.pane.create_typed_keys);

        // Overview Big Keys / Recent uses select() after activating the tab.
        let mut jump = vm.select("jumped key".into());
        jump.kind = KvReadKind::OverviewDetail {
            key: "jumped key".into(),
        };
        let response = Ok(KvReply::Page(KvPage {
            cursor: 3,
            create_typed_keys: true,
            keys: vec![KvKey {
                key: "new first page".into(),
                key_type: "hash".into(),
                ttl: -1,
            }],
            truncated: false,
            writable: true,
            db_index: 0,
            databases: vec![0, 2],
            cluster: false,
        }));
        vm.receive(scan, response);
        assert!(vm.pane.scoped_scan_accepted && vm.pane.create_typed_keys);
        assert_eq!(
            vm.keys.iter().map(|k| k.key.as_str()).collect::<Vec<_>>(),
            vec!["new first page"]
        );
        assert_eq!(vm.cursor, 3);
        assert_eq!(vm.selected.as_deref(), Some("jumped key"));
        assert_eq!(vm.detail_request, Some(jump.request_id));
        assert_eq!(vm.filter.text, "unapplied draft");
        assert!(vm.activate_database(0, true).is_none());
        assert_eq!(vm.cursor, 3);
    }

    #[test]
    fn first_attach_has_no_implicit_retry_on_negative_or_malformed_response() {
        for outcome in [page(0), page(2), Err("denied".into())] {
            let mut vm = connected();
            let request = vm.activate_database(0, true).unwrap();
            vm.receive(request, outcome);
            assert!(!vm.pane.create_typed_keys);
            assert!(vm.pane.first_attach_scan.is_none());
            assert!(vm.activate_database(0, true).is_none());
        }
        let mut vm = connected();
        vm.writable = false;
        assert!(vm.activate_database(0, true).is_none());
    }

    #[test]
    fn resumed_live_lease_reads_first_open_panel_and_rejects_old_read() {
        let mut vm = connected();
        vm.activate_database(2, true);
        vm.activate_database(0, true);
        let old_read = vm.select("coincident-key".into());
        let ids: Vec<_> = vm.database_tabs.iter().map(|tab| tab.id.clone()).collect();
        vm.suspend_connection();
        let fresh = vm.resume_connection().expect("fresh SCAN on first DB");
        assert_eq!(fresh.db_index, Some(2));
        assert_eq!(fresh.session_generation, old_read.session_generation);
        assert!(fresh.request_id > old_read.request_id);
        assert_eq!(
            ids,
            vm.database_tabs
                .iter()
                .map(|tab| tab.id.clone())
                .collect::<Vec<_>>()
        );
        vm.receive(old_read, Err("late DB0 detail".into()));
        assert!(vm.detail_error.is_none());
        assert!(vm.parked[&0].detail_error.is_none());
        assert!(vm.parked[&0].selected.is_none());
    }

    #[test]
    fn database_tabs_deduplicate_and_restore_each_live_pane_before_closing() {
        let mut vm = connected();
        assert!(vm.database_tabs.is_empty());
        let first_scoped = vm
            .activate_database(0, true)
            .expect("first attached DB0 scan");
        vm.receive(first_scoped, page(0));
        let db0 = vm.database_tabs[0].id.clone();
        let read = vm.select("db0-key".into());
        vm.receive(read, Err("owned DB0 detail error".into()));
        vm.begin_edit(EditMode::String, "original".into());
        vm.tools.change_section(tools::Section::Console);
        vm.tools.output = "DB0 console".into();

        let db2_read = vm.activate_database(2, true).unwrap();
        assert_eq!(db2_read.db_index, Some(2));
        assert!(vm.selected.is_none());
        assert!(vm.tools.output.is_empty());
        vm.receive(db2_read, page(2));
        vm.tools.output = "DB2 console".into();
        let db2 = vm.database_tabs[1].id.clone();

        assert!(vm.activate_database(0, true).is_none());
        assert_eq!(vm.database_tabs.len(), 2);
        assert_eq!(vm.database_tabs[0].id, db0);
        assert_eq!(vm.selected.as_deref(), Some("db0-key"));
        assert_eq!(vm.detail_error.as_deref(), Some("owned DB0 detail error"));
        assert!(vm.draft.is_some());
        assert_eq!(vm.tools.output, "DB0 console");
        vm.draft.as_mut().unwrap().value.text = "dirty".into();
        assert!(vm.close_database_tab(&db0).is_none());
        assert_eq!(vm.database_tabs.len(), 2);
        vm.draft.as_mut().unwrap().value.text = "original".into();

        assert!(vm.close_database_tab(&db0).is_none());
        assert_eq!(vm.database_tabs[0].id, db2);
        assert_eq!(vm.db_index, Some(2));
        assert_eq!(vm.tools.output, "DB2 console");
        let overview = vm
            .close_database_tab(&db2)
            .expect("last close returns to Overview");
        assert_eq!(overview.kind, KvReadKind::Tool(KvTool::Overview));
        assert_eq!(vm.tab_owner(), ("owner", 4));
        assert!(vm.database_tabs.is_empty());
    }

    #[test]
    fn inactive_close_reopen_and_connection_owner_reject_stale_delivery() {
        let mut vm = connected();
        vm.activate_database(0, true);
        let db0 = vm.database_tabs[0].id.clone();
        let stale = vm.select("same-key".into());
        let scan = vm.activate_database(2, true).unwrap();
        vm.receive(scan, page(2));
        vm.close_database_tab(&db0);
        assert_eq!(vm.db_index, Some(2));
        let new_scan = vm.activate_database(0, true).unwrap();
        vm.receive(new_scan, page(0));
        let fresh = vm.select("same-key".into());
        assert_ne!(vm.database_tabs[1].id, db0);
        assert!(stale.request_id < fresh.request_id);
        vm.receive(stale, Err("closed pane".into()));
        let mut wrong = fresh.clone();
        wrong.connection_id = "other".into();
        vm.receive(wrong, Err("wrong connection".into()));
        let mut wrong = fresh.clone();
        wrong.session_generation += 1;
        vm.receive(wrong, Err("wrong generation".into()));
        assert_eq!(vm.detail_request, Some(fresh.request_id));
        assert!(vm.detail_error.is_none());
        vm.receive(fresh, Err("fresh pane".into()));
        assert_eq!(vm.detail_error.as_deref(), Some("fresh pane"));

        vm.set_overview_visible(true);
        assert!(vm.database_tabs().all(|(_, _, selected)| !selected));
        let reopened = KvWorkbench::new(NativeKvDriver::Redis, "owner".into(), 5);
        assert!(reopened.database_tabs.is_empty());
        assert!(reopened.parked.is_empty());
    }

    #[test]
    fn picker_token_is_invalid_after_overview_or_same_database_reopen() {
        let mut vm = connected();
        vm.writable = false;
        vm.activate_database(0, true);
        vm.tools.open = true;
        let first = vm.database_tool_route().unwrap();
        vm.set_overview_visible(true);
        assert!(vm.database_tool_route().is_none());
        vm.activate_database(0, true);
        let returned = vm.database_tool_route().unwrap();
        assert_eq!(first.pane_id, returned.pane_id);
        assert_ne!(first, returned);

        let id = vm.database_tabs[0].id.clone();
        vm.close_database_tab(&id);
        assert!(vm.database_tool_route().is_none());
        vm.activate_database(0, true);
        let reopened = vm.database_tool_route().unwrap();
        assert_eq!(first.generation, reopened.generation);
        assert_ne!(first.pane_id, reopened.pane_id);
        assert_ne!(returned, reopened);
        assert!(!vm.writable);
    }

    #[test]
    fn only_newest_picker_is_consumed_once_even_before_a_path_is_chosen() {
        let mut vm = connected();
        vm.activate_database(0, true);
        vm.tools.open = true;
        let first = vm.open_database_picker(DatabasePickerKind::Export).unwrap();
        let second = vm.open_database_picker(DatabasePickerKind::Import).unwrap();
        assert_eq!(first.route, second.route);
        assert!(first.token < second.token);
        assert!(!vm.take_database_picker(&first, DatabasePickerKind::Export));
        assert_eq!(vm.pending_picker.as_ref(), Some(&second));
        // This is the same consume step used on both success and cancellation.
        assert!(vm.take_database_picker(&second, DatabasePickerKind::Import));
        assert!(!vm.take_database_picker(&second, DatabasePickerKind::Import));

        let last = vm.open_database_picker(DatabasePickerKind::Export).unwrap();
        vm.retire_database_picker(); // Workspace hide also uses this transition.
        assert!(!vm.take_database_picker(&last, DatabasePickerKind::Export));
        let last = vm.open_database_picker(DatabasePickerKind::Import).unwrap();
        vm.writable = false;
        assert!(!vm.take_database_picker(&last, DatabasePickerKind::Import));
        assert!(vm.pending_picker.is_none());
        assert!(vm
            .open_database_picker(DatabasePickerKind::Import)
            .is_none());
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct KvDatabaseStatus<'a> {
    database: u32,
    scan: Option<(usize, u64)>,
    selection: Option<(&'a str, &'a str)>,
}

impl KvWorkbench {
    fn database_status(&self) -> Option<KvDatabaseStatus<'_>> {
        let (database, _, _) = self.database_tabs().find(|(_, _, selected)| *selected)?;
        let pane = &self.pane;
        // This is the cached actual SCAN, not an INFO total. Folder counts and
        // cursors describe an independent stream and are deliberately omitted.
        let scan = (pane.started && pane.server_folders.is_none())
            .then_some((pane.keys.len(), pane.cursor));
        let selection = pane
            .selected
            .as_deref()
            .zip(pane.detail.as_ref())
            .map(|(key, detail)| (key, detail.key_type.as_str()));
        Some(KvDatabaseStatus {
            database,
            scan,
            selection,
        })
    }
}

/// Borrow only the supported facts; the shared status bar owns their layout.
impl KvDatabaseStatus<'_> {
    pub(super) fn projection<'a>(
        &'a self,
        database_label: &'a str,
    ) -> super::content_status_bar::KvStatusProjection<'a> {
        use super::content_status_bar::{KvStatusProjection, KvStatusSelection};
        KvStatusProjection {
            database_label,
            loaded: self.scan.map(|(loaded, _)| loaded),
            loaded_label: "loaded",
            cursor: self.scan.map(|(_, cursor)| cursor),
            cursor_label: "cursor",
            selection: self.selection.map(|(key, key_type)| KvStatusSelection {
                key,
                key_type: Some(key_type),
            }),
        }
    }

    pub(super) fn database_label(&self) -> String {
        format!("db{}", self.database)
    }
}

pub(super) fn workbench_status(state: &AppState) -> Option<KvDatabaseStatus<'_>> {
    let kv = state.native_kv.as_ref()?;
    let (owner, generation) = kv.tab_owner();
    if state.active != crate::types::Section::Workspace
        || state.connect_loading.is_some()
        || state.desktop_connection.as_deref() != Some(owner)
        || state.navigator_value_search_session_generation != Some(generation)
    {
        return None;
    }
    kv.database_status()
}

#[cfg(test)]
mod database_status_tests {
    use super::*;

    #[test]
    fn key_refresh_keeps_applied_filters_and_rejects_pending_or_dirty_state() {
        let mut vm = KvWorkbench::new(NativeKvDriver::Redis, "owner".into(), 2);
        vm.databases = vec![0];
        let previous = vm.activate_database(0, true).unwrap();
        assert!(vm.refresh_keys().is_none());
        vm.receive(previous.clone(), Err("old scan failed".into()));
        vm.pattern = "applied:*".into();
        vm.filter = TextEdit::new("unapplied");
        vm.key_type = RedisKeyType::Hash;
        vm.persistent = true;
        vm.draft = Some(Draft {
            mode: EditMode::String,
            original: "original".into(),
            value: TextEdit::new("dirty"),
        });
        assert!(vm.refresh_keys().is_none());
        assert_eq!(vm.draft.as_ref().unwrap().value.text, "dirty");
        vm.draft = None;
        let refresh = vm.refresh_keys().unwrap();
        assert_eq!(refresh.db_index, Some(0));
        assert!(matches!(&refresh.kind, KvReadKind::Scan {
            cursor: 0, pattern, key_type: RedisKeyType::Hash, persistent: true,
        } if pattern == "applied:*"));
        assert_eq!(vm.filter.text, "unapplied");
        vm.receive(previous, Err("late old scan".into()));
        assert!(vm.scan_error.is_none());
        assert_eq!(vm.scan_request, Some(refresh.request_id));
    }

    #[test]
    fn footer_projects_only_active_scanned_database_and_fresh_detail() {
        let mut vm = KvWorkbench::new(NativeKvDriver::Redis, "owner".into(), 2);
        vm.databases = vec![0, 2];
        assert!(vm.database_status().is_none());
        let initial = vm.activate_database(0, true).unwrap();
        assert_eq!(vm.database_status().unwrap().scan, None);
        vm.receive(initial, Err("initial SCAN refused".into()));
        assert_eq!(vm.database_status().unwrap().scan, None);
        let scan = vm.next_page().unwrap();
        vm.receive(
            scan,
            Ok(KvReply::Page(datazen_ui_api::native_kv::KvPage {
                cursor: 7,
                create_typed_keys: false,
                keys: vec![KvKey {
                    key: "db0-key".into(),
                    key_type: "string".into(),
                    ttl: -1,
                }],
                truncated: false,
                writable: false,
                db_index: 0,
                databases: vec![0, 2],
                cluster: false,
            })),
        );
        let detail = vm.select("db0-key".into());
        assert_eq!(vm.database_status().unwrap().selection, None);
        vm.receive(
            detail,
            Ok(KvReply::Detail(KvDetail {
                key_type: "string".into(),
                ttl: -1,
                preview: "sample".into(),
                string_hex: None,
                string_edit: None,
                hash_fields: vec![],
                list_has_next: false,
                collection_preview: None,
                collection_edits: vec![],
            })),
        );
        assert_eq!(
            vm.database_status(),
            Some(KvDatabaseStatus {
                database: 0,
                scan: Some((1, 7)),
                selection: Some(("db0-key", "string")),
            })
        );
        vm.server_folders = Some(folders::State::default());
        assert!(vm.database_status().unwrap().scan.is_none());
        vm.server_folders = None;
        vm.activate_database(2, true);
        assert_eq!(
            vm.database_status(),
            Some(KvDatabaseStatus {
                database: 2,
                scan: None,
                selection: None,
            })
        );
        vm.activate_database(0, true);
        assert_eq!(vm.database_status().unwrap().scan, Some((1, 7)));
        vm.set_overview_visible(true);
        assert!(vm.database_status().is_none());
    }
}
