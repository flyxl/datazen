use super::*;
use crate::http::middleware::{auth_exempt, session_cookie, under_api};
use datazen::shared::id::Timestamp;

/// INV-S1 的形状钉子：扩展里的身份字段取自会话行，请求体的同名字段
/// 永不参与（本类型没有任何「来自请求」的构造路径）。
#[test]
fn authenticated_session_carries_row_facts_not_request_facts() {
    let session = AuthenticatedSession {
        organization_id: "org-a".into(),
        principal_id: "user-1".into(),
        session_id: "s-1".into(),
        permission_version: 3,
        token_epoch: 1,
        auth_mode: LoginSessionMode::Cookie,
    };
    assert_eq!(session.organization_id, "org-a");
    assert_eq!(session.principal_id, "user-1");
    assert_eq!(session.permission_version, 3);
    assert_eq!(session.token_epoch, 1);
    assert_eq!(session.auth_mode, LoginSessionMode::Cookie);
    let _ = Timestamp::new("2026-01-01T00:00:00.000Z");
}

/// cookie 解析：`__Host-` 名精确匹配、分号与空白容忍、前缀相似不误报。
#[test]
fn cookie_parsing_matches_the_host_prefixed_name_exactly() {
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::COOKIE,
        axum::http::HeaderValue::from_static(
            "__Host-dz_other= decoy; __Host-dz_session=s-42; other=1",
        ),
    );
    assert_eq!(
        session_cookie(&headers, SESSION_COOKIE).as_deref(),
        Some("s-42")
    );
    assert_eq!(session_cookie(&headers, "__Host-dz_none"), None);
    assert_eq!(session_cookie(&headers, "__Host-dz_session_extra"), None);
}

/// 豁免判定：探针路径只到 L0，auth 前缀部分豁免（§3.3）。
#[test]
fn path_gates_match_the_early_rejection_table() {
    assert!(!under_api("/healthz"));
    assert!(!under_api("/readyz"));
    assert!(under_api("/api/v1/connections"));
    assert!(under_api("/api/v1"));
    assert!(!under_api("/apiv1/connections"), "前缀必须含斜杠边界");
    assert!(auth_exempt("/api/v1/auth/login"));
    assert!(auth_exempt("/api/v1/auth/desktop/start"));
    assert!(!auth_exempt("/api/v1/connections"));
    assert!(!auth_exempt("/api/v1/authentication"), "路径段必须完整匹配");
}

/// 401 的 wire 形状：`Unauthenticated` → 401（§9.2 映射表的落地）。
#[test]
fn the_unauthenticated_response_is_a_401() {
    let response = unauthenticated(Some(RequestId::new("req-9")));
    assert_eq!(response.status(), axum::http::StatusCode::UNAUTHORIZED);
}
