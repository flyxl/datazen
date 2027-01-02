//! A resource provider only for buffered, read-only HTTP drivers.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use datazen_driver_api::capabilities::CapabilityRegistry;
use datazen_driver_api::namespace::{NamespaceShape, NamespaceTarget};
use datazen_driver_api::resource::{
    AcquireResourceRequest, BudgetPort, ConnectionCostPolicy, DescribeResourceRequest,
    ResourceDescriptor, ResourceError, ResourceHandle, ReusePolicy,
};
use datazen_driver_api::session::CloseDisposition;
use datazen_driver_api::DatabaseDriver;

pub use self::capabilities::capability_registry;
use self::capabilities::connection_cost;
use self::registry::{LiveResource, ResourceRegistry};
use datazen_driver_api::async_trait;
use datazen_driver_api::ConnectionHandle;

pub use self::capabilities::{capability_set, namespace_shape};
pub use self::observation::EndpointLiveness;
pub use self::payload::decode_command_result;

/// Only drivers whose actual commands are buffered read-only and whose connect creates
/// one independently identified client implement this contract.
#[async_trait]
pub trait BufferedReadOnlyHttpDriver: DatabaseDriver {
    const PROVIDER_ID: &'static str;
    const DRIVER_VERSION: &'static str;
    const CAPABILITY_REVISION: u64;
    const REST_API: &'static str;
    const NO_TRANSACTIONS: &'static str;
    const PIN_REFUSAL: &'static str;

    fn capability_evidence() -> Vec<(&'static str, String)>;
    fn unsupported_result_shape(shape: &str) -> String;
    async fn read_only_http_liveness(&self, handle: &ConnectionHandle) -> EndpointLiveness;
}

static PROVIDER_EPOCH: AtomicU64 = AtomicU64::new(1);

fn next_runtime_epoch() -> u64 {
    PROVIDER_EPOCH.fetch_add(1, Ordering::Relaxed)
}

pub struct BufferedReadOnlyHttpProvider<D> {
    driver: Arc<D>,
    capabilities: CapabilityRegistry,
    namespace_shape: NamespaceShape,
    runtime_epoch: u64,
    resources: Mutex<ResourceRegistry>,
}

impl<D: BufferedReadOnlyHttpDriver> BufferedReadOnlyHttpProvider<D> {
    pub fn new(driver: Arc<D>) -> Self {
        Self {
            driver,
            capabilities: capability_registry::<D>(),
            namespace_shape: namespace_shape(),
            runtime_epoch: next_runtime_epoch(),
            resources: Mutex::new(ResourceRegistry::default()),
        }
    }

    pub fn driver(&self) -> &Arc<D> {
        &self.driver
    }

    pub fn runtime_epoch(&self) -> u64 {
        self.runtime_epoch
    }

    fn lock(&self) -> MutexGuard<'_, ResourceRegistry> {
        self.resources
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn resource_of(
        &self,
        handle: &ResourceHandle,
        operation: &str,
    ) -> Result<LiveResource, ResourceError> {
        handle.check(D::PROVIDER_ID, self.runtime_epoch)?;
        let registry = self.lock();
        let live = registry.live.get(handle.resource_key()).ok_or_else(|| {
            ResourceError::InvalidResourceState {
                resource_key: handle.resource_key().to_string(),
                operation: operation.to_string(),
                state: format!(
                    "this provider instance holds no open resource with this key: it was never \
                     acquired here, or it was already closed"
                ),
            }
        })?;
        Ok(live.clone())
    }

    fn bump_revision(&self, handle: &ResourceHandle) -> Result<u64, ResourceError> {
        let mut registry = self.lock();
        let revision = match registry.live.get_mut(handle.resource_key()) {
            Some(live) => {
                live.revision += 1;
                live.revision
            }
            None => {
                return Err(ResourceError::InvalidResourceState {
                    resource_key: handle.resource_key().to_string(),
                    operation: "observe_session".to_string(),
                    state: "the resource was not open when its revision was advanced".to_string(),
                })
            }
        };
        Ok(revision)
    }

