//! A bare table name has no identity outside the live catalog. Never project a
//! former connection's table tab onto the first preview in the new database.
use crate::{i18n::t, state_def::AppState, ui::result_message::MessageKind};
use datazen_ui_api::TabKind;

impl AppState {
    pub(crate) fn block_unsafe_connection_change(&mut self, next: &str) -> bool {
        if self.desktop_connection.is_none() || self.native_kv.is_some() {
            return false;
        }
        let table_pending = self.commit_loading.is_some()
            || self.grid.is_editing()
            || self.grid.dirty_cells() > 0
            || !self.table_drafts.is_empty()
            || self.column_drafts.values().any(|draft| !draft.is_empty())
            || self.edit_preview.blocks_session_close();
        let replaces_queries = self.visible_connections().iter().any(|profile| {
            profile.id == next
                && datazen_ui_api::native_kv::native_kv_driver(&profile.engine).is_some()
        });
        let message = if table_pending {
            "hub.pendingTable"
        } else if self.create_table.tab.is_some() {
            "hub.pendingCreate"
        } else if replaces_queries
            && self
                .tabs
                .tabs()
                .iter()
                .any(|tab| tab.kind == TabKind::Query && self.unsaved_query(tab.id))
        {
            "hub.pendingQueries"
        } else {
            return false;
        };
        self.show_result_message(MessageKind::Error, t(message));
        true
    }

    pub(super) fn retire_previous_connection_tables(&mut self, next: &str) -> bool {
        if self
            .desktop_connection
            .as_deref()
            .is_none_or(|owner| owner == next)
        {
            return false;
        }
        // Deselect before closing. Otherwise closing the active tab can trigger
        // a read for its neighbour against the incoming session.
        if self
            .tabs
            .selected()
            .is_some_and(|tab| tab.kind == TabKind::Table)
        {
            self.tabs.clear_selection();
        }
        let tables: Vec<_> = self
            .tabs
            .tabs()
            .iter()
            .filter(|tab| tab.kind == TabKind::Table)
            .map(|tab| tab.id)
            .collect();
        for id in tables {
            self.close_tab_now(id);
        }
        self.table_loading = None;
        true
    }
}
