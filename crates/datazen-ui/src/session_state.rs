//! AppState method implementations.

use std::borrow::Cow;

use crate::state_def::AppState;
use crate::types::{Section, TableView};
use datazen_ui_api::{
    AdapterJob, ConnectionProfile, TabKind, Tabs, WorkspaceApi, DESKTOP_NOT_IMPLEMENTED,
};
use rune::TextEdit;

mod profiles;

impl AppState {
    pub(crate) fn select_databases(&mut self) {
        if self.active == Section::Workspace {
            return;
        }
        let has_content = self.session_open() || self.tabs.selected().is_some();
        self.select(if has_content {
            Section::Workspace
        } else {
            Section::Connections
        });
    }

    pub fn select(&mut self, section: Section) {
        if section == Section::Settings {
            if self.active == Section::Workspace {
                self.query_detail_open = false;
            }
            self.navigator_connection_menu = None;
            self.close_add_to_dashboard();
            self.open_settings(None);
            return;
        }
        if self.active != section && !self.kv_can_leave() {
            return;
        }
        if !matches!(section, Section::Connections | Section::Workspace) {
            self.close_navigator_value_search();
        }
        let entering = self.active != section;
        if entering {
            self.retire_workflow_history_read();
            self.retire_table_time_display_route();
            if self.active == Section::Dashboards {
                self.retire_recorded_dashboard();
                self.retire_dashboard_sql_drawer();
                self.native_legacy_report_runs.retire();
                self.retire_exact_dashboard_chart();
                self.retire_native_dashboard_delete();
                self.retire_native_dashboard_rename();
            }
            crate::views::navigator_saved_object_filter::retire(self);
            self.navigator_saved_delete.retire_focus_origin();
            self.retire_workflow_csv_picker();
            self.cancel_connection_rename();
            self.retire_native_migration_history();
            self.retire_native_transfer_worker_error();
            self.navigator_connection_menu = None;
            self.close_add_to_dashboard();
            self.close_native_object_search();
        }
        if self.active == Section::Workspace && section != Section::Workspace {
            self.retire_query_read_only_flight();
            self.retire_kv_database_picker();
            self.cancel_query_editor_input();
            self.query_detail_open = false;
        }
        if self.active == Section::Settings {
            self.retire_native_startup_diagnostics();
            crate::views::native_time_display_live::retire(self);
            self.retire_settings_cleanup();
            self.settings_content.workflow_retention.retire();
            self.retire_native_snippet_add();
            self.retire_snippet_delete_confirmation();
        }
        self.close_sql_search();
        self.active = section;
        #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
        self.sync_general_locale_entry();
        self.sync_query_tool_target();
        if matches!(section, Section::Connections)
            || (section == Section::Tools && self.desktop.supports_native_transfer())
        {
            self.ensure_desktop_connections();
        }
        if section == Section::Dashboards {
            if self.desktop.dashboard_read_only() {
                if entering {
                    self.load_recorded_dashboards();
                }
            } else if self.uses_exact_dashboard_route() || self.desktop.supports_native_dashboard_sql_add()
            {
                self.refresh_visible_dashboard_reports(true);
            } else if !self.desktop.supports_native_legacy_dashboard_report() {
                self.refresh_widget_bars();
            }
        }
        if matches!(section, Section::Wapps | Section::WorkspacePages)
            && (!self.wapps_loaded || (entering && self.desktop.wapp_listing_is_read_only()))
        {
            // Both modes use the same installed list. The native profile
            // can change externally, so refresh when entering either page.
            self.fetch_wapps();
        }
        if section == Section::Workflows {
            if entering {
                self.retire_workflow_editor_mount();
            }
            // T145: React's page mount effect (`WorkflowPage.tsx:231-241`) —
            // the real halves run: the workflow list (`loadWorkflows`) and
            // the connections (`reloadConnections`, into the form's slot).
            // The command seams stay: `workflowGetDir` keeps the dir slot
            // empty (React's own conditional then hides the open-dir
            // button), and the reload/listeners need their use cases. React
            // refetches on every mount — the section entry is this build's
            // mount — so no `loaded` guard here (the wapps page's own).
            self.fetch_workflow_list();
            self.reload_workflow_connections();
            if entering && self.desktop.workflow_read_only()
                && self.workflow_side_tab == crate::views::page_model::WorkflowSideTab::History
            {
                self.load_workflow_history();
            }
        }
    }

