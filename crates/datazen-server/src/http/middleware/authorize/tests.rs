use super::*;
use axum::http::StatusCode;

/// 路径解析：已登记形状精确匹配；子动作、空 id、未登记集合都不求值。
#[test]
fn path_parsing_covers_only_registered_shapes() {
    assert_eq!(
        resource_ref_from_path("/api/v1/connections/c-1"),
        Some((ResourceType::Connection, "c-1".into()))
    );
    // 子动作不归本层。
    assert_eq!(resource_ref_from_path("/api/v1/connections/c-1/sub"), None);
    // 空 id（尾斜杠）不算寻址。
    assert_eq!(resource_ref_from_path("/api/v1/connections/"), None);
    // 集合类路由不在此求值。
    assert_eq!(resource_ref_from_path("/api/v1/connections"), None);
    // 未登记的集合（session/job/… 随各自切片）。
    assert_eq!(resource_ref_from_path("/api/v1/sessions/s-1"), None);
    assert_eq!(resource_ref_from_path("/api/v1/events/stream-1"), None);
    // execution 两段形状已登记（W8 刀1对账）：Read 走 L6 求值。
    assert_eq!(
        resource_ref_from_path("/api/v1/executions/exe-1"),
        Some((ResourceType::Execution, "exe-1".into()))
    );
    // 取消子动作（三段）与集合级不入本层。
    assert_eq!(
        resource_ref_from_path("/api/v1/executions/exe-1/cancel"),
        None
    );
    assert_eq!(resource_ref_from_path("/api/v1/executions"), None);
}

/// 方法映射：读/写二值；POST 子动作留给域切片。
#[test]
fn method_mapping_is_read_or_write_only() {
    assert_eq!(action_for_method(&Method::GET), Some(Action::Read));
    assert_eq!(action_for_method(&Method::HEAD), Some(Action::Read));
    assert_eq!(action_for_method(&Method::PATCH), Some(Action::Write));
    assert_eq!(action_for_method(&Method::DELETE), Some(Action::Write));
    assert_eq!(action_for_method(&Method::POST), None);
    assert_eq!(action_for_method(&Method::PUT), None);
}

/// §7.1 的固定 404 文案：不含资源信息。
#[test]
fn the_not_found_message_leaks_nothing_about_the_resource() {
    assert!(!NOT_VISIBLE_MESSAGE.contains("connection"));
    assert!(!NOT_VISIBLE_MESSAGE.contains("org"));
    assert!(!NOT_VISIBLE_MESSAGE.contains("id"));
}

/// 404 的 wire 形状：`NotFound` → 404（§9.2 映射表）。
#[test]
fn the_not_found_response_is_a_404() {
    let response = not_found(Some(RequestId::new("req-9")));
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}
