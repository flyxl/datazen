use super::*;

/// Presentation state of the connection form's actual linked engine catalog.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConnectionDriverCatalogStatus {
    Ready,
    Loading,
    Failed,
}

pub trait ConnectionPort {
    desktop_fallback! {
        None;
        /// Advisory persisted Native references only. None means unsupported, not empty.
        /// No ticket or capability for writing a connection is returned.
        fn native_connection_reference_preview(
            &self,
            _connection_id: &str,
        ) -> Option<native_reference_preview::Preview>;
        fn poll_native_connection_export(&mut self) -> Option<native_connection_export::Delivery>;
        fn detect_native_connection_import_path(&self, _client: &str) -> Option<(String, bool)>;
        fn poll_native_connection_import(&mut self) -> Option<native_connection_import::Delivery>;
        fn native_navigator_objects_attachment(&self) -> Option<native_navigator_objects::Attachment>;
        fn native_connected_saved_delete_owner(&self) -> Option<native_sql_close::Owner>;
        fn poll_native_saved_delete(&mut self) -> Option<native_saved_delete::Delivery>;
        fn native_saved_object_filter_attachment(
            &self,
        ) -> Option<native_saved_object_filter::Attachment>;
        fn poll_native_saved_object_filter(&mut self) -> Option<native_saved_object_filter::Delivery>;
        /// Only stock hosts with a targeted, conflict-checked profile store expose folder editing.
        fn native_connection_folders(
            &self,
        ) -> Option<&dyn native_connection_folders::NativeConnectionFolders>;
        /// Engine default from the host's actual linked driver.
        fn default_connection_port(&self, _engine: &str) -> Option<u16>;
    }

    desktop_fallback! {
        false;
        fn supports_native_connection_export(&self) -> bool;
        fn supports_native_connection_import(&self) -> bool;
        fn supports_native_saved_delete(&self) -> bool;
        fn supports_native_saved_object_filter(&self) -> bool;
        /// Hosts requiring async I/O deliver the inventory through `poll_jobs`.
        fn begin_connection_list(&mut self) -> bool;
        fn supports_connection_edit(&self) -> bool;
        fn supports_connection_rename(&self) -> bool;
        /// Whether the linked driver expects a physical file path instead of a network address.
        fn connection_uses_file_path(&self, _engine: &str) -> bool;
    }

    /// Explicit user refresh or post-write reconciliation must observe a
    /// sufficiently new inventory even if an earlier async read is pending.
    /// Synchronous hosts retain their existing loading behavior.
    fn refresh_connection_list(&mut self) -> bool {
        self.begin_connection_list()
    }

    fn begin_native_connection_export(
        &mut self,
        _request: native_connection_export::Request,
    ) -> Result<(), native_connection_export::Failure> {
        Err(native_connection_export::Failure::Unavailable)
    }

    fn begin_native_connection_import(
        &mut self,
        _request: native_connection_import::Request,
    ) -> Result<(), native_connection_import::Failure> {
        Err(native_connection_import::Failure::Unavailable)
    }

    desktop_fallback! {
        Err(DESKTOP_NOT_IMPLEMENTED.into());
        fn begin_native_navigator_objects(
            &mut self,
            _request: native_navigator_objects::Request,
        ) -> Result<native_navigator_objects::Pending, String>;
        fn save_kv_connection(
            &mut self,
            _draft: &ConnectionDraft,
            _options: &native_kv::KvConnectionOptions,
        ) -> Result<(), String>;
        /// Load editable fields without returning the saved password.
        fn begin_saved_connection_edit(
            &mut self,
            _id: &str,
        ) -> Result<(ConnectionDraft, SavedConnectionOptions, String), String>;
        fn save_saved_connection_edit(
            &mut self,
            _id: &str,
            _token: &str,
            _draft: &ConnectionDraft,
            _options: &SavedConnectionOptions,
        ) -> Result<(), String>;
        fn begin_saved_connection_rename(&mut self, _id: &str) -> Result<(String, String), String>;
        fn rename_saved_connection(
            &mut self,
            _id: &str,
            _token: &str,
            _name: &str,
        ) -> Result<(), String>;
        fn save_connection(&mut self, _draft: &ConnectionDraft) -> Result<(), String>;
        fn save_connection_with_tunnel_preset(
            &mut self,
            _draft: &ConnectionDraft,
            _preset: &str,
        ) -> Result<(), String>;
        fn save_connection_with_inline_tunnel(
            &mut self,
            _draft: &ConnectionDraft,
            _edited: Option<(&str, &str, &SavedConnectionOptions)>,
            _tunnel: NativeInlineTunnel,
        ) -> Result<(), String>;
        /// Read and parse a connection import file (T7): the preview before
        /// anything is saved. The path names the file; the host is the side with
        /// filesystem rights. The password serves the encrypted formats
        /// (TablePlus/DataZen exports); the plain ones ignore it.
        fn parse_connections_import(
            &mut self,
            _path: &str,
            _password: &str,
        ) -> Result<ImportPreview, String>;
        /// Save the parsed import's connections into the host's store (T7):
        /// names already in the store are skipped, and the answer counts what
        /// actually landed. The handle is the preview's.
        fn confirm_import(&mut self, _handle: u64) -> Result<u32, String>;
    }

