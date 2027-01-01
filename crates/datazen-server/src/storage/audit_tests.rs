use super::*;
use datazen::shared::audit::{
    AuditCapability, AuditOutcome, AuditPayload, AuditPrincipalKind, AuditStreamRef,
};
use datazen::shared::id::{ConnectionId, OrganizationId, PrincipalId, RequestId, Timestamp};

fn store() -> Arc<AdminStore> {
    let store = AdminStore::open_in_memory().expect("in-memory store");
    store.migrate().expect("migrations apply");
    Arc::new(store)
}

fn event(action: &str) -> AuditEvent {
    AuditEvent {
        principal_id: Some(PrincipalId::new("user-1")),
        connection_id: Some(ConnectionId::new("conn-1")),
        config_revision: Some(7),
        request_id: Some(RequestId::new("req-1")),
        payload: AuditPayload {
            stream_ref: Some(AuditStreamRef {
                stream_id: "s-1".into(),
                sequence: 42,
            }),
            context_revision: Some(3),
            capability: Some(AuditCapability {
                driver_id: "postgres".into(),
                driver_version: "16".into(),
                protocol_version: "1".into(),
                capability_revision: "2026-11-01".into(),
            }),
            request: None,
        },
        ..AuditEvent::new(
            OrganizationId::new("org-a"),
            AuditPrincipalKind::User,
            action,
            AuditOutcome::Denied,
            Timestamp::new("2026-01-01T00:00:00.000Z"),
        )
    }
}

#[test]
fn record_appends_one_selectable_row_with_the_envelope_projection() {
    let audit = ServerAudit::new(store());
    audit.record(event("csrf_rejected")).expect("append");

    let conn = audit.store.lock_for_adapter().expect("lock");
    let row = conn
        .query_row(
            "SELECT organization_id, occurred_at, principal_id, principal_kind,
                        action, outcome, request_id, payload_json
                 FROM audit_events WHERE organization_id = 'org-a'",
            [],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, Option<String>>(6)?,
                    row.get::<_, String>(7)?,
                ))
            },
        )
        .expect("row is selectable");
    drop(conn);

    assert_eq!(row.0, "org-a");
    assert_eq!(row.1, "2026-01-01T00:00:00.000Z");
    assert_eq!(row.2.as_deref(), Some("user-1"));
    assert_eq!(row.3, "user");
    assert_eq!(row.4, "csrf_rejected");
    assert_eq!(row.5, "denied");
    assert_eq!(row.6.as_deref(), Some("req-1"));
    // payload 是白名单键的 JSON 投影（键集合断言在 modules 钉住，
    // 这里钉「落库即该投影」）。
    let payload: serde_json::Value = serde_json::from_str(&row.7).expect("payload is JSON");
    assert_eq!(payload["streamRef"]["sequence"], 42);
    assert_eq!(payload["capability"]["driverId"], "postgres");
}

#[test]
fn event_ids_are_globally_monotonic_across_organizations() {
    let audit = ServerAudit::new(store());
    audit.record(event("a-one")).expect("append 1");
    audit.record(event("a-two")).expect("append 2");

    // 跨组织仍是同一全局序列（§3.7：event_id 是全局单调序列）。
    let mut cross_org = event("b-one");
    cross_org.organization_id = OrganizationId::new("org-b");
    audit.record(cross_org).expect("append 3");

    assert_eq!(audit.latest_event_id("org-a").expect("read"), Some(2));
    assert_eq!(audit.latest_event_id("org-b").expect("read"), Some(3));
}

#[test]
fn schema_rejects_unknown_outcomes_and_kinds() {
    let audit = ServerAudit::new(store());
    // CHECK 是防线不是摆设：越词汇的行必须落不进去（这里从端口侧
    // 构造不出非法枚举，直接对列验证 CHECK 存在性——插入前显式破坏
    // 只在测试里发生）。
    let conn = audit.store.lock_for_adapter().expect("lock");
    let broken = conn.execute(
        "INSERT INTO audit_events (organization_id, occurred_at, principal_kind, action, outcome)
             VALUES ('org-a', '2026-01-01T00:00:00.000Z', 'ghost', 'x', 'denied')",
        [],
    );
    assert!(broken.is_err(), "unknown principal_kind must violate CHECK");
    let broken = conn.execute(
        "INSERT INTO audit_events (organization_id, occurred_at, principal_kind, action, outcome)
             VALUES ('org-a', '2026-01-01T00:00:00.000Z', 'user', 'x', 'rejected')",
        [],
    );
    assert!(broken.is_err(), "unknown outcome must violate CHECK");
}

/// append-only 的**源文本钉子**：本模块对 `audit_events` 不存在
/// UPDATE / DELETE 代码路径（PostgreSQL 生产化由应用角色授权再兜底，
/// SQLite 首版由本钉子守纪律——改坏即 CI 红）。
#[test]
fn source_has_no_mutation_statements_against_audit_events() {
    const SOURCE: &str = include_str!("audit.rs");
    // 禁词由两段拼装：include_str! 扫的是本文件源码，字面量连写会把
    // 本测试自己变成命中项（自指）。
    for verb in ["UPDATE", "DELETE FROM"] {
        let forbidden = format!("{verb} audit_events");
        assert!(
            !SOURCE.contains(&forbidden),
            "audit_events is append-only: `{forbidden}` must not appear"
        );
    }
}
