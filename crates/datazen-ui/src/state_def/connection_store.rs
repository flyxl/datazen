use super::{KvDraft, ProbeState};
use crate::workspace_state::catalog_deferred::DeferredDatabase;
use datazen_ui_api::{Catalog, ConnectionProfile, DatabaseNode};
use rune::TextEdit;

crate::state_macros::state_with_defaults! {
    pub struct ConnectionStore {
        pub desktop_connections: Option<Vec<ConnectionProfile>>,
        pub desktop_error: Option<String>,
        pub connections_load_error: Option<String>,
        pub(crate) create_table: crate::native_create_table::CreateTable,
        pub(crate) native_admin_create: crate::native_admin_create::AdminCreate,
        pub(crate) native_create_user: crate::native_create_user::NativeCreateUser,
        pub(crate) native_close_database: crate::native_close_database::NativeCloseDatabase,
        pub(crate) navigator_commands: crate::navigator_commands::Commands,
        pub(crate) navigator_saved_delete: crate::views::navigator_saved_delete::SavedDelete,
        pub(crate) navigator_saved_object_filter: crate::views::navigator_saved_object_filter::Slot,
        pub(crate) navigator_connection_menu: Option<crate::views::NavigatorConnectionMenuRequest>,
        pub(crate) navigator_table_structure_menu:
            Option<crate::views::navigator_object_structure::Request>,
        pub(crate) navigator_relation_action:
            Option<crate::views::navigator_object_structure::PendingAction>,
        pub navigator_filter: TextEdit = TextEdit::new(String::new()),
        pub(crate) navigator_order_drag: crate::views::navigator::order_live::DragState,
        pub(crate) navigator_hidden: bool,
        pub(crate) navigator_revealed_row: Option<String>,
        pub(crate) native_batch_export: crate::views::navigator::native_batch_export::NativeBatchExport,
        pub(crate) navigator_single_export:
            crate::views::navigator::native_batch_export::single::SingleExport,
        pub(crate) native_monitor: crate::views::navigator::native_monitor::NativeMonitor,
        pub(crate) navigator_objects: crate::views::navigator::native_objects::NavigatorObjects,
        pub(crate) navigator_connection_branch: Option<(String, String)>,
        pub(crate) native_folders: crate::views::navigator::folder_live::FolderUi,
        pub recent_connection_ids: Vec<String>,
        pub connect_loading: Option<u32>,
        pub(crate) connecting_connection_id: Option<String>,
        pub(crate) failed_connection_open: Option<(String, String)>,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        pub(crate) onboarding_sample_open: Option<(u32, String, bool)>,
        pub desktop_catalog: Option<datazen_ui_api::Catalog>,
        pub(crate) deferred_db_catalogs: Option<
            std::collections::BTreeMap<String, crate::workspace_state::catalog_deferred::DeferredDatabase>,
        >,
        pub(crate) native_kv: Option<crate::views::native_kv::KvWorkbench>,
        pub(crate) parked_redis:
            std::collections::BTreeMap<String, crate::views::native_kv::KvWorkbench>,
        pub desktop_connection: Option<String>,
        pub connection_search: TextEdit = TextEdit::new(String::new()),
        pub connections_show_all: bool,
        pub home_copied_id: Option<String>,
        pub home_copied_until: Option<f64>,
        pub connection_dialog_open: bool,
        pub(crate) connection_edit: Option<crate::connections_io_state::ConnectionEdit>,
        pub(crate) connection_rename: Option<crate::connections_io_state::ConnectionRename>,
        pub connection_dialog_epoch: u64,
        pub(crate) connection_mutation_id: u64,
        pub(crate) connection_save: crate::connections_io_state::ConnectionSaveState,
        pub import_dialog_open: bool,
        pub(crate) navigator_connection_export: crate::views::navigator::connection_export_live::Slot,
        pub(crate) connection_driver_query: TextEdit = TextEdit::new(""),
        pub connection_name: TextEdit = TextEdit::new(String::new()),
        pub connection_engine: TextEdit = TextEdit::new(String::new()),
        pub(crate) connection_form_snapshots:
            std::collections::BTreeMap<String, crate::connections_io_state::ConnectionFormSnapshot>,
        pub(crate) kv_draft: KvDraft,
        pub connection_address: TextEdit = TextEdit::new(String::new()),
        pub(crate) connection_port: TextEdit = TextEdit::new(""),
        pub connection_username: TextEdit = TextEdit::new(String::new()),
        pub connection_password: TextEdit = TextEdit::new(String::new()),
        pub connection_database: TextEdit = TextEdit::new(String::new()),
        pub connection_error: Option<String>,
        pub(crate) connection_probe_id: u64,
        pub(crate) connection_probe: ProbeState<datazen_ui_api::ConnectionProbeError>,
        pub(crate) connection_ssh_preset: crate::views::connection_ssh_preset::Editor,
        pub navigator_value_search_session_generation: Option<u32>,
        pub(crate) native_object_search: crate::views::navigator::native_object_search::SearchState,
        pub(crate) native_value_search: crate::views::navigator::native_value_search::NativeValueSearch,
        pub(crate) navigator_search_database: Option<(u32, String)>,
        pub value_search_value: TextEdit = TextEdit::new(String::new()),
        pub value_search_mode: u32,
        pub value_search_generation: u32,
        pub value_search_loading: Option<u32>,
        pub value_search_error: Option<String>,
        pub value_search_hits: Vec<datazen_ui_api::ValueSearchHit>,
        pub value_search_query: String,
    }
}

