use super::*;

pub trait ApplicationPort {
    fn discard_native_app_archive_key_backup(&mut self) {}

    desktop_fallback! {
        false;
        fn supports_native_app_archive(&self) -> bool;
        fn supports_rune_web_tool_tabs(&self) -> bool;
        fn open_rune_web_tool_tab(&mut self, _operation: native_transfer::MigrationOperation) -> bool;
        fn supports_native_log_directory(&self) -> bool;
        fn supports_native_combined_retention(&self) -> bool;
    }

    fn begin_native_app_archive(
        &mut self,
        _request: native_app_archive::Request,
    ) -> Result<(), native_app_archive::Failure> {
        Err(native_app_archive::Failure::Unavailable)
    }

    desktop_fallback! {
        None;
        fn poll_native_app_archive(
            &mut self,
        ) -> Option<Result<native_app_archive::Outcome, native_app_archive::Failure>>;
        fn take_native_app_archive_restore(
            &mut self,
        ) -> Option<Result<(), native_app_archive::Failure>>;
        fn native_app_version(&self) -> Option<String>;
        fn rune_web_tool_target(&self) -> Option<native_transfer::MigrationOperation>;
        fn read_native_log_path(&self) -> Option<Result<NativeLogPath, ()>>;
        fn native_log_level(&self) -> Option<types::LogLevel>;
        fn read_native_startup_diagnostics(&self) -> Option<NativeStartupDiagnosticsStatus>;
        fn poll_native_combined_retention(&mut self) -> Option<native_combined_retention::Delivery>;
    }

    fn read_native_logging_level(&self) -> Option<Result<types::LogLevel, ()>> {
        self.native_log_level().map(Ok)
    }

    desktop_fallback! {
        Err(DESKTOP_NOT_IMPLEMENTED.into());
        fn set_native_log_path(&mut self, _path: &str) -> Result<(), String>;
        fn open_native_log_directory(&self) -> Result<(), String>;
        fn set_native_log_level(&mut self, _level: types::LogLevel) -> Result<(), String>;
        fn native_context_directory(&self) -> Result<String, String>;
        fn open_native_context_directory(&self) -> Result<(), String>;
    }

    fn set_native_startup_diagnostics(
        &mut self,
        _token: &str,
        _enabled: bool,
    ) -> NativeStartupDiagnosticsWrite {
        NativeStartupDiagnosticsWrite::Unavailable
    }

    fn invalidate_native_startup_diagnostics(&mut self) {}

    fn begin_native_combined_retention(
        &mut self,
        _owner: native_combined_retention::Owner,
        _request: native_combined_retention::Request,
    ) -> Result<(), native_combined_retention::Error> {
        Err(native_combined_retention::Error::Unsupported)
    }
}
