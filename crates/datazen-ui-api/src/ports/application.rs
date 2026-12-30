use super::*;

pub trait ApplicationPort {
    fn discard_native_app_archive_key_backup(&mut self) {}

    desktop_fallback! {
        false;
        fn supports_native_app_archive(&self) -> bool;
        /// Whether the browser host can open an isolated Rune WebAssembly tab for
        /// the three migration tools. This is separate from native transfer IO:
        /// a browser page can provide the Rune surface without claiming desktop
        /// file or database access.
        fn supports_rune_web_tool_tabs(&self) -> bool;
        /// Open a same-origin Rune WebAssembly route for one migration tool from
        /// the current user gesture. `false` means the browser blocked the tab.
        fn open_rune_web_tool_tab(&mut self, _operation: native_transfer::MigrationOperation) -> bool;
        /// Whether the desktop can reveal its configured file log directory.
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
        /// Release version of the installed application, if this host provides one.
        /// Headless/demo and web adapters need not report a desktop app version.
        fn native_app_version(&self) -> Option<String>;
        /// The migration target represented by an isolated Rune Web tab. Parent
        /// Web pages return `None`; a deep-linked child page returns its validated
        /// target without leaking its selection through shared browser storage.
        fn rune_web_tool_target(&self) -> Option<native_transfer::MigrationOperation>;
        /// Native startup file logging's persisted custom path and resolved default.
        /// An empty configured path means the host's private default log directory.
        fn read_native_log_path(&self) -> Option<Result<NativeLogPath, ()>>;
        fn native_log_level(&self) -> Option<types::LogLevel>;
        /// Verify the saved startup-file preference and replace any outstanding
        /// action token. None means this adapter does not provide the feature.
        /// This read must not save consent or touch the diagnostic output.
        fn read_native_startup_diagnostics(&self) -> Option<NativeStartupDiagnosticsStatus>;
        fn poll_native_combined_retention(&mut self) -> Option<native_combined_retention::Delivery>;
    }

    /// The host's persisted UI settings (N8). The default answers the fixed
    /// error, and the UI falls back to the memory port's settings — the
    /// demo path.
    /// Native console diagnosis level planned for the next launch. None
    /// means that this host has no logging consumer, not that it uses Info.
    /// Native-only Logging route state; None means no native route provider.
    /// An unreadable saved document must not expose an editable fallback.
    fn read_native_logging_level(&self) -> Option<Result<types::LogLevel, ()>> {
        self.native_log_level().map(Ok)
    }

    desktop_fallback! {
        Err(DESKTOP_NOT_IMPLEMENTED.into());
        /// Persist a custom directory for the next launch. Empty selects the default.
        fn set_native_log_path(&mut self, _path: &str) -> Result<(), String>;
        fn open_native_log_directory(&self) -> Result<(), String>;
        /// Persist a native console diagnosis level without changing this launch.
        fn set_native_log_level(&mut self, _level: types::LogLevel) -> Result<(), String>;
        /// The effective AI context directory used by `contextCommands.getDir`.
        /// This is a display placeholder; the persisted preference is the typed
        /// `Setting::ContextDir` value.
        fn native_context_directory(&self) -> Result<String, String>;
        /// Open the effective AI context directory in the host file manager.
        fn open_native_context_directory(&self) -> Result<(), String>;
    }

    /// Apply one explicit change using the current route's one-use revision
    /// token. Changing consent does not create, remove, or open log files.
    fn set_native_startup_diagnostics(
        &mut self,
        _token: &str,
        _enabled: bool,
    ) -> NativeStartupDiagnosticsWrite {
        NativeStartupDiagnosticsWrite::Unavailable
    }

    /// Revoke any outstanding action token when the UI leaves the route.
    fn invalidate_native_startup_diagnostics(&mut self) {}

    fn begin_native_combined_retention(
        &mut self,
        _owner: native_combined_retention::Owner,
        _request: native_combined_retention::Request,
    ) -> Result<(), native_combined_retention::Error> {
        Err(native_combined_retention::Error::Unsupported)
    }
}