    /// Enter the full-window settings view, retaining the current mode and
    /// its state. A deep link received while already in Settings changes the
    /// subsection without losing the original return route.
    pub fn open_settings(&mut self, subsection: Option<&str>) {
        self.close_navigator_value_search();
        self.close_native_object_search();
        if self.active == Section::Settings {
            if let Some(subsection) = subsection {
                self.set_settings_section(subsection);
            }
            return;
        }
        if !self.kv_can_leave() {
            return;
        }
        self.retire_table_time_display_route();
        if self.active == Section::Dashboards {
            self.retire_recorded_dashboard();
            self.retire_dashboard_sql_drawer();
            self.retire_exact_dashboard_chart();
            self.retire_native_dashboard_delete();
            self.retire_native_dashboard_rename();
        }
        if self.active == Section::Workflows {
            self.retire_workflow_history_read();
            self.retire_workflow_csv_picker();
            self.retire_workflow_editor_mount();
        }
        crate::views::navigator_saved_object_filter::retire(self);
        self.cancel_connection_rename();
        self.retire_native_migration_history();
        self.retire_native_transfer_worker_error();
        self.navigator_saved_delete.retire_focus_origin();
        self.settings_return_section = Some(self.active);
        if self.active == Section::Workspace {
            self.retire_query_read_only_flight();
            self.cancel_query_editor_input();
        }
        self.retire_kv_database_picker();
        // Direct entry and sidebar navigation must run the same section hooks.
        self.active = Section::Settings;
        self.set_settings_section(subsection.unwrap_or("general"));
    }

    /// Reveal the previous mode without re-running the rail's explicit entry
    /// actions (e.g. fetching dashboard widgets or refreshing connections).
    pub fn leave_settings(&mut self) {
        if self.active == Section::Settings {
            self.active = self
                .settings_return_section
                .take()
                .unwrap_or(Section::Connections);
            self.set_settings_section("general");
            if self.active == Section::Dashboards && self.desktop.dashboard_read_only() {
                self.load_recorded_dashboards();
            }
            if self.active == Section::Workflows && self.desktop.workflow_read_only()
                && self.workflow_side_tab == crate::views::page_model::WorkflowSideTab::History
            {
                self.load_workflow_history();
            }
        }
    }

    /// Ask the desktop adapter for the connection list. A wired adapter's
    /// list replaces the memory port's demo list; an unwired one answers with
    /// the fixed error, which the connections page displays while the port's
    /// list stays.
    ///
    /// T020: the fetch's own failure is kept separately in
    /// [`Self::connections_load_error`] (the React store's `error`, the main
    /// window's load gate), and a failed fetch keeps the previous list —
    /// the zustand store writes only the error on failure
    /// (`connectionStore.ts:121-127`), so its `connections` survive. The
    /// unwired marker is not a load failure: the memory port answers by
    /// design (see `app.rs`'s H3 note) and the page keeps its banner.
    pub fn sync_desktop_connections(&mut self) {
        self.load_desktop_connections(true);
    }

    pub(crate) fn ensure_desktop_connections(&mut self) {
        self.load_desktop_connections(false);
    }

    fn load_desktop_connections(&mut self, refresh: bool) {
        // The incoming inventory supersedes the UI owner even if it reuses that ID.
        self.cancel_connection_rename();
        self.navigator_connection_menu = None;
        crate::views::navigator::folder_live::refresh(self);
        let pending = if refresh {
            self.desktop.refresh_connection_list()
        } else {
            self.desktop.begin_connection_list()
        };
        if pending {
            self.desktop_connections.get_or_insert_with(Vec::new);
            return;
        }
        let result = self.desktop.list_connections();
        self.apply_connection_list(result);
    }

