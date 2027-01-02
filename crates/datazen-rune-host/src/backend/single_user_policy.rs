//! Desktop organization admission and exact delegated report authority.
use async_trait::async_trait;
use datazen::execution::application::policy::{
    AuthorizationAction, AuthorizationDecision, AuthorizationSubject, PolicyChangeStream,
    PolicyService, PolicyVersionChange,
};
use datazen::shared::context::{DelegationRef, RequestContext};
use datazen::shared::error::PortError;
use datazen::shared::id::PolicyIsolationKey;
use std::sync::Arc;

// ---------------------------------------------------------------------------
// Policy: the single-tenant local answer
// ---------------------------------------------------------------------------

pub struct HostPolicy {
    pub(super) monitor: Arc<std::sync::OnceLock<Arc<crate::live::report_monitor::Authority>>>,
}

#[async_trait]
impl PolicyService for HostPolicy {
    async fn authorize(
        &self,
        ctx: &RequestContext,
        subject: AuthorizationSubject,
        action: AuthorizationAction,
    ) -> Result<AuthorizationDecision, PortError> {
        if ctx.organization_id != crate::host_request_context().organization_id {
            return Err(PortError::NotFound("organization".into()));
        }
        if let AuthorizationSubject::Delegated(delegation) = subject {
            let grant = self.verify_delegation(ctx, delegation).await?;
            return Ok(if grant.actions.contains(&action) {
                AuthorizationDecision::Allow
            } else {
                AuthorizationDecision::Deny {
                    reason_code: "monitorScope",
                }
            });
        }
        if ctx.is_delegated() {
            return Err(PortError::TokenInvalid);
        }
        Ok(AuthorizationDecision::Allow)
    }

    async fn resolve_delegation(
        &self,
        ctx: &RequestContext,
    ) -> Result<datazen::execution::application::policy::DelegationGrant, PortError> {
        self.monitor
            .get()
            .ok_or(PortError::TokenInvalid)?
            .delegation(ctx)
            .await
    }

    async fn verify_delegation(
        &self,
        ctx: &RequestContext,
        delegation: DelegationRef,
    ) -> Result<datazen::execution::application::policy::DelegationGrant, PortError> {
        let grant = self.resolve_delegation(ctx).await?;
        if grant.delegation != delegation {
            return Err(PortError::TokenInvalid);
        }
        Ok(grant)
    }

    async fn authorize_target(
        &self,
        ctx: &RequestContext,
        subject: AuthorizationSubject,
        action: AuthorizationAction,
        target: &datazen::execution::ExecutionTarget,
        command: &str,
        input: &serde_json::Value,
    ) -> Result<AuthorizationDecision, PortError> {
        if ctx.is_delegated() {
            let AuthorizationSubject::Delegated(delegation) = subject else {
                return Err(PortError::TokenInvalid);
            };
            self.verify_delegation(ctx, delegation).await?;
            let allowed = self
                .monitor
                .get()
                .ok_or(PortError::TokenInvalid)?
                .target_allowed(ctx, action, target, command, input)
                .await?;
            return Ok(if allowed {
                AuthorizationDecision::Allow
            } else {
                AuthorizationDecision::Deny {
                    reason_code: "monitorTarget",
                }
            });
        }
        self.authorize(ctx, subject, action).await
    }

    fn isolation_key(&self, ctx: &RequestContext) -> Result<PolicyIsolationKey, PortError> {
        if ctx.organization_id != crate::host_request_context().organization_id {
            return Err(PortError::NotFound("organization".into()));
        }
        Ok(PolicyIsolationKey::new(if ctx.is_delegated() {
            ctx.client_instance_id.as_str()
        } else {
            "native-desktop"
        }))
    }

    fn subscribe_version_changes(&self) -> PolicyChangeStream {
        // Interactive policy has no revision stream. Delegated calls recheck
        // the durable grant, and each replacement has a fresh isolation key.
        Box::new(std::iter::empty::<PolicyVersionChange>())
    }
}
