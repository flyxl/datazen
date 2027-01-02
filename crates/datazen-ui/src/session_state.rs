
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
                self.query.query_detail_open = false;
            }
            self.connection.navigator_connection_menu = None;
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
            self.workflow.retire_workflow_history_read();
            self.retire_table_time_display_route();
            if self.active == Section::Dashboards {
                self.dashboard.retire_recorded_dashboard();
                self.retire_dashboard_sql_drawer();
                self.dashboard.native_legacy_report_runs.retire();
                self.retire_exact_dashboard_chart();
                self.retire_native_dashboard_delete();
                self.retire_native_dashboard_rename();
            }
            crate::views::navigator_saved_object_filter::retire(self);
            self.connection.navigator_saved_delete.retire_focus_origin();
            self.retire_workflow_csv_picker();
            self.cancel_connection_rename();
            self.retire_native_migration_history();
            self.retire_native_transfer_worker_error();
            self.connection.navigator_connection_menu = None;
            self.close_add_to_dashboard();
            self.close_native_object_search();
        }
        if self.active == Section::Workspace && section != Section::Workspace {
            self.retire_query_read_only_flight();
            self.retire_kv_database_picker();
            self.cancel_query_editor_input();
            self.query.query_detail_open = false;
        }
        if self.active == Section::Settings {
            self.settings.settings_content.editor_font_size_draft = None;
            self.retire_native_startup_diagnostics();
            crate::views::native_time_display_live::retire(self);
            self.retire_settings_cleanup();
            self.settings.settings_content.workflow_retention.retire();
            self.retire_native_snippet_add();
            self.retire_snippet_delete_confirmation();
        }
        self.close_sql_search();
        self.active = section;
        if entering && self.in_settings_section("editor") {
            self.refresh_remote_snippets();
            self.desktop.refresh_async_editor_preferences();
        }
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
            && (!self.wapp.wapps_loaded || (entering && self.desktop.wapp_listing_is_read_only()))
        {
            self.fetch_wapps();
        }
        if section == Section::Workflows {
            if entering {
                self.retire_workflow_editor_mount();
            }
            self.fetch_workflow_list();
            self.reload_workflow_connections();
            if entering && self.desktop.workflow_read_only()
                && self.workflow.workflow_side_tab == crate::views::page_model::WorkflowSideTab::History
            {
                self.load_workflow_history();
            }
        }
    }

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
            self.dashboard.retire_recorded_dashboard();
            self.retire_dashboard_sql_drawer();
            self.retire_exact_dashboard_chart();
            self.retire_native_dashboard_delete();
            self.retire_native_dashboard_rename();
        }
        if self.active == Section::Workflows {
            self.workflow.retire_workflow_history_read();
            self.retire_workflow_csv_picker();
            self.retire_workflow_editor_mount();
        }
        crate::views::navigator_saved_object_filter::retire(self);
        self.cancel_connection_rename();
        self.retire_native_migration_history();
        self.retire_native_transfer_worker_error();
        self.connection.navigator_saved_delete.retire_focus_origin();
        self.settings_return_section = Some(self.active);
        if self.active == Section::Workspace {
            self.retire_query_read_only_flight();
            self.cancel_query_editor_input();
        }
        self.retire_kv_database_picker();
        self.active = Section::Settings;
        self.set_settings_section(subsection.unwrap_or("general"));
    }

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
                && self.workflow.workflow_side_tab == crate::views::page_model::WorkflowSideTab::History
            {
                self.load_workflow_history();
            }
        }
    }

    pub fn sync_desktop_connections(&mut self) {
        self.load_desktop_connections(true);
    }

    pub(crate) fn ensure_desktop_connections(&mut self) {
        self.load_desktop_connections(false);
    }

    fn load_desktop_connections(&mut self, refresh: bool) {
        self.cancel_connection_rename();
        self.connection.navigator_connection_menu = None;
        crate::views::navigator::folder_live::refresh(self);
        let pending = if refresh {
            self.desktop.refresh_connection_list()
        } else {
            self.desktop.begin_connection_list()
        };
        if pending {
            self.connection.desktop_connections.get_or_insert_with(Vec::new);
            return;
        }
        let result = self.desktop.list_connections();
        self.apply_connection_list(result);
    }

    pub(crate) fn apply_connection_list(&mut self, result: Result<Vec<ConnectionProfile>, String>) {
        match result {
            Ok(connections) => {
                let removed: Vec<_> = self
                    .connection.parked_redis
                    .keys()
                    .chain(
                        self.connection.desktop_connection
                            .iter()
                            .filter(|_| self.connection.native_kv.is_some()),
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
                self.connection.desktop_connections = Some(connections);
                if self.active == Section::Workflows {
                    self.update_workflow_connections_from_inventory(false);
                }
                self.connection.navigator_saved_delete.inventory_reloaded();
                self.connection.desktop_error = None;
                self.connection.failed_connection_open = None;
                self.connection.connections_load_error = None;
            }
            Err(message) => {
                self.connection.desktop_error = Some(message.clone());
                self.connection.connections_load_error = if message == DESKTOP_NOT_IMPLEMENTED {
                    None
                } else {
                    Some(message)
                };
            }
        }
    }

    pub fn toggle_expand(&mut self, path: &str) {
        if !self.shell.collapsed.insert(path.to_owned()) {
            self.shell.collapsed.remove(path);
        }
    }

    pub(crate) fn catalog_view(&self) -> Cow<'_, datazen_ui_api::Catalog> {
        self.connection.desktop_catalog
            .as_ref()
            .map_or_else(|| Cow::Owned(self.workspace.catalog()), Cow::Borrowed)
    }

    pub fn catalog(&self) -> datazen_ui_api::Catalog {
        self.catalog_view().into_owned()
    }

    pub fn session_open(&self) -> bool {
        self.workspace.session().is_some() || self.connection.desktop_catalog.is_some()
    }

    pub fn connection_is_open(&self, id: &str) -> bool {
        self.connection.desktop_connection.as_deref() == Some(id)
            || self
                .workspace
                .session()
                .is_some_and(|session| session.connection_id == id)
    }

    pub fn refresh_catalog(&mut self) {
        if self.query.sql_close_request.is_some()
            || crate::views::navigator_saved_delete::closing_live(self)
        {
            return;
        }
        self.query.sql_close_notice = None;
        if let Some(id) = self.connection.desktop_connection.clone() {
            self.close_navigator_value_search();
            self.close_native_object_search();
            let generation = self.next_read_generation();
            if self
                .desktop
                .begin_job(AdapterJob::OpenConnection { generation, id: id.clone() })
            {
                self.connection.begin_pending_open(generation, id);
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
        if self.table.table_view != view {
            self.retire_table_time_display_route();
        }
        self.table.table_detail.dismiss();
        self.table.table_freeze.dismiss();
        self.table.table_field_filter.dismiss();
        self.table.table_view = view;
        let bound = self
            .tabs
            .selected()
            .zip(self.selected_bound_table())
            .map(|(tab, owner)| (tab.id, owner.clone()));
        if let Some((id, owner)) = bound {
            self.schema.er_open_menu.remember_view(id, owner, view);
        }
        if let Some(table) = self.selected_table() {
            self.begin_structure_read(&table);
        }
    }

    pub fn open_connection(&mut self, id: &str) {
        if self.query.sql_close_request.is_some()
            || crate::views::navigator_saved_delete::closing_live(self)
        {
            return;
        }
        if self.block_unsafe_connection_change(id) {
            return;
        }
        self.query.sql_close_notice = None;
        if !self.kv_can_handoff() {
            return;
        }
        crate::views::navigator_saved_object_filter::retire(self);
        self.cancel_connection_rename();
        self.connection.failed_connection_open = None;
        self.connection.desktop_error = None;
        self.close_navigator_value_search();
        self.close_native_object_search();
        self.connection.navigator_saved_delete.retire_focus_origin();
        let generation = self.next_read_generation();
        if self.desktop.begin_job(AdapterJob::OpenConnection {
            generation,
            id: id.to_owned(),
        }) {
            self.connection.begin_pending_open(generation, id.to_owned());
            self.sync_query_tool_target();
            return;
        }
        if self.workspace.connect(id).is_err() {
            return;
        }
        self.record_recent_connection(id);
        self.shell.collapsed.clear();
        self.table.active.table_page = 0;
        self.table.manual_table_sorts.clear();
        self.table.table_page_sizes.clear();
        self.table.active.filter = None;
        self.clear_structured_filters();
        self.table.active.filter_column = 0;
        self.table.active.filter_editor = TextEdit::new(String::new());
        self.table.fk_breadcrumbs.clear();
        self.show_table("customers");
    }

    pub fn record_recent_connection(&mut self, id: &str) {
        self.connection.record_recent_connection(id);
    }

    pub(crate) fn navigator_uses_native_sql_disconnect(&self) -> bool {
        self.desktop.supports_native_sql_close()
            && self.connection.native_kv.is_none()
            && self.connection.desktop_connection.as_ref().is_some_and(|id| {
                self.desktop.native_sql_close_owner().is_some()
                    || self
                        .visible_profiles()
                        .iter()
                        .any(|row| row.id == *id && self.file_catalog(&row.engine).is_some())
            })
    }

    pub(crate) fn sql_disconnect_idle(&self) -> bool {
        self.connection.connect_loading.is_none()
            && self.query.query_loading.is_none()
            && self.query.native_query.is_none()
            && !self.workflow_run_is_pending()
            && self.table.commit_loading.is_none()
            && self.table.table_loading.is_none()
            && !self.table.active.grid.is_editing()
            && self.table.active.grid.dirty_cells() == 0
            && self.table.table_drafts.is_empty()
            && self.schema.column_drafts.values().all(Vec::is_empty)
            && !self.table.edit_preview.blocks_session_close()
            && self.query_drafts_allow_sql_disconnect()
    }

    pub(crate) fn owns_sql_close_target(
        &self,
        owner: &datazen_ui_api::native_sql_close::Owner,
    ) -> bool {
        self.connection.native_kv.is_none()
            && self.connection.desktop_connection.as_deref() == Some(owner.connection_id.as_str())
            && self.connection.navigator_value_search_session_generation == Some(owner.session_generation)
            && self.connection.connect_loading.is_none()
    }

    pub(crate) fn navigator_sql_disconnect(
        &mut self,
        owner: Option<datazen_ui_api::native_sql_close::Owner>,
    ) {
        use datazen_ui_api::native_sql_close::{Outcome, Request};

        if self.query.sql_close_request.is_some()
            || crate::views::navigator_saved_delete::closing_live(self)
        {
            return;
        }
        let Some(owner) = owner else {
            self.query.sql_close_notice =
                Some("This SQLite connection could not be disconnected.".into());
            return;
        };
        if !self.owns_sql_close_target(&owner)
            || self.desktop.native_sql_close_owner().as_ref() != Some(&owner)
        {
            self.query.sql_close_notice =
                Some("The connection changed before it could be disconnected.".into());
            return;
        }
        if !self.sql_disconnect_idle() {
            self.query.sql_close_notice = Some(
                "Finish running work and save or close your drafts before disconnecting.".into(),
            );
            return;
        }
        let Some(request_id) = self.query.sql_close_request_id.checked_add(1) else {
            self.query.sql_close_notice = Some("The disconnect request could not be started.".into());
            return;
        };
        self.query.sql_close_request_id = request_id;
        let request = Request { request_id, owner };
        match self.desktop.begin_native_sql_close(request.clone()) {
            Ok(()) => {
                self.query.sql_close_notice = None;
                self.query.sql_close_request = Some(request);
            }
            Err(Outcome::Busy) => self.query.sql_close_notice = Some("The connection is busy.".into()),
            Err(_) => {
                self.query.sql_close_notice = Some("The disconnect request could not be started.".into())
            }
        }
    }

    pub(crate) fn poll_navigator_sql_disconnect(&mut self) -> bool {
        use datazen_ui_api::native_sql_close::Outcome;

        let Some(delivery) = self.desktop.poll_native_sql_close() else {
            return false;
        };
        if self.query.sql_close_request.as_ref() != Some(&delivery.request) {
            return false;
        }
        self.query.sql_close_request = None;
        if !self.owns_sql_close_target(&delivery.request.owner)
            || self
                .desktop
                .native_sql_close_owner()
                .is_some_and(|current| current != delivery.request.owner)
        {
            return true;
        }
        if !self.sql_disconnect_idle() {
            self.query.sql_close_notice =
                Some("The session changed while disconnecting; your drafts were kept.".into());
            return true;
        }
        match delivery.outcome {
            Outcome::Closed => self.disconnect(),
            Outcome::DetachedCleanupUnconfirmed => {
                self.disconnect();
                self.connection.desktop_error = Some(
                    "The session was detached, but driver cleanup could not be confirmed.".into(),
                );
            }
            Outcome::Stale => {
                self.query.sql_close_notice =
                    Some("The connection changed before it could be disconnected.".into())
            }
            Outcome::Busy | Outcome::Unavailable => {
                self.query.sql_close_notice =
                    Some("The host did not confirm disconnecting this session.".into())
            }
        }
        true
    }

    pub fn disconnect(&mut self) {
        if self.query.native_query.is_some() {
            self.query.sql_close_notice = Some(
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
        self.table.table_detail.dismiss();
        self.table.table_freeze.clear_session();
        self.table.table_field_filter.clear_session();
        crate::views::navigator::native_objects::clear(self);
        self.query_tool_reset_session();
        self.hub.clear_session();
        self.tabs = Tabs::new();
        self.table.reset_drafts();
        self.connection.create_table = Default::default();
        self.table.bound_table_tabs.clear();
        self.schema.er_open_menu.clear_table_views();
        self.table.bound_value_filters.clear();
        self.connection.navigator_search_database = None;
        self.connection.navigator_relation_action = None;
        self.table.active.bound_table = None;
        self.schema.bound_structure = None;
        self.reset_query_editor_tabs();
        self.query.query_database_picker_tab = None;
        self.query.query_database_targets.clear();
        self.query.query_plan = None;
        self.table.active.grid.set_editable(false);
        self.table.active.table_page = 0;
        self.table.manual_table_sorts.clear();
        self.table.table_page_sizes.clear();
        self.table.active.filter = None;
        self.clear_structured_filters();
        self.table.active.filter_column = 0;
        self.table.active.filter_editor = TextEdit::new(String::new());
        self.shell.collapsed.clear();
        self.close_er();
        self.schema.er_positions.clear();
        self.next_read_generation();
        self.table.table_loading = None;
        self.table.table_read_error = None;
        self.table.commit_loading = None;
        self.query.native_query = None;
        self.shell.running_close_request = None;
        self.connection.clear_pending_open();
        self.connection.failed_connection_open = None;
        self.query.query_completion_refresh_serial =
            self.query.query_completion_refresh_serial.saturating_add(1);
        self.query.query_completion_refresh = Default::default();
        self.connection.clear_active_session();
        self.query.query_history.reset_context();
        self.clear_catalog_views();
    }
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
        if self.connection.desktop_connection.as_deref() != Some(target.connection.as_str())
            || self.connection.navigator_value_search_session_generation != Some(target.session)
            || self.connection.connect_loading.is_some()
            || self.table.commit_loading.is_some()
        {
            return None;
        }
        let id = self.tabs.open_bound_table(&target)?;
        self.table.bound_table_tabs.insert(id, target);
        if let Some(filter) = filter {
            self.table.bound_value_filters.insert(id, filter);
        }
        self.table.table_view = TableView::Data;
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
        self.table.reset_drafts();
        self.schema.er_open_menu.clear_table_views();
        let deferred = self.connection.deferred_db_catalogs.as_ref();
        self.table.bound_table_tabs.retain(|id, target| {
            if target.connection == connection {
                if target.is_present_in(catalog) {
                    target.session = session;
                    return true;
                }
                if deferred.is_some_and(|pending| pending.contains_key(&target.database)) {
                    return true;
                }
            }
            retired.push(*id);
            false
        });
        self.close_retired_catalog_tabs(retired);
        self.table.active.bound_table = None;
        self.schema.bound_structure = None;
    }

    pub(crate) fn rebind_deferred_catalog_tabs(
        &mut self,
        connection: &str,
        generation: u32,
        database: &str,
    ) {
        let Some(catalog) = self.connection.desktop_catalog.as_ref() else {
            return;
        };
        let selected = self.tabs.selected_table().map(|tab| tab.id);
        let mut selected_changed = false;
        let mut retired = Vec::new();
        self.table.bound_table_tabs.retain(|id, target| {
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
            self.table.bound_value_filters.remove(&id);
        }
    }

    pub fn open_table_tab(&mut self, title: &str) -> Option<u32> {
        let id = self.tabs.open(TabKind::Table, title)?;
        self.sync_query_tool_target();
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
        self.query.query_database_picker_tab = None;
        self.sync_query_tool_target();
        self.sync_grid_to_selected_tab();
        true
    }

    pub fn answer_running_execution_close(&mut self, allowed: bool) {
        if let Some(request) = self.shell.take_running_execution_close() {
            if allowed {
                self.stop_confirmed_tab(&request);
            } else {
                self.discard_running_close_intent(&request);
            }
            self.shell.running_close_outcome = Some((request, allowed));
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
        state.connection.desktop_connection = Some("conn".into());
        state.connection.navigator_value_search_session_generation = Some(8);
        state.table.read_generation = 9;
        state.connection.connect_loading = Some(9);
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
        state.table.bound_table_tabs.insert(id, old.clone());
        state.deliver_host_job(AdapterDelivery::ConnectionOpenedDeferred {
            generation: 9,
            id: "conn".into(),
            catalog,
            unloaded_databases: vec!["b".into()],
        });
        assert_eq!(state.table.bound_table_tabs.get(&id), Some(&old));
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
        assert_eq!(state.table.bound_table_tabs.get(&id), Some(&old));
        assert!(jobs.borrow().is_empty());

        state.deliver_host_job(delivery("conn", 9, Err("temporary failure".into())));
        assert_eq!(
            state.database_catalog_status("conn", "b"),
            Some(&DeferredDatabase::Failed("temporary failure".into())),
        );
        assert_eq!(state.table.bound_table_tabs.get(&id), Some(&old));
        assert!(state.begin_database_catalog_view("conn", "b"));
        state.deliver_host_job(delivery("conn", 9, Ok(result.clone())));
        assert_eq!(state.database_catalog_status("conn", "b"), None);
        assert!(state
            .connection.deferred_db_catalogs
            .as_ref()
            .is_some_and(|pending| pending.is_empty()));
        assert!(!state.begin_database_catalog_view("conn", "b"));
        let new = NativeStructureTarget { session: 9, ..old };
        assert_eq!(state.table.bound_table_tabs.get(&id), Some(&new));
        assert!(jobs.borrow().iter().any(|job| matches!(job,
            AdapterJob::ReadBoundTable { target, .. } if *target == new)));
        let old = NativeStructureTarget { session: 8, ..new.clone() };
        let read = state.table.active.bound_table.as_ref().unwrap().0;
        let structure = state.schema.bound_structure.as_ref().unwrap().0;
        assert_eq!(state.table.table_loading, Some(read));
        let error_before = state.table.table_read_error.clone();
        state.deliver_host_job(AdapterDelivery::BoundTable {
            generation: read, target: old.clone(), result: Err("retired same profile read".into()),
        });
        state.deliver_host_job(AdapterDelivery::BoundStructure {
            generation: structure, target: old, result: Err("retired same profile structure".into()),
        });
        assert_eq!(state.table.table_loading, Some(read));
        assert_eq!(state.table.table_read_error, error_before);
        assert!(state.table.active.bound_table.as_ref().is_some_and(|(g,t,b)| *g == read && t == &new && !b.completed));
        assert!(state.schema.bound_structure.as_ref().is_some_and(|(g,t,b)| *g == structure && t == &new && b.is_none()));
    }
}
