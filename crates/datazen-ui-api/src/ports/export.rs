use super::*;

pub trait ExportPort {
    fn supports_verified_sql_update_export(&self) -> bool {
        false
    }

    fn supports_committed_snapshot_table_export(&self, _target: &NativeStructureTarget) -> bool {
        false
    }

    fn begin_committed_native_table_export(
        &mut self,
        _request: native_batch_export::Request,
    ) -> Result<native_batch_export::Job, String> {
        Err("Committed persistent table export is unavailable.".into())
    }

    desktop_fallback! {
        Err(DESKTOP_NOT_IMPLEMENTED.into());
        fn begin_owned_binary_file_save(
            &mut self,
            _destination: std::path::PathBuf,
            _bytes: Vec<u8>,
        ) -> Result<std::sync::mpsc::Receiver<NativeBinaryFileSaveOutcome>, String>;
        fn start_export(
            &mut self,
            _table: &str,
            _format: &str,
            _range: &str,
            _path: Option<&str>,
        ) -> Result<u64, String>;
    }

    desktop_fallback! {
        false;
        fn supports_owned_binary_file_save(&self) -> bool;
        fn supports_native_grid_export(&self) -> bool;
        fn supports_settings_table_export(&self) -> bool;
    }

    fn begin_native_grid_export(
        &mut self,
        _request: native_grid_export::Request,
    ) -> Result<native_batch_export::Job, String> {
        Err("Table data export is unavailable.".into())
    }

    desktop_fallback! {
        Err("Batch export is unavailable.".into());
        fn native_batch_export_destination(
            &self,
            _spec: &native_batch_export::Spec,
        ) -> Result<native_batch_export::Destination, String>;
        fn begin_native_batch_export(
            &mut self,
            _request: native_batch_export::Request,
        ) -> Result<native_batch_export::Job, String>;
    }
}