    /// Completion is scoped to the caller's unique request ID. Pending requests
    /// report their authoritative result through `poll_jobs`; the default
    /// keeps existing synchronous host implementations intact.
    fn start_connection_save(
        &mut self,
        _request_id: u64,
        draft: &ConnectionDraft,
    ) -> ConnectionMutationStart<()> {
        ConnectionMutationStart::Complete(self.save_connection(draft))
    }

    fn start_connection_rename(
        &mut self,
        _request_id: u64,
        id: &str,
    ) -> ConnectionMutationStart<(String, String)> {
        ConnectionMutationStart::Complete(self.begin_saved_connection_rename(id))
    }

    fn submit_connection_rename(
        &mut self,
        _request_id: u64,
        id: &str,
        token: &str,
        name: &str,
    ) -> ConnectionMutationStart<()> {
        ConnectionMutationStart::Complete(self.rename_saved_connection(id, token, name))
    }

    fn begin_native_saved_delete(
        &mut self,
        _request: native_saved_delete::Request,
    ) -> Result<(), native_saved_delete::Outcome> {
        Err(native_saved_delete::Outcome::Unavailable)
    }

    fn cancel_native_saved_delete(&mut self, _owner: native_saved_delete::Owner) {}

    fn begin_native_saved_object_filter(
        &mut self,
        _request: native_saved_object_filter::Request,
    ) -> Result<(), native_saved_object_filter::Outcome> {
        Err(native_saved_object_filter::Outcome::Unavailable)
    }

    /// The connection list from the desktop use case.
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String>;

    /// Fetch one known but not yet loaded database in the current session. The UI owns retries.
    fn begin_database_catalog_view(
        &mut self,
        _connection: &str,
        _generation: u32,
        _database: &str,
    ) -> bool {
        false
    }

    /// Release the current workspace attachment when the shared UI disconnects.
    fn release_workspace_session(&mut self) {}

    desktop_fallback! {
        Err(ConnectionProbeError::Unavailable);
        /// Save the connection form's draft (E5): the live host maps it onto
        /// its `ConnectionConfig` and persists it through the connection use
        /// case — the password lands sealed (T10). The default answers the
        /// fixed error; the UI falls back to the memory port.
        /// Test an unsaved TCP draft without replacing the active connection.
        fn begin_connection_probe(
            &mut self,
            _request_id: u64,
            _draft: &ConnectionDraft,
        ) -> Result<(), ConnectionProbeError>;
        fn begin_saved_connection_probe(
            &mut self,
            _request_id: u64,
            _id: &str,
            _token: &str,
            _draft: &ConnectionDraft,
            _options: &SavedConnectionOptions,
        ) -> Result<(), ConnectionProbeError>;
        fn begin_inline_connection_probe(
            &mut self,
            _request_id: u64,
            _draft: &ConnectionDraft,
            _edited: Option<(&str, &str, &SavedConnectionOptions)>,
            _tunnel: NativeInlineTunnel,
        ) -> Result<(), ConnectionProbeError>;
        fn begin_tunneled_connection_probe(
            &mut self,
            _request_id: u64,
            _draft: &ConnectionDraft,
            _preset: &str,
        ) -> Result<(), ConnectionProbeError>;
    }

    /// Probe a key-value draft without saving or changing the live connection.
    fn begin_kv_probe(
        &mut self,
        _epoch: u64,
        _draft: &ConnectionDraft,
        _options: &native_kv::KvConnectionOptions,
    ) -> Result<(), native_kv::KvProbeError> {
        Err(native_kv::KvProbeError::Unavailable)
    }

    fn cancel_saved_connection_edit(&mut self, _id: &str, _token: &str) {}

    fn cancel_saved_connection_rename(&mut self, _id: &str, _token: &str) {}

    /// Scope an asynchronous creation-only capability catalog to this modal.
    /// Native already has the linked registry and needs no remote fetch.
    fn set_connection_driver_catalog_scope(&mut self, _epoch: Option<u64>) {}

    fn connection_driver_catalog_status(&self) -> ConnectionDriverCatalogStatus {
        ConnectionDriverCatalogStatus::Ready
    }

    /// The engines the host's registry admitted (E4/E5) — the connection
    /// form's whitelist; "linked means offered". Empty may mean loading,
    /// unauthorized or unsupported; only explicit demo mode permits fallback.
    fn available_engines(&self) -> Vec<String> {
        Vec::new()
    }
}
