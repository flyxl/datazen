use super::*;

impl datazen_ui_api::ports::TunnelPort for LiveAdapter {
    fn supports_native_saved_tunnels(&self) -> bool {
        true
    }

    fn native_saved_tunnel_summaries(
        &self,
    ) -> Result<
        Vec<datazen_ui_api::types::SavedTunnelSummary>,
        datazen_ui_api::NativeTunnelStoreError,
    > {
        self.tunnels.summaries()
    }

    #[cfg(unix)]
    fn native_tunnel_inspection_rows(
        &self,
    ) -> Result<
        Vec<datazen_ui_api::NativeTunnelInspectionRow>,
        datazen_ui_api::NativeTunnelStoreError,
    > {
        if self.rename_repository.is_some() {
            self.tunnels.inspection_rows()
        } else {
            self.tunnels.summaries().map(|rows| {
                rows.into_iter()
                    .map(|summary| datazen_ui_api::NativeTunnelInspectionRow {
                        summary,
                        ticket: None,
                    })
                    .collect()
            })
        }
    }

    #[cfg(unix)]
    fn inspect_native_tunnel_references(
        &self,
        ticket: &str,
    ) -> datazen_ui_api::NativeTunnelReferenceStatus {
        self.rename_repository.as_ref().map_or(
            datazen_ui_api::NativeTunnelReferenceStatus::Unverified,
            |profiles| self.tunnels.inspect_references(ticket, profiles),
        )
    }

    #[cfg(unix)]
    fn supports_native_tunnel_probe(&self) -> bool {
        cfg!(unix)
    }

    fn supports_native_tunnel_copy(&self) -> bool {
        cfg!(unix)
    }

    #[cfg(unix)]
    fn copy_native_tunnel(
        &mut self,
        ticket: &str,
        suffix: &str,
    ) -> Result<datazen_ui_api::types::SavedTunnelSummary, datazen_ui_api::NativeTunnelStoreError>
    {
        self.tunnels.copy_saved(ticket, suffix)
    }

    fn supports_native_tunnel_delete(&self) -> bool {
        self.rename_repository.is_some()
    }

    #[cfg(unix)]
    fn review_native_tunnel_delete(
        &self,
        ticket: &str,
    ) -> Result<datazen_ui_api::NativeTunnelDeleteReview, datazen_ui_api::NativeTunnelDeleteError>
    {
        let profiles = self
            .rename_repository
            .as_ref()
            .ok_or(datazen_ui_api::NativeTunnelDeleteError::Unavailable)?;
        self.tunnels.review_delete(ticket, profiles)
    }

    #[cfg(unix)]
    fn delete_native_tunnel(
        &mut self,
        review: &datazen_ui_api::NativeTunnelDeleteReview,
    ) -> Result<(), datazen_ui_api::NativeTunnelDeleteError> {
        let profiles = self
            .rename_repository
            .as_ref()
            .ok_or(datazen_ui_api::NativeTunnelDeleteError::Unavailable)?;
        self.tunnels.delete_reviewed(review, profiles)
    }

    #[cfg(unix)]
    fn supports_native_ssh_agent_tunnels(&self) -> bool {
        true
    }

    #[cfg(unix)]
    fn supports_native_saved_ssh(&self) -> bool {
        true
    }

    fn supports_native_ssh_connection(&self, engine: &str) -> bool {
        self.drivers.ssh(engine)
    }

    #[cfg(unix)]
    fn native_saved_ssh_definition(
        &self,
        id: &str,
    ) -> Result<datazen_ui_api::NativeSshDefinition, datazen_ui_api::NativeTunnelStoreError> {
        self.tunnels.saved_ssh(id)
    }

    #[cfg(unix)]
    fn save_native_ssh_definition(
        &mut self,
        reviewed: Option<&datazen_ui_api::NativeSshDefinition>,
        edit: datazen_ui_api::NativeSshEdit,
    ) -> Result<datazen_ui_api::types::SavedTunnelSummary, datazen_ui_api::NativeTunnelStoreError>
    {
        self.tunnels.save_ssh(reviewed, edit, || {
            futures_executor::block_on(self.service.list_plain(&crate::host_connection_scope()))
                .is_ok_and(|profiles| {
                    profiles.iter().all(|profile| {
                        profile.password.is_none()
                            && profile.ssh_tunnel.is_none()
                            && profile.http_proxy_tunnel.is_none()
                            && profile.websocket_tunnel.is_none()
                    })
                })
        })
    }

    #[cfg(unix)]
    fn native_ssh_agent_definition(
        &self,
        id: &str,
    ) -> Result<datazen_ui_api::NativeSshAgentDefinition, datazen_ui_api::NativeTunnelStoreError>
    {
        self.tunnels.ssh_agent(id)
    }

    #[cfg(unix)]
    fn save_native_ssh_agent_definition(
        &mut self,
        reviewed: Option<&datazen_ui_api::NativeSshAgentDefinition>,
        fields: datazen_ui_api::NativeSshAgentFields,
    ) -> Result<(), datazen_ui_api::NativeTunnelStoreError> {
        self.tunnels.save_ssh_agent(reviewed, fields)
    }

    #[cfg(unix)]
    fn native_websocket_definition(
        &self,
        id: &str,
    ) -> Result<datazen_ui_api::NativeWebSocketDefinition, datazen_ui_api::NativeTunnelStoreError>
    {
        self.tunnels.websocket(id)
    }

    #[cfg(unix)]
    fn save_native_websocket_definition(
        &mut self,
        reviewed: Option<&datazen_ui_api::NativeWebSocketDefinition>,
        name: &str,
        relay: datazen_ui_api::WebSocketTunnelConfig,
        token: datazen_ui_api::NativeTunnelPassword,
    ) -> Result<datazen_ui_api::types::SavedTunnelSummary, datazen_ui_api::NativeTunnelStoreError>
    {
        self.tunnels
            .save_websocket(reviewed, name, relay, token, || {
                futures_executor::block_on(self.service.list_plain(&crate::host_connection_scope()))
                    .is_ok_and(|profiles| {
                        profiles.iter().all(|profile| {
                            profile.password.is_none()
                                && profile.ssh_tunnel.is_none()
                                && profile.http_proxy_tunnel.is_none()
                                && profile.websocket_tunnel.is_none()
                        })
                    })
            })
    }

    fn native_http_proxy_definition(
        &self,
        id: &str,
    ) -> Result<datazen_ui_api::NativeHttpProxyDefinition, datazen_ui_api::NativeTunnelStoreError>
    {
        self.tunnels.proxy(id)
    }

    fn save_native_http_proxy_definition(
        &mut self,
        id: Option<&str>,
        name: &str,
        proxy: datazen_ui_api::HttpProxyTunnelConfig,
        password: datazen_ui_api::NativeTunnelPassword,
    ) -> Result<datazen_ui_api::types::SavedTunnelSummary, datazen_ui_api::NativeTunnelStoreError>
    {
        self.tunnels.save_proxy(id, name, proxy, password, || {
            // Only create a master key for a fresh, readable catalog.
            futures_executor::block_on(self.service.list_plain(&crate::host_connection_scope()))
                .is_ok_and(|profiles| {
                    profiles.iter().all(|profile| {
                        profile.password.is_none()
                            && profile.ssh_tunnel.is_none()
                            && profile.http_proxy_tunnel.is_none()
                            && profile.websocket_tunnel.is_none()
                    })
                })
        })
    }
}
