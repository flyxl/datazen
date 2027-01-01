use super::*;
use axum::body::to_bytes;

async fn wire(error: TableEditingError) -> (StatusCode, serde_json::Value) {
    let response = table_editing_error_response(error);
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("error body reads");
    let body: serde_json::Value =
        serde_json::from_slice(&bytes).expect("error body is the four-field wire shape");
    (status, body)
}

/// `Validation` → 400 `invalidArgument`（stalePlan / readOnly /
/// affectedMismatch 的桶；`grid.commit.*` 码前缀原样上 wire）。
#[tokio::test]
async fn validation_maps_to_400_invalid_argument() {
    let (status, body) = wire(TableEditingError::Validation(
        "grid.commit.stalePlan: Connection configuration changed; preview the changes again".into(),
    ))
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalidArgument");
    assert!(body["message"]
        .as_str()
        .expect("message")
        .contains("grid.commit.stalePlan"));
}

/// `NotFound` → 404 `notFound`（封闭码表的 404 行；`From<ApiError>` 的
/// NotFound 桶回投影）。
#[tokio::test]
async fn not_found_maps_to_404() {
    let (status, body) = wire(TableEditingError::NotFound(
        "session has been released".into(),
    ))
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "notFound");
}

/// `NotConfigured` / `Internal` / `Driver` / `Io` / `Json` → 503
/// `serviceUnavailable`（用例层故障不是调用方的输入错误）。
#[tokio::test]
async fn host_faults_map_to_503_service_unavailable() {
    for (status, body) in [
        wire(TableEditingError::NotConfigured(
            "Driver unavailable".into(),
        ))
        .await,
        wire(TableEditingError::Internal("quota gate failed".into())).await,
        wire(TableEditingError::Driver(
            datazen_driver_api::DriverError::Unsupported("no such command".into()),
        ))
        .await,
        wire(TableEditingError::Io(std::io::Error::other(
            "sink unavailable",
        )))
        .await,
        wire(TableEditingError::Json(
            serde_json::from_str::<serde_json::Value>("{").expect_err("malformed json"),
        ))
        .await,
    ] {
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
        assert_eq!(body["code"], "serviceUnavailable", "{body}");
    }
}
