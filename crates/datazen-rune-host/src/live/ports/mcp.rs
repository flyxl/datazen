use super::*;

impl datazen_ui_api::ports::McpPort for LiveAdapter {
    #[cfg(unix)]
    fn supports_native_mcp_stdio_edit(&self) -> bool {
        true
    }

    #[cfg(unix)]
    fn review_native_mcp_stdio(
        &self,
        id: &str,
    ) -> Result<datazen_ui_api::NativeMcpStdioReview, datazen_ui_api::NativeMcpClientInventoryError>
    {
        crate::settings::mcp_stdio_edit::review(&self.data_dir, id)
    }

    #[cfg(unix)]
    fn edit_native_mcp_stdio(
        &mut self,
        edit: datazen_ui_api::NativeMcpStdioEdit,
    ) -> Result<(), datazen_ui_api::NativeMcpClientInventoryError> {
        crate::settings::mcp_stdio_edit::apply(&self.data_dir, edit)
    }

    fn read_native_mcp_client_inventory(
        &self,
    ) -> Result<
        datazen_ui_api::NativeMcpClientInventory,
        datazen_ui_api::NativeMcpClientInventoryError,
    > {
        crate::settings::read_mcp_client_inventory(&self.data_dir)
    }

    fn read_native_mcp_client_configs(
        &self,
    ) -> Result<Vec<datazen_ui_api::McpServerConfig>, datazen_ui_api::NativeMcpClientInventoryError>
    {
        crate::settings::read_native_mcp_client_configs(&self.data_dir)
    }

    fn save_native_mcp_client_configs(
        &mut self,
        configs: Vec<datazen_ui_api::McpServerConfig>,
    ) -> Result<(), datazen_ui_api::NativeMcpClientInventoryError> {
        crate::settings::save_native_mcp_client_configs(&self.data_dir, configs)
    }

    #[cfg(target_os = "linux")]
    fn native_mcp_launch_permission(&self) -> datazen_ui_api::NativeMcpLaunchPermission {
        if crate::default_connections_path().parent() != Some(self.data_dir.as_path()) {
            return datazen_ui_api::NativeMcpLaunchPermission::Unavailable;
        }
        crate::native_mcp_consent::status()
    }

    #[cfg(target_os = "linux")]
    fn change_native_mcp_launch_permission(
        &mut self,
        expected: datazen_ui_api::NativeMcpLaunchPermission,
        enable: bool,
    ) -> bool {
        use datazen_ui_api::NativeMcpLaunchPermission as P;
        matches!(
            (expected, enable),
            (P::Disabled, true) | (P::Enabled, false)
        ) && crate::default_connections_path().parent() == Some(self.data_dir.as_path())
            && crate::native_mcp_consent::configure_change(enable).is_ok()
    }

    fn supports_native_mcp_stdio(&self) -> bool {
        cfg!(target_os = "linux")
    }

    fn supports_native_mcp_server_settings(&self) -> bool {
        cfg!(target_os = "macos")
    }

    fn read_native_mcp_server_settings(
        &self,
    ) -> Result<datazen_ui_api::NativeMcpServerSnapshot, String> {
        native_mcp_admin::read(self)
    }

    fn write_native_mcp_server_settings(
        &mut self,
        settings: datazen_ui_api::NativeMcpServerSettings,
    ) -> Result<datazen_ui_api::NativeMcpServerSnapshot, String> {
        native_mcp_admin::write(self, settings)
    }

    fn set_native_mcp_server_http_enabled(
        &mut self,
        enabled: bool,
        port: u16,
    ) -> Result<datazen_ui_api::NativeMcpServerSnapshot, String> {
        native_mcp_admin::set_enabled(self, enabled, port)
    }

    fn regenerate_native_mcp_server_token(
        &mut self,
    ) -> Result<datazen_ui_api::NativeMcpServerSnapshot, String> {
        native_mcp_admin::regenerate_token(self)
    }
}
