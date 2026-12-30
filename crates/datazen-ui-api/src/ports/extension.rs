use super::*;

pub trait ExtensionPort {
    desktop_fallback! {
        false;
        fn supports_wapp_zip_review(&self) -> bool;
        fn begin_wapp_zip_review(&mut self, _epoch: u64, _picked: std::path::PathBuf) -> bool;
        /// A read-only installed extension list; no row actions are implied.
        fn wapp_listing_is_read_only(&self) -> bool;
        /// Whether install, enable/disable and uninstall are available.
        fn supports_wapp_management(&self) -> bool;
        /// Whether installed Workspace App pages can be opened in the workspace.
        fn supports_wapp_pages(&self) -> bool;
        /// Whether this host can validate and read an enabled Wapp theme's
        /// `tokens.css` for the Native Rune palette adapter.
        fn supports_native_theme_packs(&self) -> bool;
        /// Start a bounded local read off the UI thread. False means unavailable.
        fn begin_wapp_list(&mut self, _generation: u32) -> bool;
        /// Start one confirmed Workspace App lifecycle action off the UI thread.
        fn begin_wapp_action(&mut self, _generation: u64, _action: NativeWappAction) -> bool;
    }

    desktop_fallback! {
        None;
        fn poll_wapp_zip_review(&mut self) -> Option<WappReviewDelivery>;
        fn poll_wapp_list(&mut self) -> Option<WappListDelivery>;
        fn poll_wapp_action(&mut self) -> Option<NativeWappActionDelivery>;
    }

    /// Discard a reviewed package receipt when the dialog backs out or closes.
    fn discard_wapp_review(&mut self, _pick_token: &str) {}

    /// Cancel a pending package review. A worker may finish in the background,
    /// but its result must be discarded for this dialog epoch.
    fn cancel_wapp_review(&mut self, _epoch: u64) {}

    /// Whether this adapter can provide the installed registry at all.
    fn supports_wapp_list(&self) -> bool {
        self.wapp_listing_is_read_only()
    }

    /// Read one enabled, manifest-declared theme contribution. The host must
    /// resolve `pack_id` against the installed registry and keep the package
    /// file inside its Wapp directory.
    fn read_native_theme_pack(&self, _pack_id: &str) -> Result<NativeThemePack, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    /// The unified unbound driver-command entry (the frontend's
    /// `execute_driver_command(driverType, …)` IPC): runs a driver command
    /// that needs no connection session (ADB helpers over `sqlite`, and any
    /// future driver command the commands layer routes the same way). The
    /// default answers the fixed error; adapters with a live driver registry
    /// dispatch by (driver_type, command) and answer the command's JSON
    /// payload. Commands that declare a saveDialog return
    /// `{ fileName, dataBase64 }` here — the host thin shell pops the native
    /// dialog, writes the bytes and replaces the payload with
    /// `{ savedPath }` (null when cancelled) before the caller sees it.
    fn execute_driver_command(
        &mut self,
        _driver_type: &str,
        _command: &str,
        _input: &serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.to_string())
    }
}
