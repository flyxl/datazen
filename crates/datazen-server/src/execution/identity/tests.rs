use super::*;
use datazen::shared::context::RequestContext;
use datazen::shared::id::{ClientInstanceId, DelegationId, OrganizationId, PrincipalId, RequestId};
use std::sync::atomic::{AtomicU64, Ordering};

struct FixedClock(Timestamp);
impl Clock for FixedClock {
    fn now(&self) -> Timestamp {
        self.0.clone()
    }
}

struct AdvanceClock(Arc<AtomicU64>);
impl Clock for AdvanceClock {
    fn now(&self) -> Timestamp {
        // 定宽 RFC3339 毫秒（epoch 秒直接换算，毫秒位补零）。
        let secs = self.0.load(Ordering::SeqCst);
        Timestamp::new(
            chrono::DateTime::<chrono::Utc>::from_timestamp(secs as i64, 0)
                .expect("in range")
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        )
    }
}

const KEY: &[u8] = b"identity-resolver-test-key-32bytes!!";

fn store() -> Arc<AdminStore> {
    let store = AdminStore::open_in_memory().expect("store");
    store.migrate().expect("migrate");
    Arc::new(store)
}

fn context() -> RequestContext {
    RequestContext::new(
        OrganizationId::new("org-1"),
        PrincipalId::new("user-1"),
        None,
        ClientInstanceId::new("client-1"),
        RequestId::new("req-1"),
        None,
    )
}

fn target() -> ExecutionTarget {
    ExecutionTarget::new(
        ConnectionId::new("conn-1"),
        datazen::connection::domain::NamespaceTarget::database("app"),
    )
}

fn make_resolver(store: Arc<AdminStore>, clock: Arc<dyn Clock>) -> ServerIdentityResolver {
    let policy = Arc::new(
        PolicyService::new(store.clone(), b"policy-secret-32-bytes-minimum!!!".to_vec())
            .expect("policy"),
    );
    let vault = Arc::new(ServerSecretVault::new(store.clone(), KEY.to_vec()).expect("vault"));
    ServerIdentityResolver::new(store, policy, vault, clock, KEY).expect("resolver")
}

#[tokio::test]
async fn identity_key_is_stable_and_server_generated() {
    let resolver = make_resolver(
        store(),
        Arc::new(FixedClock(Timestamp::new("2026-01-01T00:00:00.000Z"))),
    );
    let ctx = context();
    let first = resolver.resolve(&ctx, &target()).await.expect("resolve");
    let second = resolver.resolve(&ctx, &target()).await.expect("resolve");
    assert_eq!(
        first.execution_identity_key, second.execution_identity_key,
        "same inputs, same key"
    );
    // 键不含任何客户端词汇明文（HMAC 产物）。
    let rendered = format!("{:?}", first.execution_identity_key.as_str());
    assert!(!rendered.contains("user-1"));
    // 隔离维度变化 → 键变化（隔离键进消息）。
    let mut other_ctx = context();
    other_ctx.principal_id = PrincipalId::new("user-2");
    let third = resolver
        .resolve(&other_ctx, &target())
        .await
        .expect("resolve");
    assert_ne!(first.execution_identity_key, third.execution_identity_key);
}

#[tokio::test]
async fn credential_revision_tracks_the_vault_version() {
    let store = store();
    let vault = Arc::new(ServerSecretVault::new(store.clone(), KEY.to_vec()).expect("vault"));
    let policy = Arc::new(
        PolicyService::new(store.clone(), b"policy-secret-32-bytes-minimum!!!".to_vec())
            .expect("policy"),
    );
    let resolver = ServerIdentityResolver::new(
        store.clone(),
        policy,
        vault.clone(),
        Arc::new(AdvanceClock(Arc::new(AtomicU64::new(1_700_000_000)))),
        KEY,
    )
    .expect("resolver");
    let ctx = context();
    let before = resolver.resolve(&ctx, &target()).await.expect("resolve");
    assert_eq!(
        before.credential_revision.counter(),
        datazen::shared::id::Counter::new(0),
        "无材料行 = 0"
    );
    let secret_ref = ServerSecretVault::mint_ref("connection", "org-1", "conn-1");
    let revision = vault
        .sync_store_material("org-1", &secret_ref, b"credentials")
        .expect("store material");
    let after = resolver.resolve(&ctx, &target()).await.expect("resolve");
    assert_eq!(
        after.credential_revision.counter(),
        revision.counter(),
        "轮换推进可见"
    );
}

#[tokio::test]
async fn delegation_requires_a_live_scope_matching_row() {
    let store = store();
    let resolver = make_resolver(
        store.clone(),
        Arc::new(AdvanceClock(Arc::new(AtomicU64::new(1_700_000_000)))),
    );
    let ctx = context();
    let delegation = DelegationRef::new(
        DelegationId::new("dlg-1"),
        OrganizationId::new("org-1"),
        PrincipalId::new("svc-bot"),
        ClientInstanceId::new("client-1"),
        "workflow:run".into(),
        Timestamp::new("2026-01-01T00:00:00.000Z"),
    );
    // 无行 → NotFound（防枚举不区分「无行」与「吊销」的事实面由端口层定）。
    let missing = resolver.resolve_delegation(&ctx, delegation.clone()).await;
    assert!(matches!(missing, Err(PortError::NotFound(_))));
    // 落一行：scope 匹配、未吊销、未过期。
    let conn = store.lock_for_adapter().expect("conn");
    conn.execute(
            "INSERT INTO execution_service_identity
             (organization_id, delegation_id, service_principal, scope, target_connection_id, expires_at, revoked, created_at, updated_at)
             VALUES ('org-1','dlg-1','svc:datazen/workflow','workflow:run','conn-1','2099-01-01T00:00:00.000Z',0,'2026-01-01T00:00:00.000Z','2026-01-01T00:00:00.000Z')",
            [],
        )
        .expect("insert");
    drop(conn);
    let granted = resolver
        .resolve_delegation(&ctx, delegation.clone())
        .await
        .expect("granted");
    assert_eq!(
        granted.connection_id.as_str(),
        "conn-1",
        "目标连接以行内事实为准"
    );
    // scope 不匹配 → 拒绝（CM-06：只能落在被授予的作用域里）。
    let mut other_scope = delegation.clone();
    other_scope.scope = "workflow:admin".into();
    let refused = resolver.resolve_delegation(&ctx, other_scope).await;
    assert!(matches!(refused, Err(PortError::TokenInvalid)));
    // 过期 → 拒绝（时钟推过 expires_at）。
    let late = make_resolver(
        store,
        Arc::new(AdvanceClock(Arc::new(AtomicU64::new(4_102_444_800)))),
    ); // 2100-01-01
    let expired = late.resolve_delegation(&ctx, delegation).await;
    assert!(matches!(expired, Err(PortError::TokenInvalid)));
}

#[tokio::test]
async fn empty_key_material_is_rejected_fail_closed() {
    let store = store();
    let policy = Arc::new(
        PolicyService::new(store.clone(), b"policy-secret-32-bytes-minimum!!!".to_vec())
            .expect("policy"),
    );
    let vault = Arc::new(ServerSecretVault::new(store.clone(), KEY.to_vec()).expect("vault"));
    let error = ServerIdentityResolver::new(
        store,
        policy,
        vault,
        Arc::new(AdvanceClock(Arc::new(AtomicU64::new(0)))),
        b"",
    );
    assert!(error.is_err(), "空钥 fail-closed");
}
