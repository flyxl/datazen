use super::*;
use datazen::shared::id::{ClientInstanceId, OrganizationId, PrincipalId, RequestId};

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

fn make_provider(hosts: &[&str]) -> ServerNetworkProvider {
    ServerNetworkProvider::new(hosts.iter().map(|h| h.to_string()).collect())
}

#[tokio::test]
async fn resolve_route_follows_the_registered_plan() {
    let provider = make_provider(&["db.internal"]);
    let route = NetworkRouteRef::new("route://prod/main");
    provider.register_route(route.clone(), "postgresql://db.internal:5432/app", false);
    let plan = provider
        .resolve_route(&context(), route)
        .await
        .expect("plan");
    assert_eq!(plan.endpoint, "postgresql://db.internal:5432/app");
    assert!(!plan.tunneled);
    assert_eq!(plan.route_revision, NetworkRouteRevision::new(1));
}

#[tokio::test]
async fn reregistering_a_route_advances_its_revision() {
    let provider = make_provider(&["db.internal"]);
    let route = NetworkRouteRef::new("route://prod/main");
    provider.register_route(route.clone(), "postgresql://db.internal:5432/app", false);
    provider.register_route(route.clone(), "postgresql://db2.internal:5432/app", true);
    assert_eq!(
        provider.revision(route).expect("revision"),
        NetworkRouteRevision::new(2)
    );
}

#[tokio::test]
async fn egress_whitelist_blocks_unknown_hosts_and_fail_closed_on_empty() {
    let provider = make_provider(&["db.internal"]);
    let route = NetworkRouteRef::new("route://prod/main");
    provider.register_route(route.clone(), "postgresql://db.internal:5432/app", false);
    provider
        .resolve_route(&context(), route.clone())
        .await
        .expect("whitelisted host passes");
    provider.register_route(route.clone(), "postgresql://evil.example:5432/app", false);
    let blocked = provider.resolve_route(&context(), route.clone()).await;
    assert!(
        matches!(&blocked, Err(PortError::BackendUnavailable(message)) if message.contains("whitelist")),
        "未登记主机被拦：{blocked:?}"
    );
    // 空清单 = 全拒（fail-closed）。
    let locked_down = make_provider(&[]);
    locked_down.register_route(route.clone(), "postgresql://db.internal:5432/app", false);
    assert!(locked_down.resolve_route(&context(), route).await.is_err());
}

#[tokio::test]
async fn tunnel_refcounts_are_keyed_by_the_whole_spec_and_release_is_idempotent() {
    let provider = make_provider(&["jump.internal"]);
    let ctx = context();
    let spec = TunnelSpec::new(NetworkRouteRef::new("route://prod"), "jump.internal", 22);
    let first = provider
        .ensure_tunnel(&ctx, spec.clone())
        .await
        .expect("bind");
    let second = provider
        .ensure_tunnel(&ctx, spec.clone())
        .await
        .expect("bind again");
    assert_eq!(second.ref_count, 2, "同规格共享同一条隧道");
    provider.release_tunnel(&first).await.expect("release");
    let still = provider
        .ensure_tunnel(&ctx, spec.clone())
        .await
        .expect("rebind");
    assert_eq!(still.ref_count, 2);
    provider.release_tunnel(&still).await.expect("release");
    provider
        .release_tunnel(&still)
        .await
        .expect("release is idempotent");
    let fresh = provider
        .ensure_tunnel(&ctx, spec)
        .await
        .expect("rebind from zero");
    assert_eq!(fresh.ref_count, 1, "归零后真正拆除");
}

#[tokio::test]
async fn unregistered_routes_are_not_found() {
    let provider = make_provider(&["db.internal"]);
    let missing = provider
        .resolve_route(&context(), NetworkRouteRef::new("route://none"))
        .await;
    assert!(matches!(missing, Err(PortError::NotFound(_))));
    assert!(provider
        .revision(NetworkRouteRef::new("route://none"))
        .is_err());
}

#[test]
fn direct_host_allowlist_never_splits_a_configured_host_like_a_url() {
    let provider = make_provider(&["db.internal", "::", "[::2]"]);
    assert!(provider.whitelist_host("DB.Internal").is_ok());
    assert!(provider.whitelist_host("::2").is_ok());
    assert!(provider.whitelist_host("[::2]").is_ok());
    assert!(provider.whitelist_host("0:0:0:0:0:0:0:2").is_ok());
    assert!(provider.whitelist_host("::1").is_err());
    assert!(provider.whitelist_host("db.internal:5432").is_err());
    assert!(provider.whitelist_host("db.internal/path").is_err());
    assert!(provider.whitelist_host("db.internal@other").is_err());
}
