use super::*;
use std::sync::Arc;

fn store() -> Arc<AdminStore> {
    let store = AdminStore::open_in_memory().expect("in-memory store");
    store.migrate().expect("migrations apply");
    Arc::new(store)
}

fn claims(nonce: Option<&str>, azp: Option<&str>, aud: serde_json::Value) -> IdTokenClaims {
    IdTokenClaims {
        iss: "https://idp.example".into(),
        sub: "idp-sub-1".into(),
        aud,
        exp: 1_800_000_000,
        iat: Some(1_700_000_000),
        nonce: nonce.map(str::to_owned),
        azp: azp.map(str::to_owned),
        auth_time: None,
    }
}

#[test]
fn nonce_azp_and_subject_checks_reject_mismatches() {
    let good = claims(
        Some("n-1"),
        Some("datazen-web"),
        serde_json::Value::String("datazen-web".into()),
    );
    assert_eq!(
        verify_nonce_azp_subject_and_iat(&good, "n-1", "datazen-web", 1_700_000_000, 60),
        Ok(())
    );
    // nonce 不匹配 / 缺失。
    assert_eq!(
        verify_nonce_azp_subject_and_iat(&good, "n-2", "datazen-web", 1_700_000_000, 60),
        Err(ClaimsRejection::NonceMismatch)
    );
    let no_nonce = claims(
        None,
        Some("datazen-web"),
        serde_json::Value::String("datazen-web".into()),
    );
    assert_eq!(
        verify_nonce_azp_subject_and_iat(&no_nonce, "n-1", "datazen-web", 1_700_000_000, 60),
        Err(ClaimsRejection::NonceMismatch)
    );
    // azp 与 client id 不一致。
    let wrong_azp = claims(
        Some("n-1"),
        Some("other-client"),
        serde_json::Value::String("datazen-web".into()),
    );
    assert_eq!(
        verify_nonce_azp_subject_and_iat(&wrong_azp, "n-1", "datazen-web", 1_700_000_000, 60),
        Err(ClaimsRejection::AudienceMismatch)
    );
    // sub 为空。
    let mut no_sub = good.clone();
    no_sub.sub = "   ".into();
    assert_eq!(
        verify_nonce_azp_subject_and_iat(&no_sub, "n-1", "datazen-web", 1_700_000_000, 60),
        Err(ClaimsRejection::MissingSubject)
    );
}

#[test]
fn multi_audience_requires_an_azp_equal_to_the_client_id() {
    let multi = claims(
        Some("n-1"),
        Some("datazen-web"),
        serde_json::json!(["datazen-web", "other-party"]),
    );
    assert_eq!(
        verify_nonce_azp_subject_and_iat(&multi, "n-1", "datazen-web", 1_700_000_000, 60),
        Ok(())
    );
    // 多 audience 缺 azp → 拒绝（§4.2 azp 行）。
    let multi_no_azp = claims(
        Some("n-1"),
        None,
        serde_json::json!(["datazen-web", "other-party"]),
    );
    assert_eq!(
        verify_nonce_azp_subject_and_iat(&multi_no_azp, "n-1", "datazen-web", 1_700_000_000, 60),
        Err(ClaimsRejection::AudienceMismatch)
    );
    // 多 audience 但 azp 指向别家 → 拒绝。
    let multi_wrong_azp = claims(
        Some("n-1"),
        Some("other-party"),
        serde_json::json!(["datazen-web", "other-party"]),
    );
    assert_eq!(
        verify_nonce_azp_subject_and_iat(&multi_wrong_azp, "n-1", "datazen-web", 1_700_000_000, 60),
        Err(ClaimsRejection::AudienceMismatch)
    );
}

#[test]
fn an_iat_beyond_the_leeway_in_the_future_is_rejected() {
    let mut claims = claims(
        Some("n-1"),
        Some("datazen-web"),
        serde_json::Value::String("datazen-web".into()),
    );
    claims.iat = Some(1_700_000_061);
    // now=1_700_000_000，容差 60 → iat 恰好越界 1 秒。
    assert_eq!(
        verify_nonce_azp_subject_and_iat(&claims, "n-1", "datazen-web", 1_700_000_000, 60),
        Err(ClaimsRejection::IssuedInFuture)
    );
    claims.iat = Some(1_700_000_060);
    assert_eq!(
        verify_nonce_azp_subject_and_iat(&claims, "n-1", "datazen-web", 1_700_000_000, 60),
        Ok(()),
        "容差边界内（含）必须通过"
    );
    claims.iat = None;
    assert_eq!(
        verify_nonce_azp_subject_and_iat(&claims, "n-1", "datazen-web", 1_700_000_000, 60),
        Ok(()),
        "iat 缺失合法（OIDC Core 可选）"
    );
}

#[test]
fn membership_mapping_resolves_enabled_rows_only() {
    let store = store();
    let policy = crate::policy::PolicyService::new(
        store.clone(),
        b"test-server-secret-32-bytes-minimum!!".to_vec(),
    )
    .expect("policy");
    policy
        .create_membership("org-a", "user-1", Role::OrgMember, "idp-sub-1")
        .expect("membership");
    policy
        .create_membership("org-a", "user-2", Role::OrgAdmin, "idp-sub-2")
        .expect("membership");
    policy
        .set_membership_enabled(
            "org-a",
            "user-2",
            false,
            crate::storage::login_sessions::RevokeReason::Admin,
        )
        .expect("disable");

    // 启用行 → principalId + 角色。
    let resolved = resolve_membership(&store, "org-a", "idp-sub-1")
        .expect("query")
        .expect("resolved");
    assert_eq!(resolved.principal_id, "user-1");
    assert_eq!(resolved.role, Role::OrgMember);
    assert_eq!(resolved.organization_id, "org-a");
    // 禁用行 → None（§4.2：不在登录时隐式开户）。
    assert_eq!(
        resolve_membership(&store, "org-a", "idp-sub-2").expect("query"),
        None
    );
    // 未登记 subject → None。
    assert_eq!(
        resolve_membership(&store, "org-a", "idp-sub-ghost").expect("query"),
        None
    );
    // 跨组织查询不命中（组织隔离）。
    assert_eq!(
        resolve_membership(&store, "org-b", "idp-sub-1").expect("query"),
        None
    );
    // 空 subject → None（不触碰存储语义）。
    assert_eq!(
        resolve_membership(&store, "org-a", "  ").expect("query"),
        None
    );
}

#[test]
fn audience_values_normalize_the_string_and_array_wire_forms() {
    let single = claims(None, None, serde_json::Value::String("a".into()));
    assert_eq!(single.audience_values(), vec!["a"]);
    let multi = claims(None, None, serde_json::json!(["a", "b"]));
    assert_eq!(multi.audience_values(), vec!["a", "b"]);
    let weird = claims(None, None, serde_json::json!(1));
    assert!(weird.audience_values().is_empty());
}

#[test]
fn user_agent_digest_is_stable_hex_and_never_blank() {
    let first = user_agent_digest(Some("Mozilla/5.0"));
    let again = user_agent_digest(Some("Mozilla/5.0"));
    assert_eq!(first, again, "同 UA 的摘要必须稳定");
    assert!(first.starts_with("ua:") && first.ends_with("|web-v1"));
    assert_ne!(first, user_agent_digest(Some("Other/1.0")));
    assert_eq!(
        user_agent_digest(None),
        user_agent_digest(Some("")),
        "缺头与空串同形（摘要仍非空）"
    );
}