    pub(crate) fn apply_connection_list(&mut self, result: Result<Vec<ConnectionProfile>, String>) {
        match result {
            Ok(connections) => {
                let removed: Vec<_> = self
                    .parked_redis
                    .keys()
                    .chain(
                        self.desktop_connection
                            .iter()
                            .filter(|_| self.native_kv.is_some()),
                    )
                    .filter(|id| {
                        !connections
                            .iter()
                            .any(|row| &row.id == *id && row.uses_kv_workbench())
                    })
                    .cloned()
                    .collect();
                for id in removed {
                    self.forget_parked_redis(&id);
                }
                self.desktop_connections = Some(connections);
                if self.active == Section::Workflows {
                    self.update_workflow_connections_from_inventory(false);
                }
                self.navigator_saved_delete.inventory_reloaded();
                self.desktop_error = None;
                self.failed_connection_open = None;
                self.connections_load_error = None;
            }
            Err(message) => {
                self.desktop_error = Some(message.clone());
                self.connections_load_error = if message == DESKTOP_NOT_IMPLEMENTED {
                    None
                } else {
                    Some(message)
                };
            }
        }
    }

    /// Collapse or expand a catalog node. The tree starts expanded; collapsed
    /// paths are UI state and survive catalog refreshes.
    pub fn toggle_expand(&mut self, path: &str) {
        if !self.collapsed.insert(path.to_owned()) {
            self.collapsed.remove(path);
        }
    }

