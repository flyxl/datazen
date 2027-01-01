//! A bare table name has no identity outside the live catalog. Never project a
//! former connection's table tab onto the first preview in the new database.
use crate::data_grid::DataGrid;
use crate::types::Section;
use crate::{i18n::t, state_def::AppState, ui::result_message::MessageKind};
use datazen_ui_api::{Catalog, TabKind};
use rune::TextEdit;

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
        let replaces_queries = self
            .visible_profiles()
            .iter()
            .any(|profile| profile.id == next && profile.uses_kv_workbench());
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
        if self.tabs.selected_table().is_some() {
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

    // Structure, widget and foreign-key lookups all belong to the old catalog.
    pub(crate) fn clear_catalog_views(&mut self) {
        self.structures.clear();
        self.widget_bars.clear();
        self.native_legacy_report_runs.retire();
        self.inbound_refs = None;
        self.inbound_loading = None;
        self.fk_error = None;
        self.fk_breadcrumbs.clear();
    }

    pub(super) fn complete_connection_open(
        &mut self,
        generation: u32,
        id: String,
        catalog: Result<Catalog, String>,
        unloaded_databases: Option<Vec<String>>,
    ) {
        if self.connect_loading == Some(generation) {
            self.connect_loading = None;
            self.connecting_connection_id = None;
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let onboarding_connection =
            crate::app::native_onboarding::take_sample_open(self, generation, &id);
        if generation != self.read_generation {
            return;
        }
        match catalog {
            Ok(catalog) => {
                let switched = self.retire_previous_connection_tables(&id);
                self.record_recent_connection(&id);
                self.failed_connection_open = None;
                self.close_navigator_value_search();
                self.connected_fk_actions = None;
                self.clear_catalog_views();
                self.collapsed.clear();
                self.table_page = 0;
                self.manual_table_sorts.clear();
                self.table_freeze.clear_session();
                self.table_field_filter.clear_session();
                self.filter = None;
                self.clear_structured_filters();
                self.filter_column = 0;
                self.filter_editor = TextEdit::new(String::new());
                let kv = self
                    .visible_profile(&id)
                    .is_some_and(|profile| profile.uses_kv_workbench());
                let kv_request = self.bind_kv_workspace(kv, &id, generation);
                let session_generation = self.kv_lease_generation().unwrap_or(generation);
                self.query_database_picker_tab = None;
                self.query_plan = None;
                self.cancel_query_editor_input();
                self.deferred_db_catalogs = unloaded_databases.map(|names| {
                    names
                        .into_iter()
                        .map(|name| (name, super::catalog_deferred::DeferredDatabase::Unloaded))
                        .collect()
                });
                self.rebind_scoped_table_tabs(&id, generation, &catalog);
                self.query_tool_reset_session();
                self.query_completion_refresh_serial =
                    self.query_completion_refresh_serial.saturating_add(1);
                self.query_completion_refresh = Default::default();
                self.desktop_catalog = Some(catalog);
                self.desktop_connection = Some(id.clone());
                self.navigator_value_search_session_generation = Some(session_generation);
                crate::views::navigator::native_objects::attach(self);
                self.grid = DataGrid::new();
                self.grid.set_editable(false);
                self.table_read_error = None;
                self.query_history.reset_context();
                self.refresh_query_history_if_open();
                let from_connections = matches!(self.active, Section::Connections);
                let from_history = from_connections || self.sql_search_open();
                self.close_sql_search();
                self.active = Section::Workspace;
                if self.native_kv.is_some() {
                    self.tabs = Default::default();
                    self.hub.clear_session();
                    self.reset_query_editor_tabs();
                    self.query_database_targets.clear();
                    self.desktop_error = None;
                    if let Some(request) = kv_request {
                        self.dispatch_kv(request);
                    }
                    return;
                }
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                if let Some(prefill) = onboarding_connection.filter(|_| from_connections) {
                    if prefill {
                        crate::app::native_onboarding::prefill_sample(self, &id);
                    }
                    // Do not automatically preview any table or run a query.
                    return;
                }
                if self
                    .navigator_objects
                    .current(self)
                    .is_some_and(|owner| owner.document_reads)
                {
                    // A document catalog belongs to its collection pane, not the SQL table preview.
                    return;
                }
                if switched {
                    self.show_connected_home();
                }
                if self.finish_history_row_open(generation, &id, from_history) {
                    return;
                }
                if self.tabs.selected_table().is_some() {
                    self.sync_grid_to_selected_tab();
                } else if let Some(table) = self
                    .desktop_catalog
                    .as_ref()
                    .and_then(|catalog| catalog.databases.first())
                    .and_then(|database| database.schemas.first())
                    .and_then(|schema| schema.tables.first().cloned())
                {
                    self.show_table(&table);
                }
            }
            Err(sentence) => {
                self.finish_history_row_open(generation, &id, false);
                self.reconcile_failed_kv_open(&id);
                // The Connections home replaces its lane with the full retry
                // panel; the workspace keeps its live session, so the failure
                // rides the dismissible notice (`connection_open_view`).
                self.failed_connection_open = match self.active {
                    Section::Workspace => Some((id, sentence.clone())),
                    Section::Connections if self.desktop_connection.is_none() => {
                        Some((id, sentence.clone()))
                    }
                    _ => None,
                };
                self.desktop_error = Some(sentence);
            }
        }
    }
}
