//! Only keep tab identities and safe reopen targets in the current session.
//! Closing a discarded worksheet must not create a second copy of its SQL.
use super::*;
use datazen_ui_api::{NativeStructureTarget, Tab, TabKind};

#[derive(Clone)]
pub(super) struct Closed {
    pub id: u32,
    pub title: String,
    connection: Option<String>,
    session: Option<u32>,
    table: String,
    target: Option<NativeStructureTarget>,
}

impl Hub {
    pub(crate) fn visit(&mut self, id: Option<u32>) {
        if let Some(id) = id {
            self.visits.retain(|old| *old != id);
            self.visits.insert(0, id);
        }
    }

    pub(crate) fn clear_session(&mut self) {
        *self = Self::default();
    }
}

impl AppState {
    pub(crate) fn record_closed_tab(&mut self, id: u32) {
        let Some(tab) = self.tabs.tabs().iter().find(|t| t.id == id) else {
            return;
        };
        self.hub.visits.retain(|old| *old != id);
        if tab.kind == TabKind::Table && self.create_table.tab != Some(id) {
            let target = self.bound_table_tabs.get(&id).cloned();
            let entry = Closed {
                id,
                title: self.resource_title(tab),
                connection: self.query_editor_current_connection(),
                session: self.navigator_value_search_session_generation,
                table: tab.title.clone(),
                target,
            };
            self.hub.closed.retain(|old| {
                old.target != entry.target
                    || old.table != entry.table
                    || old.connection != entry.connection
            });
            self.hub.closed.insert(0, entry);
            self.hub.closed.truncate(24);
        }
        self.hub.names.remove(&id);
        self.hub.files.remove(&id);
        if self.hub.rename == Some(id) {
            self.hub.rename = None;
        }
    }

    pub(super) fn can_reopen(&self, entry: &Closed) -> bool {
        self.session_open()
            && self.connect_loading.is_none()
            && self.query_editor_current_connection() == entry.connection
            && self.navigator_value_search_session_generation == entry.session
            && entry.target.as_ref().is_none_or(|t| {
                self.desktop_catalog
                    .as_ref()
                    .is_some_and(|c| t.is_present_in(c))
            })
    }

    pub(super) fn reopen(&mut self, id: u32) {
        let Some(entry) = self
            .hub
            .closed
            .iter()
            .find(|e| e.id == id && self.can_reopen(e))
            .cloned()
        else {
            return;
        };
        self.select(Section::Workspace);
        if self.active != Section::Workspace {
            return;
        }
        let opened = match entry.target {
            Some(target) => self.open_bound_table_tab(target),
            None => self.open_table_tab(&entry.table),
        };
        if opened.is_some() {
            self.hub.closed.retain(|e| e.id != id);
        }
    }

    pub(crate) fn visited_tabs(&self) -> Vec<&Tab> {
        let mut tabs: Vec<_> = self.tabs.tabs().iter().rev().collect();
        tabs.sort_by_key(|t| {
            self.hub
                .visits
                .iter()
                .position(|id| *id == t.id)
                .unwrap_or(usize::MAX)
        });
        tabs
    }

    pub(crate) fn tab_modified(&self, tab: &Tab) -> bool {
        match tab.kind {
            TabKind::Query => self.unsaved_query(tab.id),
            TabKind::Table if self.tabs.selected().is_some_and(|t| t.id == tab.id) => {
                self.grid.is_editing() || self.grid.dirty_cells() > 0
            }
            TabKind::Table => self.table_drafts.contains(tab.id),
            _ => false,
        }
    }

    pub(crate) fn resource_name(&self, tab: &Tab) -> String {
        if let Some(name) = self.hub.names.get(&tab.id) {
            return name.clone();
        }
        if let Some(name) = self.hub.files.get(&tab.id).and_then(|p| p.file_name()) {
            return name.to_string_lossy().into_owned();
        }
        if tab.kind == TabKind::Query && (tab.title == "Query" || tab.title == t("common.newQuery"))
        {
            // Never put literal values, comments or arbitrary SQL into window chrome.
            let verb = self
                .query_text(tab.id)
                .unwrap_or_default()
                .split_whitespace()
                .next()
                .unwrap_or_default();
            let name = [
                "SELECT", "INSERT", "UPDATE", "DELETE", "CREATE", "ALTER", "DROP", "WITH",
                "EXPLAIN",
            ]
            .into_iter()
            .find(|word| verb.eq_ignore_ascii_case(word))
            .unwrap_or(t("hub.query"));
            return format!("{name} #{}", tab.id);
        }
        tab.title.clone()
    }