    /// The mounted readers borrow the live catalog, even when empty or
    /// partially loaded. Only an absent live catalog uses the memory port.
    pub(crate) fn catalog_view(&self) -> Cow<'_, datazen_ui_api::Catalog> {
        self.desktop_catalog
            .as_ref()
            .map_or_else(|| Cow::Owned(self.workspace.catalog()), Cow::Borrowed)
    }

    /// Owned snapshot for callers that need to keep the catalog.
    pub fn catalog(&self) -> datazen_ui_api::Catalog {
        self.catalog_view().into_owned()
    }

    /// A session is open when either world says so: the memory port's, or the
    /// live host's catalog (N3). The tree's buttons and the disconnect gate
    /// on this, not on the port alone.
    pub fn session_open(&self) -> bool {
        self.workspace.session().is_some() || self.desktop_catalog.is_some()
    }

    /// A1: whether a session is currently open for this connection id — the
    /// live host's open session, or the memory port's. Drives the card
    /// list's Connected pill and Open button.
    pub fn connection_is_open(&self, id: &str) -> bool {
        self.desktop_connection.as_deref() == Some(id)
            || self
                .workspace
                .session()
                .is_some_and(|session| session.connection_id == id)
    }

    /// Re-take the catalog. Collapsed nodes stay collapsed: they live here,
    /// not in the port. A live session re-opens its connection through the
    /// same job path that opened it (N3); the memory port's catalog is the
    /// port's own truth and needs no ask.
    pub fn refresh_catalog(&mut self) {
        if self.sql_close_request.is_some()
            || crate::views::navigator_saved_delete::closing_live(self)
        {
            return;
        }
        self.sql_close_notice = None;
        if let Some(id) = self.desktop_connection.clone() {
            self.close_navigator_value_search();
            self.close_native_object_search();
            let generation = self.next_read_generation();
            if self
                .desktop
                .begin_job(AdapterJob::OpenConnection { generation, id })
            {
                self.connect_loading = Some(generation);
                self.connecting_connection_id = self.desktop_connection.clone();
                self.sync_query_tool_target();
            }
            return;
        }
        let _ = self.workspace.catalog();
    }
    pub(crate) fn set_mounted_table_view(
        &mut self,
        tab: Option<u32>,
        owner: Option<&datazen_ui_api::NativeStructureTarget>,
        view: TableView,
    ) {
        if let Some(owner) = owner {
            if self.active != Section::Workspace
                || self.tabs.selected().map(|selected| selected.id) != tab
                || self.selected_bound_table() != Some(owner)
                || !self.bound_structure_is_current(owner)
            {
                return;
            }
        } else if self.selected_bound_table().is_some() {
            // A queued legacy control cannot change a new bound inspection.
            return;
        }
        self.set_table_view(view);
    }

    pub fn set_table_view(&mut self, view: TableView) {
        if self.selected_bound_table().is_some()
            && !view.supported_by_bound_table(self.selected_bound_view())
        {
            return;
        }
        if self.table_view != view {
            self.retire_table_time_display_route();
        }
        self.table_detail.dismiss();
        self.table_freeze.dismiss();
        self.table_field_filter.dismiss();
        self.table_view = view;
        let bound = self
            .tabs
            .selected()
            .zip(self.selected_bound_table())
            .map(|(tab, owner)| (tab.id, owner.clone()));
        if let Some((id, owner)) = bound {
            self.er_open_menu.remember_view(id, owner, view);
        }
        // E1: a view switch re-asks for the selected table's structure —
        // the views render the cache, and the switch is the refresh (the
        // DDL drafts' apply refetches through the same path).
        if let Some(table) = self.selected_table() {
            self.begin_structure_read(&table);
        }
    }

    /// The settings in force: the host's once it persists them (N8), the
    /// memory port's while it does not. The adapter's read is memory-speed —
    /// the host caches its document.
    pub fn open_connection(&mut self, id: &str) {
        if self.sql_close_request.is_some()
            || crate::views::navigator_saved_delete::closing_live(self)
        {
            return;
        }
        if self.block_unsafe_connection_change(id) {
            return;
        }
        self.sql_close_notice = None;
        if !self.kv_can_handoff() {
            return;
        }
        crate::views::navigator_saved_object_filter::retire(self);
        self.cancel_connection_rename();
        self.failed_connection_open = None;
        self.desktop_error = None;
        // N3: a live host opens the connection as a job — real driver IO off
        // the frame loop. Until the catalog (or the failure sentence) lands
        // the page stays put and says the connect is in flight; the memory
        // port's instant path answers when the host declines.
        self.close_navigator_value_search();
        self.close_native_object_search();
        self.navigator_saved_delete.retire_focus_origin();
        let generation = self.next_read_generation();
        if self.desktop.begin_job(AdapterJob::OpenConnection {
            generation,
            id: id.to_owned(),
        }) {
            self.connect_loading = Some(generation);
            self.connecting_connection_id = Some(id.to_owned());
            self.sync_query_tool_target();
            return;
        }
        if self.workspace.connect(id).is_err() {
            return;
        }
        self.record_recent_connection(id);
        self.collapsed.clear();
        self.table_page = 0;
        self.manual_table_sorts.clear();
        self.table_page_sizes.clear();
        self.filter = None;
        self.clear_structured_filters();
        self.filter_column = 0;
        self.filter_editor = TextEdit::new(String::new());
        self.fk_breadcrumbs.clear();
        // H4: the initial page goes through the same read path as every
        // other one: the adapter's use case first, the port as the fallback.
        self.show_table("customers");
    }

    /// Record a successfully opened connection in session UI state (A1). Not
    /// persisted and no contract change; keeps the most recent entries first.
    pub fn record_recent_connection(&mut self, id: &str) {
        self.recent_connection_ids.retain(|existing| existing != id);
        self.recent_connection_ids.insert(0, id.to_owned());
        if self.recent_connection_ids.len() > 8 {
            self.recent_connection_ids.truncate(8);
        }
    }

    pub(crate) fn navigator_uses_native_sql_disconnect(&self) -> bool {
        self.desktop.supports_native_sql_close()
            && self.native_kv.is_none()
            && self.desktop_connection.as_ref().is_some_and(|id| {
                self.desktop.native_sql_close_owner().is_some()
                    || self
                        .visible_profiles()
                        .iter()
                        .any(|row| row.id == *id && self.file_catalog(&row.engine).is_some())
            })
    }

    pub(crate) fn sql_disconnect_idle(&self) -> bool {
        self.connect_loading.is_none()
            && self.query_loading.is_none()
            && self.native_query.is_none()
            && !self.workflow_run_is_pending()
            && self.commit_loading.is_none()
            && self.table_loading.is_none()
            && !self.grid.is_editing()
            && self.grid.dirty_cells() == 0
            && self.table_drafts.is_empty()
            && self.column_drafts.values().all(Vec::is_empty)
            && !self.edit_preview.blocks_session_close()
            && self.query_drafts_allow_sql_disconnect()
    }

    pub(crate) fn owns_sql_close_target(
        &self,
        owner: &datazen_ui_api::native_sql_close::Owner,
    ) -> bool {
        self.native_kv.is_none()
            && self.desktop_connection.as_deref() == Some(owner.connection_id.as_str())
            && self.navigator_value_search_session_generation == Some(owner.session_generation)
            && self.connect_loading.is_none()
    }

    pub(crate) fn navigator_sql_disconnect(
        &mut self,
        owner: Option<datazen_ui_api::native_sql_close::Owner>,
    ) {
        use datazen_ui_api::native_sql_close::{Outcome, Request};

        if self.sql_close_request.is_some()
            || crate::views::navigator_saved_delete::closing_live(self)
        {
            return;
        }
        let Some(owner) = owner else {
            self.sql_close_notice =
                Some("This SQLite connection could not be disconnected.".into());
            return;
        };
        if !self.owns_sql_close_target(&owner)
            || self.desktop.native_sql_close_owner().as_ref() != Some(&owner)
        {
            self.sql_close_notice =
                Some("The connection changed before it could be disconnected.".into());
            return;
        }
        if !self.sql_disconnect_idle() {
            self.sql_close_notice = Some(
                "Finish running work and save or close your drafts before disconnecting.".into(),
            );
            return;
        }
        let Some(request_id) = self.sql_close_request_id.checked_add(1) else {
            self.sql_close_notice = Some("The disconnect request could not be started.".into());
            return;
        };
        self.sql_close_request_id = request_id;
        let request = Request { request_id, owner };
        match self.desktop.begin_native_sql_close(request.clone()) {
            Ok(()) => {
                self.sql_close_notice = None;
                self.sql_close_request = Some(request);
            }
            Err(Outcome::Busy) => self.sql_close_notice = Some("The connection is busy.".into()),
            Err(_) => {
                self.sql_close_notice = Some("The disconnect request could not be started.".into())
            }
        }
    }

    pub(crate) fn poll_navigator_sql_disconnect(&mut self) -> bool {
        use datazen_ui_api::native_sql_close::Outcome;

        let Some(delivery) = self.desktop.poll_native_sql_close() else {
            return false;
        };
        if self.sql_close_request.as_ref() != Some(&delivery.request) {
            return false;
        }
        self.sql_close_request = None;
        if !self.owns_sql_close_target(&delivery.request.owner)
            || self
                .desktop
                .native_sql_close_owner()
                .is_some_and(|current| current != delivery.request.owner)
        {
            return true;
        }
        // The host is not allowed to remove drafts. An input that somehow
        // arrived outside the pending surface must still keep its document.
        if !self.sql_disconnect_idle() {
            self.sql_close_notice =
                Some("The session changed while disconnecting; your drafts were kept.".into());
            return true;
        }
        match delivery.outcome {
            Outcome::Closed => self.disconnect(),
            Outcome::DetachedCleanupUnconfirmed => {
                self.disconnect();
                self.desktop_error = Some(
                    "The session was detached, but driver cleanup could not be confirmed.".into(),
                );
            }
            Outcome::Stale => {
                self.sql_close_notice =
                    Some("The connection changed before it could be disconnected.".into())
            }
            Outcome::Busy | Outcome::Unavailable => {
                self.sql_close_notice =
                    Some("The host did not confirm disconnecting this session.".into())
            }
        }
        true
    }

    pub fn disconnect(&mut self) {
        if self.native_query.is_some() {
            self.sql_close_notice = Some(
                "Finish running work and save or close your drafts before disconnecting.".into(),
            );
            return;
        }
        if !self.kv_can_leave() {
            return;
        }
        self.clear_disconnected_workspace();
    }

    pub(crate) fn clear_disconnected_workspace(&mut self) {
        crate::views::navigator_saved_object_filter::retire(self);
        self.close_navigator_value_search();
        self.close_native_object_search();
        self.close_kv_workbench();
        self.desktop.release_workspace_session();
        self.workspace.disconnect();
        self.table_detail.dismiss();
        self.table_freeze.clear_session();
        self.table_field_filter.clear_session();
        crate::views::navigator::native_objects::clear(self);
        self.query_tool_reset_session();
        self.hub.clear_session();
        self.tabs = Tabs::new();
        self.table_drafts = Default::default();
        self.create_table = Default::default();
        self.bound_table_tabs.clear();
        self.er_open_menu.clear_table_views();
        self.bound_value_filters.clear();
        self.navigator_search_database = None;
        self.navigator_relation_action = None;
        self.bound_table = None;
        self.bound_structure = None;
        self.reset_query_editor_tabs();
        self.query_database_picker_tab = None;
        self.query_database_targets.clear();
        self.query_plan = None;
        self.grid.set_editable(false);
        self.table_page = 0;
        self.manual_table_sorts.clear();
        self.table_page_sizes.clear();
        self.filter = None;
        self.clear_structured_filters();
        self.filter_column = 0;
        self.filter_editor = TextEdit::new(String::new());
        self.collapsed.clear();
        self.close_er();
        self.er_positions.clear();
        // N1: a read the disconnect invalidates must not land later, and no
        // loading marker outlives the session it belonged to. N3: the live
        // catalog belongs to the session too.
        self.next_read_generation();
        self.table_loading = None;
        self.table_read_error = None;
        self.commit_loading = None;
        self.native_query = None;
        self.running_close_request = None;
        self.connect_loading = None;
        self.connecting_connection_id = None;
        self.failed_connection_open = None;
        self.query_completion_refresh_serial =
            self.query_completion_refresh_serial.saturating_add(1);
        self.query_completion_refresh = Default::default();
        self.desktop_catalog = None;
        self.deferred_db_catalogs = None;
        self.desktop_connection = None;
        self.navigator_value_search_session_generation = None;
        self.query_history.reset_context();
        self.clear_catalog_views();
    }
    // Keep the full identity on the tab for scoped Navigator and ER reads.
    pub(crate) fn open_bound_table_tab(
        &mut self,
        target: datazen_ui_api::NativeStructureTarget,
    ) -> Option<u32> {
        self.open_bound_table_tab_with_value_filter(target, None)
    }

    pub(crate) fn open_bound_table_tab_with_value_filter(
        &mut self,
        target: datazen_ui_api::NativeStructureTarget,
        filter: Option<datazen_ui_api::native_navigator_objects::ValuePredicate>,
    ) -> Option<u32> {
        if self.desktop_connection.as_deref() != Some(target.connection.as_str())
            || self.navigator_value_search_session_generation != Some(target.session)
            || self.connect_loading.is_some()
            || self.commit_loading.is_some()
        {
            return None;
        }
        let id = self.tabs.open_bound_table(&target)?;
        self.bound_table_tabs.insert(id, target);
        if let Some(filter) = filter {
            self.bound_value_filters.insert(id, filter);
        }
        self.table_view = TableView::Data;
        self.sync_grid_to_selected_tab();
        Some(id)
    }

    pub(crate) fn rebind_scoped_table_tabs(
        &mut self,
        connection: &str,
        session: u32,
        catalog: &datazen_ui_api::Catalog,
    ) {
        let mut retired = Vec::new();
        self.table_drafts = Default::default();
        // Rebinding replaces the exact session ownership, including of any
        // retained table subtabs used by ER primary activation.
        self.er_open_menu.clear_table_views();
        let deferred = self.deferred_db_catalogs.as_ref();
        self.bound_table_tabs.retain(|id, target| {
            if target.connection == connection {
                if target.is_present_in(catalog) {
                    target.session = session;
                    return true;
                }
                // A published database name is not a published table list.
                // Keep the tab, but leave its old session unbound until discovery.
                if deferred.is_some_and(|pending| pending.contains_key(&target.database)) {
                    return true;
                }
            }
            retired.push(*id);
            false
        });
        self.close_retired_catalog_tabs(retired);
        self.bound_table = None;
        self.bound_structure = None;
    }

    pub(crate) fn rebind_deferred_catalog_tabs(
        &mut self,
        connection: &str,
        generation: u32,
        database: &str,
    ) {
        let Some(catalog) = self.desktop_catalog.as_ref() else {
            return;
        };
        let selected = self.tabs.selected_table().map(|tab| tab.id);
        let mut selected_changed = false;
        let mut retired = Vec::new();
        self.bound_table_tabs.retain(|id, target| {
            if target.connection != connection
                || target.database != database
                || target.session == generation
            {
                return true;
            }
            selected_changed |= Some(*id) == selected;
            if target.is_present_in(catalog) {
                target.session = generation;
                true
            } else {
                retired.push(*id);
                false
            }
        });
        self.close_retired_catalog_tabs(retired);
        if selected_changed {
            self.sync_grid_to_selected_tab();
        }
    }

    fn close_retired_catalog_tabs(&mut self, retired: Vec<u32>) {
        for id in retired {
            self.tabs.close(id);
            self.bound_value_filters.remove(&id);
        }
    }

    pub fn open_table_tab(&mut self, title: &str) -> Option<u32> {
        let id = self.tabs.open(TabKind::Table, title)?;
        self.sync_query_tool_target();
        // E1: opening a table asks for its structure — the four views and
        // the outbound FK navigation render the cached answer only.
        self.begin_structure_read(title);
        self.sync_grid_to_selected_tab();
        Some(id)
    }
    pub fn open_query_tab(&mut self, title: &str) -> Option<u32> {
        let id = self.tabs.open(TabKind::Query, title)?;
        self.sync_query_tool_target();
        self.sync_grid_to_selected_tab();
        Some(id)
    }
    pub fn select_tab(&mut self, id: u32) -> bool {
        if !self.tabs.select(id) {
            return false;
        }
        self.query_database_picker_tab = None;
        self.sync_query_tool_target();
        self.sync_grid_to_selected_tab();
        true
    }

    /// T071 (segment-2's T070): the running-execution close host's ask entry —
    /// React's gate closure `confirm({...})` inside
    /// `RunningExecutionCloseHost.tsx`. The store cannot open a dialog, so it
    /// asks this host, which holds the one pending request until the human
    /// answers; each ask is a fresh mount (the epoch), so the prompt reopens
    /// at the top and its copy mark resets. The store half — the ask queue
    /// that serializes several closes behind one prompt
    /// (`askRunningExecutionGate`, "close all" over several running tabs) —
    /// is T396's port; the host assumes asks arrive serialized, as React's
    /// `useConfirmDialog` does ("one at a time by construction").
    ///
    /// The native tab strip asks through the generation-bound running
    /// query guard; other hosts can use the same dialog contract.
    pub fn ask_running_execution_close(
        &mut self,
        request: crate::views::RunningExecutionCloseRequest,
    ) {
        self.running_close_request = Some(request);
        self.running_close_epoch = self.running_close_epoch.wrapping_add(1);
        self.running_close_outcome = None;
        self.running_close_sql_copied_until = None;
    }

    /// T071: the prompt's answer — React `handleClose(result)` plus the
    /// promise's resolve: records `(request, allowed)` for the asker (`true`
    /// is "stop and close", `false` keeps the tab) and takes the prompt down.
    /// A second answer without a pending ask changes nothing, as React's
    /// settled promise resolves only once.
    pub fn answer_running_execution_close(&mut self, allowed: bool) {
        if let Some(request) = self.running_close_request.take() {
            self.running_close_sql_copied_until = None;
            if allowed {
                self.stop_confirmed_tab(&request);
            } else {
                self.discard_running_close_intent(&request);
            }
            self.running_close_outcome = Some((request, allowed));
        }
    }
}