impl ConnectionStore {
    pub(crate) fn begin_pending_open(&mut self, generation: u32, id: String) {
        self.connect_loading = Some(generation);
        self.connecting_connection_id = Some(id);
    }

    pub(crate) fn finish_pending_open(&mut self, generation: u32) {
        if self.connect_loading == Some(generation) {
            self.clear_pending_open();
        }
    }

    pub(crate) fn clear_pending_open(&mut self) {
        self.connect_loading = None;
        self.connecting_connection_id = None;
    }

    pub(crate) fn set_deferred_catalogs(&mut self, unloaded_databases: Option<Vec<String>>) {
        self.deferred_db_catalogs = unloaded_databases.map(|names| {
            names
                .into_iter()
                .map(|name| (name, DeferredDatabase::Unloaded))
                .collect()
        });
    }

    pub(crate) fn bind_active_session(&mut self, id: String, generation: u32, catalog: Catalog) {
        self.desktop_catalog = Some(catalog);
        self.desktop_connection = Some(id);
        self.navigator_value_search_session_generation = Some(generation);
    }

    pub(crate) fn clear_active_session(&mut self) {
        self.desktop_catalog = None;
        self.deferred_db_catalogs = None;
        self.desktop_connection = None;
        self.navigator_value_search_session_generation = None;
    }

    pub(crate) fn session_scope(&self) -> Option<(&str, u32)> {
        Some((
            self.desktop_connection.as_deref()?,
            self.navigator_value_search_session_generation?,
        ))
    }

    pub(crate) fn matches_session(&self, connection: &str, generation: u32) -> bool {
        self.session_scope() == Some((connection, generation))
    }

    pub(crate) fn database_catalog_status(
        &self,
        connection: &str,
        database: &str,
    ) -> Option<&DeferredDatabase> {
        if self.desktop_connection.as_deref() != Some(connection) {
            return None;
        }
        self.deferred_db_catalogs.as_ref()?.get(database)
    }

    pub(crate) fn begin_database_catalog_view(
        &mut self,
        connection: &str,
        database: &str,
        submit: impl FnOnce(u32) -> bool,
    ) -> bool {
        let Some(generation) = self.navigator_value_search_session_generation else {
            return false;
        };
        if self.connect_loading.is_some() || self.desktop_connection.as_deref() != Some(connection)
        {
            return false;
        }
        let Some(status) = self
            .deferred_db_catalogs
            .as_mut()
            .and_then(|pending| pending.get_mut(database))
        else {
            return false;
        };
        if matches!(status, DeferredDatabase::Loading) || !submit(generation) {
            return false;
        }
        *status = DeferredDatabase::Loading;
        true
    }

    pub(crate) fn finish_database_catalog_view(
        &mut self,
        connection: &str,
        generation: u32,
        database: &str,
        result: Result<DatabaseNode, String>,
    ) -> Option<Result<(), String>> {
        if self.navigator_value_search_session_generation != Some(generation)
            || self.database_catalog_status(connection, database) != Some(&DeferredDatabase::Loading)
        {
            return None;
        }
        let error = match result {
            Ok(node) if node.name == database => {
                if let Some(previous) = self.desktop_catalog.as_mut().and_then(|catalog| {
                    catalog.databases.iter_mut().find(|db| db.name == database)
                }) {
                    *previous = node;
                    if let Some(pending) = self.deferred_db_catalogs.as_mut() {
                        pending.remove(database);
                    }
                    return Some(Ok(()));
                }
                "The selected database is no longer in this catalog.".into()
            }
            Ok(_) => "The server returned a different database catalog.".into(),
            Err(error) => error,
        };
        Some(Err(error))
    }