    pub(crate) fn resource_owner(&self, tab: &Tab) -> Option<&str> {
        if tab.kind == TabKind::Object {
            return None;
        }
        self.bound_table_tabs
            .get(&tab.id)
            .map(|v| v.connection.as_str())
            .or_else(|| {
                self.query_database_targets
                    .get(&tab.id)
                    .map(|v| v.connection_id.as_str())
            })
            .or_else(|| self.query_tab_connection(tab.id))
            .or(self.desktop_connection.as_deref())
            .or_else(|| self.workspace.session().map(|s| s.connection_id.as_str()))
    }

    pub(crate) fn resource_context(&self, tab: &Tab) -> String {
        if tab.kind == TabKind::Object {
            return String::new();
        }
        let target = self.bound_table_tabs.get(&tab.id);
        let db = self.query_database_targets.get(&tab.id);
        let owner = self.resource_owner(tab);
        let profiles = self
            .desktop_connections
            .as_deref()
            .unwrap_or_else(|| self.workspace.connections());
        let mut parts = Vec::new();
        if let Some(p) = profiles.iter().find(|p| Some(p.id.as_str()) == owner) {
            parts.push(p.name.clone());
        }
        if let Some(target) = target {
            parts.push(target.database.clone());
            if !target.schema.is_empty() && target.schema != target.database {
                parts.push(target.schema.clone());
            }
        } else if let Some(db) = db {
            parts.push(db.database.clone());
        } else if tab.kind == TabKind::Table {
            if let Some(database) = self.unique_table_database(&tab.title) {
                parts.push(database.to_owned());
            }
        } else if tab.kind == TabKind::Query {
            if let Some(ctx) = self
                .desktop
                .native_query_database_context()
                .filter(|ctx| Some(ctx.current.connection_id.as_str()) == owner)
            {
                parts.push(ctx.current.database);
            }
        }
        parts.join(" · ")
    }

    pub(crate) fn resource_title(&self, tab: &Tab) -> String {
        let name = self.resource_name(tab);
        let context = self.resource_context(tab);
        if context.is_empty() {
            name
        } else {
            format!("{name} · {context}")
        }
    }

    pub(crate) fn begin_tab_rename(&mut self, id: u32) {
        if let Some(tab) = self
            .tabs
            .tabs()
            .iter()
            .find(|t| t.id == id && t.kind == TabKind::Query)
        {
            self.hub.name = TextEdit::new(self.resource_name(tab));
            self.hub.rename = Some(id);
        }
    }
}

pub(crate) fn rename_dialog(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(id) = state.hub.rename else { return };
    let cancel = move |s: &mut AppState, _: &mut Tx| {
        if s.hub.rename == Some(id) {
            s.hub.rename = None;
        }
    };
    let save = move |s: &mut AppState, _: &mut Tx| {
        let name = s.hub.name.text.trim();
        if s.hub.rename == Some(id) && !name.is_empty() && name.chars().count() <= 64 {
            s.hub.names.insert(id, name.to_owned());
            s.hub.rename = None;
        }
    };
    let invalid = !(1..=64).contains(&state.hub.name.text.trim().chars().count());
    crate::ui::dialog::Dialog::new("hub-rename", t("hub.rename"))
        .open(true)
        .width(400.0)
        .fit()
        .child(
            col()
                .w_full()
                .gap(6.)
                .child(
                    row().w_full().child(
                        TextField::new("hub-name", &state.hub.name)
                            .border(1., colors(dark).edge)
                            .radius(crate::ui::BUTTON_RADIUS)
                            .grow()
                            .on_edit(|s: &mut AppState| &mut s.hub.name)
                            .on_submit(save)
                            .build(dark),
                    ),
                )
                .children(invalid.then(|| text(t("hub.nameLength")).color(colors(dark).danger))),
        )
        .footer(button(
            "hub-rename-cancel",
            t("common.cancel"),
            false,
            dark,
            cancel,
        ))
        .footer(button(
            "hub-rename-confirm",
            t("common.save"),
            true,
            dark,
            save,
        ))
        .on_close_tx_with_focused_enter(cancel)
        .build(kit(dark), layer);
}
