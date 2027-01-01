//! W8-a P3 授权种子的钉子：`PrincipalScopedHost.prepare` 必须把
//! `PreparedExecution.context` 覆写为调用侧真实主体——工作流执行面
//! （token/execute/poll/collect）携带请求主体，绝不落合成主体。

use std::sync::Arc;

use async_trait::async_trait;

use datazen::execution::application::orchestration::RuntimeConnectionUseCases;
use datazen::execution::ExecutionTarget;
use datazen::shared::context::RequestContext;
use datazen::shared::error::{ApiError, ApiErrorCode};
use datazen::shared::id::{
    ArtifactId, ClientInstanceId, ConnectionId, Counter, OrganizationId, PrincipalId, RequestId,
};
use datazen::table_editing::ports::ArtifactChunkReader;
use datazen::workflow::application::resource_execution::PreparedExecution;
use datazen::workflow::domain::error::WorkflowError;
use datazen_driver_api::{ConnectionConfig, DatabaseDriver};

use super::{PrincipalScopedHost, ResourceExecutionHost};
use crate::execution::lease::RuntimeLeaseSource;
use crate::execution::lease_use_cases::LeaseConnectionUseCases;

fn context(principal: &str) -> RequestContext {
    RequestContext::new(
        OrganizationId::new("org-test"),
        PrincipalId::new(principal),
        None,
        ClientInstanceId::new("test"),
        RequestId::new("req-principal-seed"),
        None,
    )
}

/// 租约替身：不解析（执行面不参与本断言，类型上需一份实现）。
struct ErrLeaseSource;

#[async_trait]
impl RuntimeLeaseSource for ErrLeaseSource {
    async fn resolve(&self) -> Result<Arc<RuntimeConnectionUseCases>, String> {
        Err("test double: lease not resolvable".into())
    }
}

struct NoChunks;

#[async_trait]
impl ArtifactChunkReader for NoChunks {
    async fn read_chunk(
        &self,
        _ctx: &RequestContext,
        _artifact: &ArtifactId,
        _index: Counter,
    ) -> Result<datazen::execution::ResultChunk, ApiError> {
        Err(ApiError::new(
            ApiErrorCode::CapabilityUnsupported,
            "test double: artifacts not resolvable",
        ))
    }
}

/// 内层宿主替身：`prepare` 返回携带合成主体的 `PreparedExecution`
/// （模拟共享宿主的现状），闸序读半边拒绝——不参与本断言。
struct MarkerHost;

#[async_trait]
impl ResourceExecutionHost for MarkerHost {
    async fn profile(&self, _id: &str) -> Result<(ConnectionConfig, u64, bool), WorkflowError> {
        Err(WorkflowError::Validation(
            "test double: profile gate not exercised here".into(),
        ))
    }

    async fn driver(
        &self,
        _config: &ConnectionConfig,
    ) -> Result<Arc<dyn DatabaseDriver>, WorkflowError> {
        Err(WorkflowError::Validation(
            "test double: driver gate not exercised here".into(),
        ))
    }

    async fn safe_mode(&self) -> bool {
        true
    }

    async fn prepare(
        &self,
        _id: &str,
        _revision: u64,
        _command: &str,
        _target: ExecutionTarget,
    ) -> Result<PreparedExecution, WorkflowError> {
        Ok(PreparedExecution {
            use_cases: Arc::new(LeaseConnectionUseCases::new(Arc::new(ErrLeaseSource))),
            artifacts: Arc::new(NoChunks),
            context: context("server-mcp-tool"),
            target: ExecutionTarget {
                connection_id: ConnectionId::new("c".to_owned()),
                namespace: datazen::execution::target::NamespaceTarget::database("app"),
                object: None,
            },
        })
    }
}

#[tokio::test]
async fn principal_scoped_host_overrides_the_prepared_context() {
    let scoped = PrincipalScopedHost {
        inner: Arc::new(MarkerHost),
        context: context("request-principal"),
    };
    let prepared = scoped
        .prepare(
            "c",
            0,
            "query",
            ExecutionTarget {
                connection_id: ConnectionId::new("c".to_owned()),
                namespace: datazen::execution::target::NamespaceTarget::database("app"),
                object: None,
            },
        )
        .await
        .expect("the seed wrapper delegates prepare and rewrites the context");
    assert_eq!(
        prepared.context.principal_id.as_str(),
        "request-principal",
        "the execution face carries the request's real principal"
    );
    assert_ne!(
        prepared.context.principal_id.as_str(),
        "server-mcp-tool",
        "the synthetic service principal never reaches the execution face"
    );
}