    pub(crate) fn finish_database_catalog_error(&mut self, database: String, error: String) {
        if let Some(pending) = self.deferred_db_catalogs.as_mut() {
            pending.insert(database, DeferredDatabase::Failed(error));
        }
    }

    pub(crate) fn record_recent_connection(&mut self, id: &str) {
        self.recent_connection_ids.retain(|existing| existing != id);
        self.recent_connection_ids.insert(0, id.to_owned());
        if self.recent_connection_ids.len() > 8 {
            self.recent_connection_ids.truncate(8);
        }
    }

    pub(crate) fn next_connection_mutation_id(&mut self) -> u64 {
        self.connection_mutation_id = self.connection_mutation_id.wrapping_add(1);
        self.connection_mutation_id
    }

    pub(crate) fn invalidate_connection_probe(&mut self) {
        self.connection_probe_id = self.connection_probe_id.wrapping_add(1);
        self.connection_probe = ProbeState::Idle;
    }

    pub(crate) fn finish_connection_probe(
        &mut self,
        request_id: u64,
        result: Result<(), datazen_ui_api::ConnectionProbeError>,
    ) {
        if self.connection_dialog_open
            && self.connection_probe == ProbeState::Pending
            && request_id == self.connection_probe_id
        {
            self.connection_probe = ProbeState::Finished(result);
        }
    }

    pub(crate) fn finish_kv_probe(
        &mut self,
        epoch: u64,
        result: Result<(), datazen_ui_api::native_kv::KvProbeError>,
    ) {
        if self.connection_dialog_open && epoch == self.connection_dialog_epoch {
            self.kv_draft.probe = ProbeState::Finished(result);
        }
    }

    const VALUE_SEARCH_MODES: [&'static str; 5] =
        ["contains", "notContains", "exact", "prefix", "suffix"];

    pub(crate) fn value_search_mode(&self) -> &'static str {
        Self::VALUE_SEARCH_MODES[(self.value_search_mode as usize) % Self::VALUE_SEARCH_MODES.len()]
    }

    pub(crate) fn cycle_value_search_mode(&mut self) {
        self.value_search_mode =
            (self.value_search_mode + 1) % Self::VALUE_SEARCH_MODES.len() as u32;
    }

    pub(crate) fn next_value_search_generation(&mut self) -> u32 {
        self.value_search_generation += 1;
        self.value_search_generation
    }

    pub(crate) fn begin_value_search(&mut self, generation: u32, value: String) {
        self.value_search_loading = Some(generation);
        self.value_search_error = None;
        self.value_search_hits.clear();
        self.value_search_query = value;
    }

    pub(crate) fn cancel_value_search(&mut self) {
        if self.value_search_loading.is_some() {
            let _ = self.next_value_search_generation();
            self.value_search_loading = None;
            self.value_search_error = Some("the search was cancelled".into());
        }
    }

    pub(crate) fn finish_value_search(
        &mut self,
        generation: u32,
        hits: Result<Vec<datazen_ui_api::ValueSearchHit>, String>,
    ) {
        if self.value_search_loading != Some(generation)
            || generation != self.value_search_generation
        {
            return;
        }
        self.value_search_loading = None;
        match hits {
            Ok(hits) => {
                self.value_search_hits = hits;
                self.value_search_error = None;
            }
            Err(error) => {
                self.value_search_hits.clear();
                self.value_search_error = Some(error);
            }
        }
    }

    pub(crate) fn clear_connection_form_inputs(&mut self) {
        self.connection_name = TextEdit::new(String::new());
        self.connection_engine = TextEdit::new(String::new());
        self.connection_address = TextEdit::new(String::new());
        self.connection_port = TextEdit::new(String::new());
        self.connection_username = TextEdit::new(String::new());
        self.connection_password = TextEdit::new(String::new());
        self.connection_database = TextEdit::new(String::new());
    }
}

#[cfg(test)]
mod tests;
