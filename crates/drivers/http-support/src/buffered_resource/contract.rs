use std::sync::Arc;

use datazen_driver_api::async_trait;
use datazen_driver_api::capabilities::CapabilityRegistry;
use datazen_driver_api::namespace::{NamespaceShape, NamespaceTarget};
use datazen_driver_api::resource::{
    AcquireResourceRequest, Baseline, BudgetPort, CommandCall, DescribeResourceRequest,
    ResourceDescriptor, ResourceError, ResourceHandle, ResourceProvider, ResultSink,
};
use datazen_driver_api::session::{
    CancelDisposition, CancelReceipt, CloseDisposition, CompletionStatus, ContextChangeDisposition,
    EffectOutcome, ExecutionCompletion, ResetDisposition, ResourceHealth, SessionContext,
    SessionHandleRef, SessionObservation, TransactionObservation, TransactionOptions,
};
use datazen_driver_api::{DatabaseDriver, DriverError, QueryExecutionId};

use super::observation::{no_transaction, observed_session};
use super::registry::LiveResource;
use super::{decode_command_result, BufferedReadOnlyHttpDriver, BufferedReadOnlyHttpProvider};

#[async_trait]
impl<D: BufferedReadOnlyHttpDriver> ResourceProvider for BufferedReadOnlyHttpProvider<D> {
    fn committed_snapshot_export_port(
        &self,
    ) -> Option<&dyn datazen_driver_api::resource::CommittedSnapshotExportPort> {
        None
    }

    fn provider_id(&self) -> &str {
        D::PROVIDER_ID
    }

    fn capabilities(&self) -> &CapabilityRegistry {
        &self.capabilities
    }

    fn namespace_shape(&self) -> &NamespaceShape {
        &self.namespace_shape
    }

    fn connection_handle(
        &self,
        handle: &ResourceHandle,
    ) -> Result<datazen_driver_api::ConnectionHandle, ResourceError> {
        Ok(self.resource_of(handle, "connection_handle")?.connection)
    }

    async fn describe_resource(
        &self,
        request: &DescribeResourceRequest,
    ) -> Result<ResourceDescriptor, ResourceError> {
        self.descriptor(request)
    }

    async fn acquire_resource(
        &self,
        request: &AcquireResourceRequest,
        budget: &Arc<dyn BudgetPort>,
    ) -> Result<ResourceHandle, ResourceError> {
        self.acquire(request, budget).await
    }

    async fn execute_on_resource(
        &self,
        handle: &ResourceHandle,
        execution_id: &QueryExecutionId,
        call: &CommandCall,
        sink: &dyn ResultSink,
    ) -> Result<ExecutionCompletion, ResourceError> {
        let resource = self.resource_of(handle, "execute_on_resource")?;
        tracing::debug!(
            execution_id = %execution_id.as_str(),
            command = %call.command,
            resource_key = %handle.resource_key(),
            "{}: executing on resource", D::PROVIDER_ID
        );
        self.run_command(&resource, call, sink).await
    }

    async fn observe_session(
        &self,
        handle: &ResourceHandle,
    ) -> Result<SessionObservation, ResourceError> {
        let resource = self.resource_of(handle, "observe_session")?;
        let liveness = self
            .driver()
            .read_only_http_liveness(&resource.connection)
            .await;
        let revision = self.bump_revision(handle)?;
        Ok(observed_session(liveness, revision))
    }

    async fn change_context(
        &self,
        handle: &ResourceHandle,
        desired: &NamespaceTarget,
    ) -> Result<ContextChangeDisposition, ResourceError> {
        self.resource_of(handle, "change_context")?;
        self.canonical_target(desired)?;
        Ok(ContextChangeDisposition::Unsupported)
    }

    async fn begin_transaction(
        &self,
        handle: &ResourceHandle,
        _options: &TransactionOptions,
    ) -> Result<TransactionObservation, ResourceError> {
        self.resource_of(handle, "begin_transaction")?;
        Err(ResourceError::unsupported(
            D::PROVIDER_ID,
            "begin_transaction",
            D::NO_TRANSACTIONS,
        ))
    }

