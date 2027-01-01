use super::*;
use crate::storage::login_sessions::{
    LoginSessionMode, LoginSessions, NewLoginSession, RevokeReason, SessionRejection,
};
use crate::storage::ValidateFailure;
use datazen::shared::id::Timestamp;

fn store() -> Arc<AdminStore> {
    let store = AdminStore::open_in_memory().expect("store");
    store.migrate().expect("migrate");
    Arc::new(store)
}

fn policy(store: Arc<AdminStore>) -> PolicyService {
    PolicyService::new(store, b"test-server-secret-32-bytes-minimum!!".to_vec()).expect("policy")
}

const NOW: &str = "2026-01-01T00:00:00.000Z";
const ABSOLUTE: &str = "2026-01-02T00:00:00.000Z";
const IDLE: &str = "2026-01-01T08:00:00.000Z";

fn session_input(org: &str, principal: &str, session_id: &str) -> NewLoginSession {
    NewLoginSession {
        organization_id: org.into(),
        session_id: session_id.into(),
        principal_id: principal.into(),
        auth_time: NOW.into(),
        issued_at: NOW.into(),
        absolute_expires_at: ABSOLUTE.into(),
        idle_expires_at: IDLE.into(),
        permission_version: 1,
        client_binding: "ua|client-1".into(),
        mode: LoginSessionMode::Cookie,
        native_secret_hash: None,
    }
}

fn connection_resource(org: &str, id: &str) -> ResourceRef {
    ResourceRef {
        organization_id: org.into(),
        resource_type: ResourceType::Connection,
        resource_id: id.into(),
    }
}

fn authorize_request(
    org: &str,
    principal: &str,
    resource: &ResourceRef,
    action: Action,
) -> AuthorizeRequest {
    AuthorizeRequest {
        organization_id: org.into(),
        principal_id: principal.into(),
        resource: resource.clone(),
        action,
    }
}

#[test]
fn cross_organization_resources_are_not_visible_before_any_query() {
    let store = store();
    let service = policy(store.clone());
    service
        .create_membership("org-a", "user-1", Role::OrgAdmin, "idp:u1")
        .expect("membership");

    // orgAdmin 对 org-b 的资源：组织边界先于一切 → NotVisible（404）。
    let decision = service
        .authorize(&authorize_request(
            "org-a",
            "user-1",
            &connection_resource("org-b", "c-1"),
            Action::Read,
        ))
        .expect("authorize");
    assert_eq!(decision, Decision::NotVisible);
}

#[test]
fn missing_or_disabled_membership_is_not_visible() {
    let store = store();
    let service = policy(store.clone());
    service
        .create_membership("org-a", "user-1", Role::OrgMember, "idp:u1")
        .expect("membership");

    service
        .set_membership_enabled("org-a", "user-1", false, RevokeReason::Admin)
        .expect("disable");

    let decision = service
        .authorize(&authorize_request(
            "org-a",
            "user-1",
            &connection_resource("org-a", "c-1"),
            Action::Read,
        ))
        .expect("authorize");
    assert_eq!(
        decision,
        Decision::NotVisible,
        "禁用 membership 的主体对任何资源都不可见（不变量兜底）"
    );
}

#[test]
fn acl_override_and_deny_precedence_hold_end_to_end() {
    let store = store();
    let service = policy(store.clone());
    service
        .create_membership("org-a", "member", Role::OrgMember, "idp:m")
        .expect("membership");
    let resource = connection_resource("org-a", "c-1");

    // 基线拒绝（orgMember 不可写）。
    assert_eq!(
        service
            .authorize(&authorize_request(
                "org-a",
                "member",
                &resource,
                Action::Write
            ))
            .expect("authorize"),
        Decision::Denied
    );
    // grant 越过基线缺口；版本随授权变更递增。
    let before = service.permission_version("org-a").expect("version");
    let change = service
        .grant_acl(
            "org-a",
            &resource,
            SubjectType::User,
            "member",
            Action::Write,
        )
        .expect("grant");
    assert_eq!(change.permission_version, before + 1);
    assert_eq!(
        service
            .authorize(&authorize_request(
                "org-a",
                "member",
                &resource,
                Action::Write
            ))
            .expect("authorize"),
        Decision::Allowed
    );
    // deny 压过 grant（§6.1 第 2 步）。
    service
        .deny_acl(
            "org-a",
            &resource,
            SubjectType::User,
            "member",
            Action::Write,
        )
        .expect("deny");
    assert_eq!(
        service
            .authorize(&authorize_request(
                "org-a",
                "member",
                &resource,
                Action::Write
            ))
            .expect("authorize"),
        Decision::Denied
    );
    // revoke 回到基线拒绝（先移除 grant 是撤销传播的合法路径）。
    service
        .revoke_acl(
            "org-a",
            &resource,
            SubjectType::User,
            "member",
            Action::Write,
        )
        .expect("revoke");
    assert_eq!(
        service
            .authorize(&authorize_request(
                "org-a",
                "member",
                &resource,
                Action::Write
            ))
            .expect("authorize"),
        Decision::Denied
    );
}