    fn validate_acquisition(request: &AcquireResourceRequest) -> Result<u32, ResourceError> {
        namespace_shape().canonicalize(&request.target)?;

        if !request.baseline.initialization_requirements.is_empty() {
            return Err(ResourceError::OperationNotSupported {
                driver: D::PROVIDER_ID.to_string(),
                operation: "acquire_resource".to_string(),
                reason: format!(
                    "this driver declares {} initialization requirement(s) and can execute none of \
                     them (it speaks the {}, not SQL), so a baseline that must be \
                     replayed before reuse cannot be honoured",
                    request.baseline.initialization_requirements.len(), D::REST_API
                ),
            });
        }

        let required = match connection_cost(&request.connection_config) {
            ConnectionCostPolicy::PoolBounded {
                max_physical_connections,
            } => max_physical_connections,
            other => {
                return Err(ResourceError::OperationNotSupported {
                    driver: D::PROVIDER_ID.to_string(),
                    operation: "acquire_resource".to_string(),
                    reason: format!(
                    "this provider declares PoolBounded only; a cost policy of {other:?} cannot \
                         be honoured without guessing what one acquire actually creates"
                ),
                })
            }
        };

        if request.scope.max_physical_connections < required {
            return Err(ResourceError::BudgetDenied {
                requested: required,
                reason: format!(
                    "the scope allows {} physical connection(s) but this resource needs {required}",
                    request.scope.max_physical_connections
                ),
            });
        }

        if request.scope.holds_open_transaction {
            return Err(ResourceError::unsupported(
                D::PROVIDER_ID,
                "acquire_resource",
                format!("the scope requires an open transaction, and this resource has no transaction to \
                 hold: the {} exposes none and this driver refuses writes outright", D::REST_API),
            ));
        }

        if request.scope.pin_for_streaming {
            return Err(ResourceError::unsupported(
                D::PROVIDER_ID,
                "acquire_resource",
                D::PIN_REFUSAL,
            ));
        }

        Ok(required)
    }

    async fn acquire(
        &self,
        request: &AcquireResourceRequest,
        budget: &Arc<dyn BudgetPort>,
    ) -> Result<ResourceHandle, ResourceError> {
        let required = Self::validate_acquisition(request)?;

        let permit = budget.acquire_physical_connections(required).await?;
        let connection = match self.driver.connect(&request.connection_config).await {
            Ok(connection) => connection,
            Err(error) => {
                budget.release_physical_connections(&permit).await?;
                return Err(error.into());
            }
        };

        let live = LiveResource {
            connection,
            permit,
            budget: budget.clone(),
            revision: 0,
        };
        Ok(self.register_resource(live))
    }

    fn register_resource(&self, live: LiveResource) -> ResourceHandle {
        let resource_key = live.connection.id.clone();
        let handle = ResourceHandle::issue(D::PROVIDER_ID, &resource_key, self.runtime_epoch);
        self.lock().live.insert(resource_key, live);
        handle
    }

    fn descriptor_key_for(connection_id: &str) -> String {
        format!("{}_resource:{connection_id}", D::PROVIDER_ID)
    }

    pub(super) async fn close(
        &self,
        handle: &ResourceHandle,
    ) -> Result<CloseDisposition, ResourceError> {
        handle.check(D::PROVIDER_ID, self.runtime_epoch)?;
        if handle.is_closed() {
            return Ok(CloseDisposition::Closed);
        }
        let resource_key = handle.resource_key().to_string();

        let live = {
            let mut registry = self.lock();
            match registry.live.remove(&resource_key) {
                Some(live) => live,
                None => {
                    return Err(ResourceError::InvalidResourceState {
                        resource_key,
                        operation: "close_resource".to_string(),
                        state:
                            "this provider instance holds no open resource with this key: it was \
                                never acquired here, or it was already closed"
                                .to_string(),
                    });
                }
            }
        };

        if let Err(error) = self.driver.disconnect(live.connection.clone()).await {
            self.lock().live.insert(resource_key.clone(), live);
            tracing::warn!(
                resource_key = %resource_key,
                error = %error,
                "{}: close was not confirmed; the resource stays open and stays charged", D::PROVIDER_ID
            );
            return Ok(CloseDisposition::CloseUnconfirmed);
        }

        live.budget
            .release_physical_connections(&live.permit)
            .await?;
        handle.mark_closed();
        Ok(CloseDisposition::Closed)
    }

    pub(super) fn descriptor(
        &self,
        request: &DescribeResourceRequest,
    ) -> Result<ResourceDescriptor, ResourceError> {
        namespace_shape().canonicalize(&request.target)?;
        Ok(ResourceDescriptor {
            provider_id: D::PROVIDER_ID.to_string(),
            resource_key: Self::descriptor_key_for(&request.connection_config.id),
            session_continuity: datazen_driver_api::capabilities::SessionContinuity::Leased,
            reuse_policy: ReusePolicy::SingleUse,
            initialization_requirements: Vec::new(),
            connection_cost_policy: connection_cost(&request.connection_config),
            namespace_shape: namespace_shape(),
        })
    }

    pub(super) fn canonical_target(&self, target: &NamespaceTarget) -> Result<(), ResourceError> {
        self.namespace_shape.canonicalize(target).map(|_| ())
    }
}

mod capabilities;
mod contract;
mod observation;
mod payload;
mod registry;

#[cfg(test)]
mod tests;
