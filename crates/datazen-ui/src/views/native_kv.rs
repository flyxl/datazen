//! Native KV workbench contribution. The frame renders cached state only.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::{Deref, DerefMut};

use datazen_ui_api::{
    native_kv::{
        KvChange, KvCollectionEdit, KvDetail, KvFolderChild, KvFolderPage, KvKey, KvOverview,
        KvPubSubAction, KvRead, KvReadKind, KvReply, KvTool, RedisKeyType, KV_EDIT_MAX_BYTES,
        KV_TTL_MAX_SECONDS,
    },
    AdapterJob,
};
use rune::{
    tok::{self},
    El, TextEdit,
};

use crate::state_def::AppState;
use crate::ui::field::TextField;

#[path = "native_kv_actions.rs"]
mod actions;
#[path = "native_kv_collection_preview.rs"]
mod collection_preview;
#[path = "native_kv_collection_scan.rs"]
mod collection_scan;
#[path = "native_kv_folders.rs"]
mod folders;
#[path = "native_kv_hex.rs"]
mod hex;
#[path = "native_kv_keys.rs"]
mod keys;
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
#[path = "native_kv_reply.rs"]
mod reply;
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

/// A descriptor has no active handle, request, payload or draft. It can
/// eventually be rehydrated by a new session without carrying a live lease.
#[derive(Clone, Debug, PartialEq, Eq)]
struct DatabaseToolRoute {
    connection: String,
    generation: u32,
    pane_id: String,
    view_epoch: u64,
}

#[path = "native_kv_picker.rs"]
mod picker;
use picker::DatabasePickerKind;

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

#[derive(Default)]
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
    collection_scan: collection_scan::State,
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
            db_index,
            filter: TextEdit::new(""),
            pattern: "*".into(),
            ..Self::default()
        }
    }
}

pub(crate) struct KvWorkbench {
    commands: datazen_ui_api::native_kv::KvConsoleCommands,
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

    pub(crate) fn new(connection_id: String, session_generation: u32) -> Self {
        Self {
            commands: &[],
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
        self.retire_view();
        self.overview_recent.suspend();
        self.overview_epoch = self.overview_epoch.wrapping_add(1);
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
        self.retire_view();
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

    fn retire_view(&mut self) {
        self.overview_recent.cancel();
        self.retire_database_picker();
        self.retire_slowlog();
        self.pane.collection_scan.cancel();
        self.pane.list_pager.cancel();
        self.string_view_epoch = self.string_view_epoch.wrapping_add(1);
    }

    fn set_overview_visible(&mut self, visible: bool) {
        if self.overview_visible != visible {
            self.retire_view();
            self.overview_epoch = self.overview_epoch.wrapping_add(1);
            self.overview_visible = visible;
            self.overview_result = None;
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
    let connection_name = state.visible_profile(connection)?.name.as_str();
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
                connection_name: connection_name.to_owned(),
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
    render::redis_workbench(app, state, theme, dark)
}

fn control(key: &str, label: &str, theme: tok::Theme) -> El {
    crate::ui::button::action(key, label)
        .h(28.0)
        .px(8.0)
        .center_y()
        .radius(crate::ui::BUTTON_RADIUS)
        .fill(theme.control_off)
        .hover(theme.press)
        .child(crate::ui::typography::label(theme, label.to_owned()))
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
        let mut vm = KvWorkbench::new("owner".into(), 4);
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
        let mut vm = KvWorkbench::new("owner".into(), 4);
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
#[path = "native_kv_database_tab_tests.rs"]
mod database_tab_tests;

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
#[path = "native_kv_database_status_tests.rs"]
mod database_status_tests;