#[test]
fn organization_level_action_denied_maps_for_the_403_branch() {
    let store = store();
    let service = policy(store.clone());
    service
        .create_membership("org-a", "member", Role::OrgMember, "idp:m")
        .expect("membership");
    service
        .create_membership("org-a", "admin", Role::OrgAdmin, "idp:a")
        .expect("membership");

    let org_level = ResourceRef::organization_level("org-a", ResourceType::Connection);
    // 组织级动作：orgAdmin 允许（403 分支的 Allowed 侧）。
    assert_eq!(
        service
            .authorize(&authorize_request(
                "org-a",
                "admin",
                &org_level,
                Action::Admin
            ))
            .expect("authorize"),
        Decision::Allowed
    );
    // 组织级动作：orgMember 拒绝 → host 映射 403（资源 id 为空串）。
    assert_eq!(
        service
            .authorize(&authorize_request(
                "org-a",
                "member",
                &org_level,
                Action::Admin
            ))
            .expect("authorize"),
        Decision::Denied
    );
    assert!(org_level.is_organization_level());
}

/// §6.3 的可执行形式：禁用 membership 与撤销全部会话、递增版本
/// 同事务——中途失败不留下半套变更。
#[test]
fn membership_disable_revokes_sessions_and_bumps_the_version_in_one_transaction() {
    let store = store();
    let service = policy(store.clone());
    service
        .create_membership("org-a", "user-1", Role::OrgMember, "idp:u1")
        .expect("membership");
    let sessions = LoginSessions::new(store.clone());
    sessions
        .create(session_input("org-a", "user-1", "s-1"))
        .expect("session 1");
    sessions
        .create(session_input("org-a", "user-1", "s-2"))
        .expect("session 2");

    let before = service.permission_version("org-a").expect("version");
    let change = service
        .set_membership_enabled("org-a", "user-1", false, RevokeReason::PermissionRevoked)
        .expect("disable");
    assert_eq!(change.permission_version, before + 1);
    assert_eq!(change.revoked_sessions, 2);

    // 撤销立即可见：下一个入站请求必 401（§4.5 的撤销语义保证）。
    assert_eq!(
        sessions.validate("s-1", Timestamp::new(NOW), 3600),
        Err(ValidateFailure::Rejected(SessionRejection::Revoked(
            RevokeReason::PermissionRevoked
        ))),
    );
    assert!(matches!(
        sessions.validate("s-2", Timestamp::new(NOW), 3600),
        Err(ValidateFailure::Rejected(_))
    ));

    // 权限版本快照语义：旧会话行上的快照（1）已落后于当前版本（2），
    // 排队执行派发前比对即拒绝（§6.3 的 CM-39 路径，比对在派发层）。
    assert_eq!(
        service.permission_version("org-a").expect("version"),
        before + 1
    );
}

/// §6.2：隔离键对每个输入分量都敏感、对同输入确定。
#[test]
fn policy_isolation_key_is_deterministic_and_input_sensitive() {
    let store = store();
    let service = policy(store);

    let base = service
        .policy_isolation_key("org-a", "user-1", 3, 7, false)
        .expect("key");
    assert_eq!(
        base,
        service
            .policy_isolation_key("org-a", "user-1", 3, 7, false)
            .expect("key"),
        "same inputs → same partition key"
    );
    for variant in [
        service
            .policy_isolation_key("org-b", "user-1", 3, 7, false)
            .expect("key"),
        service
            .policy_isolation_key("org-a", "user-2", 3, 7, false)
            .expect("key"),
        service
            .policy_isolation_key("org-a", "user-1", 4, 7, false)
            .expect("key"),
        service
            .policy_isolation_key("org-a", "user-1", 3, 8, false)
            .expect("key"),
        service
            .policy_isolation_key("org-a", "user-1", 3, 7, true)
            .expect("key"),
    ] {
        assert_ne!(base, variant, "every input component must change the key");
    }
    // base64url 字母表（无 +/、无填充）。
    assert!(
        base.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
        "key must be base64url: {base}"
    );
    assert_eq!(
        base.len(),
        43,
        "HMAC-SHA256 → 32 bytes → 43 base64url chars"
    );
}

#[test]
fn an_empty_server_secret_is_rejected_at_construction() {
    let error = PolicyService::new(store(), Vec::new()).expect_err("empty secret");
    assert!(error
        .to_string()
        .contains("server_secret must not be empty"));
}
