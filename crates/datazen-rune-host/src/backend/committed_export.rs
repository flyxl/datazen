use super::{profile_review, HostSessionBackend, UnlimitedBudget};
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::export::ExportError;
use datazen_driver_api::{
    namespace::NamespaceTarget,
    resource::{
        AcquireResourceRequest, Baseline, BudgetPort, IdentityScope, ResourceHandle,
        ResourceProvider, ResourcePurpose, ResourceScope,
    },
    session::CloseDisposition,
    verified_table_read::CommittedExportIdentity,
    ConnectionConfig, ConnectionHandle, DatabaseDriver, TunnelKind,
};
use std::sync::Arc;

const UNAVAILABLE: &str = "The committed persistent export source cannot be verified.";
const CLOSE: &str =
    "The committed export resource could not be confirmed closed. No file was published.";

fn invalid(message: &str) -> ExportError {
    ExportError::Validation(message.into())
}

pub(crate) struct Attachment {
    digest: [u8; 32],
    pub(crate) identity: CommittedExportIdentity,
    pub(crate) provider: Arc<dyn ResourceProvider>,
}

impl Attachment {
    pub(crate) async fn observe(
        registry: &DriverRegistry,
        config: &ConnectionConfig,
        driver: &dyn DatabaseDriver,
        handle: &ConnectionHandle,
        direct: bool,
    ) -> Option<Arc<Self>> {
        if !direct || !is_direct(config) {
            return None;
        }
        let provider = registry
            .resource_provider(&config.database_type)
            .await
            .ok()?;
        provider.committed_snapshot_export_port()?;
        let digest = authority_digest(config)?;
        let identity = driver
            .observe_committed_export_identity(handle)
            .await
            .ok()?;
        Some(Arc::new(Self {
            digest,
            identity,
            provider,
        }))
    }

    pub(crate) fn matches(&self, config: &ConnectionConfig) -> bool {
        is_direct(config) && authority_digest(config) == Some(self.digest)
    }
}

fn is_direct(config: &ConnectionConfig) -> bool {
    matches!(config.tunnel_kind, None | Some(TunnelKind::None))
        && config.tunnel_id.is_none()
        && config.ssh_tunnel.is_none()
        && config.http_proxy_tunnel.is_none()
        && config.websocket_tunnel.is_none()
}

fn authority_digest(config: &ConnectionConfig) -> Option<[u8; 32]> {
    let mut normalized = config.clone();
    normalized.name.clear();
    normalized.color_tag = None;
    normalized.group = None;
    normalized.last_connected_at = None;
    normalized.server_version = None;
    normalized.pinned = false;
    if let Some(options) = normalized.options.as_mut() {
        options.remove("objectFilter");
        if options.is_empty() {
            normalized.options = None;
        }
    }
    profile_review::fingerprint(&normalized).ok()
}

pub(crate) struct Lease {
    pub(crate) provider: Arc<dyn ResourceProvider>,
    pub(crate) handle: ResourceHandle,
    pub(crate) identity: CommittedExportIdentity,
}

#[derive(Default)]
pub(super) struct Slot(tokio::sync::Mutex<Option<Arc<Lease>>>);

async fn close_slot(slot: &mut Option<Arc<Lease>>) -> bool {
    let closed = match slot.as_ref() {
        None => return true,
        Some(lease) => matches!(
            lease.provider.close_resource(&lease.handle).await,
            Ok(CloseDisposition::Closed)
        ),
    };
    if closed {
        *slot = None;
    }
    closed
}

impl HostSessionBackend {
    pub(crate) async fn acquire_committed_export(
        &self,
        attachment: &Attachment,
        config: ConnectionConfig,
        database: &str,
    ) -> Result<Arc<Lease>, ExportError> {
        if !attachment.matches(&config) || database.is_empty() || database.trim() != database {
            return Err(invalid(UNAVAILABLE));
        }
        let mut slot = self.committed_export.0.lock().await;
        if !close_slot(&mut slot).await {
            return Err(invalid(CLOSE));
        }
        let budget: Arc<dyn BudgetPort> = Arc::new(UnlimitedBudget);
        let request = AcquireResourceRequest {
            connection_config: config,
            target: NamespaceTarget::empty().with_database(database.to_owned()),
            scope: ResourceScope {
                purpose: ResourcePurpose::ExportJob,
                max_physical_connections: 1,
                holds_open_transaction: false,
                pin_for_streaming: true,
            },
            identity_scope: IdentityScope::default(),
            baseline: Baseline::default(),
        };
        let port = attachment
            .provider
            .committed_snapshot_export_port()
            .ok_or_else(|| invalid(UNAVAILABLE))?;
        let handle = port
            .acquire_committed_export_resource(&request, &budget)
            .await
            .map_err(|_| invalid(UNAVAILABLE))?;
        let lease = Arc::new(Lease {
            provider: attachment.provider.clone(),
            handle,
            identity: attachment.identity.clone(),
        });
        *slot = Some(lease.clone());
        Ok(lease)
    }

    pub(crate) async fn close_committed_export(
        &self,
        lease: &Arc<Lease>,
    ) -> Result<(), ExportError> {
        let mut slot = self.committed_export.0.lock().await;
        if !slot.as_ref().is_some_and(|held| Arc::ptr_eq(held, lease))
            || !close_slot(&mut slot).await
        {
            return Err(invalid(CLOSE));
        }
        Ok(())
    }

    pub(crate) fn committed_export_close_pending(&self) -> bool {
        self.committed_export
            .0
            .try_lock()
            .is_ok_and(|slot| slot.is_some())
    }

    pub(crate) async fn retry_committed_export_close(&self) {
        let mut slot = self.committed_export.0.lock().await;
        if !close_slot(&mut slot).await {
            tracing::warn!(
                "Committed export closure remains unconfirmed; original resource is retained"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authority_digest_excludes_only_approved_presentation_and_filter_fields() {
        let config = crate::store::test_support::sqlite_config("profile", Some("literal".into()));
        let mut display = config.clone();
        display.name = "renamed".into();
        display.last_connected_at = Some("timestamp".into());
        display.pinned = true;
        display.options = Some(serde_json::Map::from_iter([(
            "objectFilter".into(),
            serde_json::json!({"search":"term"}),
        )]));
        assert_eq!(authority_digest(&config), authority_digest(&display));
        display
            .options
            .as_mut()
            .unwrap()
            .insert("opaqueReader".into(), serde_json::json!("alternate"));
        assert_ne!(authority_digest(&config), authority_digest(&display));
        let mut changed = config.clone();
        changed.password = Some("fixture-only-secret".into());
        assert_ne!(authority_digest(&config), authority_digest(&changed));
        changed = config.clone();
        changed.read_only = !changed.read_only;
        assert_ne!(authority_digest(&config), authority_digest(&changed));
        changed = config.clone();
        changed.tunnel_id = Some("other-tunnel".into());
        assert!(!is_direct(&changed));
    }
}
