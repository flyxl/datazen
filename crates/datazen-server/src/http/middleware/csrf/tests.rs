use super::*;

/// 适用范围钉子：安全方法不校验 CSRF（§5.2），写方法全部在内。
#[test]
fn only_unsafe_methods_are_csrf_gated() {
    assert!(is_safe(&Method::GET));
    assert!(is_safe(&Method::HEAD));
    assert!(is_safe(&Method::OPTIONS));
    assert!(is_safe(&Method::TRACE));
    assert!(!is_safe(&Method::POST));
    assert!(!is_safe(&Method::PUT));
    assert!(!is_safe(&Method::PATCH));
    assert!(!is_safe(&Method::DELETE));
}

/// 403 的 wire 形状：`PermissionDenied` → 403（§9.2 映射表）。
#[test]
fn the_forbidden_response_is_a_403() {
    let response = forbidden(Some(RequestId::new("req-9")));
    assert_eq!(response.status(), axum::http::StatusCode::FORBIDDEN);
}
