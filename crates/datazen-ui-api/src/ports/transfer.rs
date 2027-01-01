use super::*;

pub trait TransferPort {
    desktop_fallback! {
        None;
        /// The live native host exposes its restricted data-only transfer tool.
        /// A new read-only Data Sync runtime gets its own reply channel and lease.
        /// No existing adapter is implicitly shareable across two runtimes.
        fn open_native_sync_window_port(&self) -> Option<Box<dyn DesktopAdapter>>;
        /// A new read-only Schema Diff runtime owns its own answers and lease.
        fn open_native_schema_window_port(&self) -> Option<Box<dyn DesktopAdapter>>;
        /// A Transfer window owns its reviewed request and its worker replies.
        fn open_native_transfer_window_port(&self) -> Option<Box<dyn DesktopAdapter>>;
    }

    desktop_fallback! {
        false;
        fn migration_limitations_dismissed(&self, _tool: native_transfer::MigrationOperation) -> bool;
        fn supports_native_schema_deploy(&self) -> bool;
        fn supports_native_transfer(&self) -> bool;
        fn supports_native_database_transfer(&self) -> bool;
        fn cancel_native_database_transfer(&mut self) -> bool;
        fn supports_native_transfer_sql_file(&self) -> bool;
        fn cancel_native_transfer_sql_file(&mut self) -> bool;
        fn supports_native_data_sync(&self) -> bool;
        fn begin_native_data_sync_explain(
            &mut self,
            _epoch: u64,
            _summary: native_data_sync_explain::Summary,
        ) -> bool;
        fn supports_native_migration_profiles(&self, _kind: native_migration_profiles::Kind) -> bool;
        /// The host supports operation-scoped reads of persisted migration run history.
        fn supports_native_migration_history(&self) -> bool;
    }

    fn dismiss_migration_limitations(&mut self, _tool: native_transfer::MigrationOperation) {}

    /// Remember the exact SQLite request shown by the Transfer confirmation.
    fn retain_native_transfer_confirmation(
        &mut self,
        _request: &native_transfer::NativeTransferRequest,
    ) -> bool {
        true
    }

    /// Dismiss an unsubmitted Transfer confirmation.
    fn discard_native_transfer_confirmation(&mut self) {}

    fn discard_native_schema_plan(&mut self) {}

    fn native_transfer_sql_dialects(&self) -> Vec<String> {
        Vec::new()
    }

    fn register_native_transfer_sql_file(
        &mut self,
        _path: std::path::PathBuf,
    ) -> Result<native_transfer::NativeSqlFileDestination, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn discard_native_transfer_sql_file_review(&mut self) {}

    fn native_migration_engines(&self) -> native_transfer::MigrationEngines {
        Default::default()
    }

    fn supports_native_data_sync_pair(&self, source: &str, target: &str) -> bool {
        source == target && self.native_migration_engines().supports(source, false)
    }

    fn cancel_native_data_sync(&mut self) {}

    fn cancel_native_data_sync_explain(&mut self) {}
}

#[cfg(test)]
mod tests;
