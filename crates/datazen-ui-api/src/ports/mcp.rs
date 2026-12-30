use super::*;

pub trait McpPort {
    desktop_fallback! {
        false;
        /// Read saved definitions only; no process or network client is started.
        fn supports_native_mcp_stdio_edit(&self) -> bool;
        /// Apply only to the displayed permission, without launching any process.
        fn change_native_mcp_launch_permission(
            &mut self,
            _expected: NativeMcpLaunchPermission,
            _enable: bool,
        ) -> bool;
        /// The host binary accepts --mcp-server for its public capability resource.
        fn supports_native_mcp_stdio(&self) -> bool;
        /// Whether the Native host can manage its loopback Streamable HTTP server.
        fn supports_native_mcp_server_settings(&self) -> bool;
    }

    desktop_fallback! {
        Err(NativeMcpClientInventoryError::UnsupportedHost);
        fn review_native_mcp_stdio(
            &self,
            _id: &str,
        ) -> Result<NativeMcpStdioReview, NativeMcpClientInventoryError>;
        fn edit_native_mcp_stdio(
            &mut self,
            _edit: NativeMcpStdioEdit,
        ) -> Result<(), NativeMcpClientInventoryError>;
        fn read_native_mcp_client_inventory(
            &self,
        ) -> Result<NativeMcpClientInventory, NativeMcpClientInventoryError>;
        /// Read the full local stdio configuration for the settings editor.
        fn read_native_mcp_client_configs(
            &self,
        ) -> Result<Vec<McpServerConfig>, NativeMcpClientInventoryError>;
        /// Persist the React settings shape atomically, preserving unrelated settings.
        fn save_native_mcp_client_configs(
            &mut self,
            _configs: Vec<McpServerConfig>,
        ) -> Result<(), NativeMcpClientInventoryError>;
    }

    fn native_mcp_launch_permission(&self) -> NativeMcpLaunchPermission {
        NativeMcpLaunchPermission::Unavailable
    }

    desktop_fallback! {
        Err(DESKTOP_NOT_IMPLEMENTED.into());
        fn read_native_mcp_server_settings(&self) -> Result<NativeMcpServerSnapshot, String>;
        fn regenerate_native_mcp_server_token(&mut self) -> Result<NativeMcpServerSnapshot, String>;
    }

    fn write_native_mcp_server_settings(
        &mut self,
        settings: NativeMcpServerSettings,
    ) -> Result<NativeMcpServerSnapshot, String> {
        let _ = settings;
        Err(DESKTOP_NOT_IMPLEMENTED.to_owned())
    }

    fn set_native_mcp_server_http_enabled(
        &mut self,
        enabled: bool,
        port: u16,
    ) -> Result<NativeMcpServerSnapshot, String> {
        let _ = (enabled, port);
        Err(DESKTOP_NOT_IMPLEMENTED.to_owned())
    }
}
