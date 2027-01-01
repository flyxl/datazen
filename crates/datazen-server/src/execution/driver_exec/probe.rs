//! One-shot observation of an unsaved direct-network configuration. The
//! physical resource stays owned by the same budget/close reclaimer as a
//! session, but it never has a logical session identity or runs user SQL.
use super::*;
use datazen::connection::application::network_profile::direct_network_probe_config;
use datazen::connection::ProfileDraft;
use datazen::execution::runtime::driver_acquisition::{
    acquire_described_resource, AcquisitionError, BudgetMode,
};
use datazen::shared::error::{ApiError, ApiErrorCode};

fn cleanup_unconfirmed() -> ApiError {
    ApiError::new(
        ApiErrorCode::CleanupFailed,
        "Test connection could not confirm physical cleanup.",
    )
}

impl ServerDriverExecBackend {
    /// The caller must first pass the actual Core authorize_profile_write
    /// admission. The authenticated connections domain is the wire caller.
    ///
    /// Outer failure is request/admission/cleanup; inner failure is the
    /// provider's *typed* connection/observation error, to be sanitized by its
    /// final consumer. Neither raw credentials nor physical resource IDs are
    /// returned to a network caller.
    pub(crate) async fn probe_authorized_profile(
        self: &Arc<Self>,
        ctx: &RequestContext,
        mut draft: ProfileDraft,
    ) -> Result<Result<(), dr::ResourceError>, ApiError> {
        if ctx.authentication_session_id.is_none() {
            return Err(ApiError::new(
                ApiErrorCode::Unauthenticated,
                "Authentication is required to test a connection.",
            ));
        }
        if ctx.is_delegated() || ctx.organization_id.as_str() != self.scope.organization_id() {
            return Err(ApiError::permission_denied(
                "Connection test is not authorized.",
            ));
        }

        let config = direct_network_probe_config(&draft, uuid::Uuid::new_v4().to_string())?;
        let namespace = std::mem::take(&mut draft.initial_namespace);
        // Consume the network draft before any async admission. Only the
        // executable config owns a password for the duration of this probe.
        drop(draft);
        // Connection tests must not silently bypass a missing deployment
        // egress policy. Never forward a policy/provider diagnostic verbatim.
        let egress = self.egress.as_ref().ok_or_else(|| {
            ApiError::new(
                ApiErrorCode::ServiceUnavailable,
                "Connection testing is unavailable.",
            )
        })?;
        egress(&config)
            .map_err(|_| ApiError::permission_denied("Connection endpoint is not allowed."))?;

        let unavailable = || {
            ApiError::new(
                ApiErrorCode::CapabilityUnsupported,
                "This deployment does not offer this direct network connection test.",
            )
        };
        self.registry
            .direct_network_profile_driver(&config.database_type)
            .await
            .filter(|driver| driver.driver_category() == DriverCategory::Sql)
            .ok_or_else(unavailable)?;
        let provider = self
            .registry
            .resource_provider(&config.database_type)
            .await
            .map_err(|_| unavailable())?;
        let target = datazen_driver_api::namespace::NamespaceTarget {
            database: namespace.database,
            catalog: namespace.catalog,
            schema: namespace.schema,
            path: namespace.path,
        };
        let request = dr::DescribeResourceRequest {
            connection_config: config,
            target,
            identity_scope: dr::IdentityScope {
                principal: Some(ctx.principal_id.as_str().to_owned()),
                allow_privileged: false,
            },
            // Test the intended interactive connection, not a catalog pool
            // whose transaction/session context may be unobservable.
            purpose: dr::ResourcePurpose::InteractiveQuery,
        };
        let backend = Arc::clone(self);
        // An abandoned HTTP wait must not abort budget acquisition, socket
        // creation, observation, or close halfway through. No SQL is replayed.
        tokio::spawn(async move { backend.probe_resource(provider, request).await })
            .await
            .map_err(|_| cleanup_unconfirmed())?
    }

    async fn probe_resource(
        &self,
        provider: Arc<dyn dr::ResourceProvider>,
        request: dr::DescribeResourceRequest,
    ) -> Result<Result<(), dr::ResourceError>, ApiError> {
        let handle = match acquire_described_resource(
            provider.as_ref(),
            &self.budget,
            request,
            BudgetMode::Strict,
        )
        .await
        {
            Ok(handle) => handle,
            Err(AcquisitionError::StrictBudgetRefused)
            | Err(AcquisitionError::Resource(dr::ResourceError::BudgetDenied { .. })) => {
                return Err(ApiError::new(
                    ApiErrorCode::ResourceBusy,
                    "Physical connection budget unavailable.",
                ));
            }
            Err(AcquisitionError::Resource(error)) => return Ok(Err(error)),
        };
        let resource = Resource::new(provider, handle, None);
        let id = self.register_resource(resource.clone());
        let opening = CloseObligation::new(&resource, true);
        let observation = resource.provider.observe_session(&resource.handle).await;

        // Even on a never-exposed probe, an actual reported open transaction
        // or handle is not permission to force a close or guess its outcome.
        if observation.as_ref().is_ok_and(|value| {
            value.transaction.state.requires_resolution()
                || value.handles.iter().any(|handle| !handle.closed)
        }) {
            resource
                .quarantine_without_close()
                .map_err(|_| cleanup_unconfirmed())?;
            opening.settled();
            return Err(cleanup_unconfirmed());
        }

        let observed = observation.and_then(|value| {
            if value.state == ds::SessionState::Ready
                && value.resource_health == ds::ResourceHealth::Healthy
                && value.protocol_drained
                && value.transaction.state.is_confirmed_idle()
            {
                Ok(())
            } else {
                Err(dr::ResourceError::unsupported(
                    resource.provider.provider_id(),
                    "observe_session",
                    "connection readiness could not be confirmed",
                ))
            }
        });
        // The isolated acquisition never ran user SQL. On observation failure
        // we still owe its actual resource a close. Do not convert unknown
        // close into a successful test or release the charge on a guess.
        if !resource.claim_close().map_err(|_| cleanup_unconfirmed())? {
            return Err(cleanup_unconfirmed());
        }
        match self.close_physical(&id, opening).await {
            Ok(CloseResourceOutcome::Closed) => Ok(observed),
            Ok(_) | Err(_) => Err(cleanup_unconfirmed()),
        }
    }
}

#[cfg(test)]
mod tests;
