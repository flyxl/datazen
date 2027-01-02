use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConnectionDriverCatalogStatus {
    Ready,
    Loading,
    Failed,
}

pub trait ConnectionPort {
    desktop_fallback! {
        None;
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
        fn native_connection_folders(
            &self,
        ) -> Option<&dyn native_connection_folders::NativeConnectionFolders>;
        fn default_connection_port(&self, _engine: &str) -> Option<u16>;
    }

    desktop_fallback! {
        false;
        fn supports_native_connection_export(&self) -> bool;
        fn supports_native_connection_import(&self) -> bool;
        fn supports_native_saved_delete(&self) -> bool;
        fn supports_native_saved_object_filter(&self) -> bool;
        fn begin_connection_list(&mut self) -> bool;
        fn supports_connection_edit(&self) -> bool;
        fn supports_connection_rename(&self) -> bool;
        fn connection_uses_file_path(&self, _engine: &str) -> bool;
    }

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
        fn parse_connections_import(
            &mut self,
            _path: &str,
            _password: &str,
        ) -> Result<ImportPreview, String>;
        fn confirm_import(&mut self, _handle: u64) -> Result<u32, String>;
    }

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

    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String>;

    fn begin_database_catalog_view(
        &mut self,
        _connection: &str,
        _generation: u32,
        _database: &str,
    ) -> bool {
        false
    }

    fn release_workspace_session(&mut self) {}

    desktop_fallback! {
        Err(ConnectionProbeError::Unavailable);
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

    fn set_connection_driver_catalog_scope(&mut self, _epoch: Option<u64>) {}

    fn connection_driver_catalog_status(&self) -> ConnectionDriverCatalogStatus {
        ConnectionDriverCatalogStatus::Ready
    }

    fn available_engines(&self) -> Vec<String> {
        Vec::new()
    }
}
