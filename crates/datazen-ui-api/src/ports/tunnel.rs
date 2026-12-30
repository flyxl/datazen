use super::*;

pub trait TunnelPort {
    desktop_fallback! {
        false;
        fn supports_native_saved_tunnels(&self) -> bool;
        fn supports_native_tunnel_copy(&self) -> bool;
        fn supports_native_tunnel_delete(&self) -> bool;
        fn supports_native_tunnel_probe(&self) -> bool;
        fn supports_native_ssh_agent_tunnels(&self) -> bool;
        fn supports_native_saved_ssh(&self) -> bool;
        fn supports_native_ssh_connection(&self, _engine: &str) -> bool;
    }

    desktop_fallback! {
        Err(NativeTunnelStoreError::Unavailable);
        fn native_saved_tunnel_summaries(
            &self,
        ) -> Result<Vec<types::SavedTunnelSummary>, NativeTunnelStoreError>;
        fn copy_native_tunnel(
            &mut self,
            _ticket: &str,
            _suffix: &str,
        ) -> Result<types::SavedTunnelSummary, NativeTunnelStoreError>;
        fn native_saved_ssh_definition(
            &self,
            _id: &str,
        ) -> Result<NativeSshDefinition, NativeTunnelStoreError>;
        fn save_native_ssh_definition(
            &mut self,
            _reviewed: Option<&NativeSshDefinition>,
            _edit: NativeSshEdit,
        ) -> Result<types::SavedTunnelSummary, NativeTunnelStoreError>;
        fn native_ssh_agent_definition(
            &self,
            _id: &str,
        ) -> Result<NativeSshAgentDefinition, NativeTunnelStoreError>;
        fn save_native_ssh_agent_definition(
            &mut self,
            _reviewed: Option<&NativeSshAgentDefinition>,
            _fields: NativeSshAgentFields,
        ) -> Result<(), NativeTunnelStoreError>;
        fn native_websocket_definition(
            &self,
            _id: &str,
        ) -> Result<NativeWebSocketDefinition, NativeTunnelStoreError>;
        fn save_native_websocket_definition(
            &mut self,
            _reviewed: Option<&NativeWebSocketDefinition>,
            _name: &str,
            _relay: WebSocketTunnelConfig,
            _token: NativeTunnelPassword,
        ) -> Result<types::SavedTunnelSummary, NativeTunnelStoreError>;
        fn native_http_proxy_definition(
            &self,
            _id: &str,
        ) -> Result<NativeHttpProxyDefinition, NativeTunnelStoreError>;
        fn save_native_http_proxy_definition(
            &mut self,
            _id: Option<&str>,
            _name: &str,
            _proxy: HttpProxyTunnelConfig,
            _password: NativeTunnelPassword,
        ) -> Result<types::SavedTunnelSummary, NativeTunnelStoreError>;
    }

    fn native_tunnel_inspection_rows(
        &self,
    ) -> Result<Vec<NativeTunnelInspectionRow>, NativeTunnelStoreError> {
        self.native_saved_tunnel_summaries().map(|rows| {
            rows.into_iter()
                .map(|summary| NativeTunnelInspectionRow {
                    summary,
                    ticket: None,
                })
                .collect()
        })
    }

    fn inspect_native_tunnel_references(&self, _ticket: &str) -> NativeTunnelReferenceStatus {
        NativeTunnelReferenceStatus::Unverified
    }

    desktop_fallback! {
        Err(NativeTunnelDeleteError::Unavailable);
        fn review_native_tunnel_delete(
            &self,
            _ticket: &str,
        ) -> Result<NativeTunnelDeleteReview, NativeTunnelDeleteError>;
        fn delete_native_tunnel(
            &mut self,
            _review: &NativeTunnelDeleteReview,
        ) -> Result<(), NativeTunnelDeleteError>;
    }
}