    async fn commit_transaction(
        &self,
        handle: &ResourceHandle,
    ) -> Result<TransactionObservation, ResourceError> {
        self.resource_of(handle, "commit_transaction")?;
        Err(ResourceError::unsupported(
            D::PROVIDER_ID,
            "commit_transaction",
            D::NO_TRANSACTIONS,
        ))
    }

    async fn rollback_transaction(
        &self,
        handle: &ResourceHandle,
    ) -> Result<TransactionObservation, ResourceError> {
        self.resource_of(handle, "rollback_transaction")?;
        Err(ResourceError::unsupported(
            D::PROVIDER_ID,
            "rollback_transaction",
            D::NO_TRANSACTIONS,
        ))
    }

    async fn request_cancel(
        &self,
        handle: &ResourceHandle,
        execution_id: &QueryExecutionId,
    ) -> Result<CancelReceipt, ResourceError> {
        self.resource_of(handle, "request_cancel")?;
        Ok(CancelReceipt {
            execution_id: execution_id.clone(),
            disposition: CancelDisposition::Unsupported,
            state: None,
        })
    }

    async fn reset_resource(
        &self,
        handle: &ResourceHandle,
        _baseline: &Baseline,
    ) -> Result<ResetDisposition, ResourceError> {
        self.resource_of(handle, "reset_resource")?;
        Ok(ResetDisposition::Discard)
    }

    async fn close_resource(
        &self,
        handle: &ResourceHandle,
    ) -> Result<CloseDisposition, ResourceError> {
        self.close(handle).await
    }

    async fn close_handle(
        &self,
        handle: &ResourceHandle,
        session_handle: &SessionHandleRef,
    ) -> Result<(), ResourceError> {
        handle.check(D::PROVIDER_ID, self.runtime_epoch)?;
        if !session_handle.belongs_to(handle.resource_key(), self.runtime_epoch) {
            return Err(ResourceError::InvalidResourceState {
                resource_key: handle.resource_key().to_string(),
                operation: "close_handle".to_string(),
                state: format!(
                    "session handle '{}' belongs to resource '{}' at epoch {}, not to this resource at epoch {}",
                    session_handle.handle_id,
                    session_handle.resource_id,
                    session_handle.runtime_epoch,
                    self.runtime_epoch
                ),
            });
        }
        if handle.is_closed() {
            return Ok(());
        }
        Err(ResourceError::unsupported(
            D::PROVIDER_ID,
            "close_handle",
            format!(
                "this provider issues no session-scoped handles, so handle '{}' ({:?}) names \
                 nothing this provider can close",
                session_handle.handle_id, session_handle.kind
            ),
        ))
    }
}

impl<D: BufferedReadOnlyHttpDriver> BufferedReadOnlyHttpProvider<D> {
    async fn run_command(
        &self,
        resource: &LiveResource,
        call: &CommandCall,
        sink: &dyn ResultSink,
    ) -> Result<ExecutionCompletion, ResourceError> {
        let context_before = SessionContext::unobserved();

        let result = self
            .driver()
            .execute_command(&resource.connection, &call.command, call.input.clone())
            .await;

        let result = match result {
            Ok(result) => result,
            Err(error) => {
                let reason = format!("driver command '{}' failed: {error}", call.command);
                let _ = sink.fail(&reason).await;
                return Err(ResourceError::Driver(DriverError::QueryFailed(reason)));
            }
        };

        let (statement_results, chunks) = decode_command_result::<D>(&result.data)?;
        for chunk in chunks {
            sink.write(chunk).await?;
        }
        sink.complete().await?;

        Ok(ExecutionCompletion {
            completion_status: CompletionStatus::Succeeded,
            effect_outcome: EffectOutcome::Completed,
            statement_results,
            context_before,
            context_after: SessionContext::unobserved(),
            transaction_observation: no_transaction(resource.revision),
            session_handles: Vec::new(),
            protocol_drained: true,
            resource_health: ResourceHealth::Healthy,
        })
    }
}