#[cfg(test)]
mod lazy_catalog_tests {
    use super::*;
    use crate::workspace_state::catalog_deferred::DeferredDatabase;
    use datazen_ui_api::ports::{ConnectionPort, TablePort};
    use datazen_ui_api::{
        AdapterDelivery, Catalog, ColumnFilter, ColumnSort, DatabaseNode, DesktopAdapter,
        NativeStructureTarget, SchemaNode, TablePage,
    };
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Default)]
    struct Port {
        jobs: Rc<RefCell<Vec<AdapterJob>>>,
    }

    datazen_ui_api::default_desktop_ports!(Port);

    impl ConnectionPort for Port {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(Vec::new())
        }

        fn begin_database_catalog_view(&mut self, _: &str, _: u32, _: &str) -> bool {
            true
        }
    }

    impl TablePort for Port {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            Err(DESKTOP_NOT_IMPLEMENTED.into())
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            Err(DESKTOP_NOT_IMPLEMENTED.into())
        }
    }

    impl DesktopAdapter for Port {
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            self.jobs.borrow_mut().push(job);
            true
        }
    }

    #[test]
    fn retained_tab_waits_for_the_exact_database_in_its_new_generation() {
        let port = Port::default();
        let jobs = port.jobs.clone();
        let mut state = AppState::default();
        state.desktop = Box::new(port);
        state.desktop_connection = Some("conn".into());
        state.navigator_value_search_session_generation = Some(8);
        state.read_generation = 9;
        state.connect_loading = Some(9);
        let catalog = Catalog {
            databases: vec![DatabaseNode {
                name: "b".into(),
                schemas: Vec::new(),
            }],
        };
        let old = NativeStructureTarget {
            connection: "conn".into(),
            session: 8,
            database: "b".into(),
            schema: "s".into(),
            table: "orders".into(),
        };
        let id = state.tabs.open_bound_table(&old).unwrap();
        state.bound_table_tabs.insert(id, old.clone());
        state.deliver_host_job(AdapterDelivery::ConnectionOpenedDeferred {
            generation: 9,
            id: "conn".into(),
            catalog,
            unloaded_databases: vec!["b".into()],
        });
        assert_eq!(state.bound_table_tabs.get(&id), Some(&old));
        assert_eq!(
            state.database_catalog_status("conn", "b"),
            Some(&DeferredDatabase::Loading)
        );
        assert!(!state.begin_database_catalog_view("conn", "b"));
        assert!(jobs.borrow().is_empty());
        let result = DatabaseNode {
            name: "b".into(),
            schemas: vec![SchemaNode {
                name: "s".into(),
                tables: vec!["orders".into()],
                views: Vec::new(),
            }],
        };
        let delivery =
            |connection: &str, generation, result| AdapterDelivery::DatabaseCatalogLoaded {
                connection: connection.into(),
                generation,
                database: "b".into(),
                result,
            };
        state.deliver_host_job(delivery("conn", 8, Ok(result.clone())));
        state.deliver_host_job(delivery("other", 9, Ok(result.clone())));
        assert_eq!(state.bound_table_tabs.get(&id), Some(&old));
        assert!(jobs.borrow().is_empty());

        state.deliver_host_job(delivery("conn", 9, Err("temporary failure".into())));
        assert_eq!(
            state.database_catalog_status("conn", "b"),
            Some(&DeferredDatabase::Failed("temporary failure".into())),
        );
        assert_eq!(state.bound_table_tabs.get(&id), Some(&old));
        assert!(state.begin_database_catalog_view("conn", "b"));
        state.deliver_host_job(delivery("conn", 9, Ok(result.clone())));
        assert_eq!(state.database_catalog_status("conn", "b"), None);
        assert!(state
            .deferred_db_catalogs
            .as_ref()
            .is_some_and(|pending| pending.is_empty()));
        assert!(!state.begin_database_catalog_view("conn", "b"));
        let new = NativeStructureTarget { session: 9, ..old };
        assert_eq!(state.bound_table_tabs.get(&id), Some(&new));
        assert!(jobs.borrow().iter().any(|job| matches!(job,
            AdapterJob::ReadBoundTable { target, .. } if *target == new)));
    }
}
