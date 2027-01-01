use super::*;
use axum::body::Body;
use axum::routing::{get, post};
use axum::Router;
use std::sync::Mutex as StdMutex;
use tower::ServiceExt;

/// 假时钟（测试驱动补充曲线；advance 只进不退）。
#[derive(Clone, Default)]
struct FakeClock(Arc<StdMutex<f64>>);

impl FakeClock {
    fn advance(&self, secs: f64) {
        *self.0.lock().unwrap() += secs;
    }
}

impl RateClock for FakeClock {
    fn now_secs(&self) -> f64 {
        *self.0.lock().unwrap()
    }
}

fn params(capacity: u64, refill: f64) -> BucketParams {
    BucketParams {
        capacity,
        refill_per_second: refill,
    }
}

fn config(default: BucketParams, strict: BucketParams) -> RateLimitConfig {
    RateLimitConfig {
        default,
        strict,
        max_entries: 1_024,
    }
}

fn limiter(clock: FakeClock, default: BucketParams, strict: BucketParams) -> RateLimiter {
    RateLimiter::new(config(default, strict), Arc::new(clock)).expect("limiter")
}

fn app_with(state: RateLimitState) -> Router {
    Router::new()
        .route("/api/v1/ping", get(|| async { "ok" }))
        .route("/healthz", get(|| async { "ok" }))
        .route("/api/v1/auth/login", get(|| async { "ok" }))
        .route("/api/v1/submission-tokens", post(|| async { "ok" }))
        .route("/api/v1/sessions", post(|| async { "ok" }))
        .route("/api/v1/executions/{id}/cancel", post(|| async { "ok" }))
        // W8 刀4（t15）：wapp 资产静态面前缀——本套件只钉 L5 判定，
        // 不装真静态面（那是 tests/wapps_static_routes.rs 的职责）。
        .route("/wapps/{*rest}", get(|| async { "ok" }))
        .layer(axum::middleware::from_fn_with_state(state, guard))
}

async fn send(app: &Router, uri: &str) -> Response {
    app.clone()
        .oneshot(
            Request::builder()
                .uri(uri)
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("infallible")
}

async fn send_post(app: &Router, uri: &str) -> Response {
    app.clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(uri)
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("infallible")
}

async fn send_with_principal(app: &Router, uri: &str, principal: &str) -> Response {
    let mut request = Request::builder()
        .uri(uri)
        .body(Body::empty())
        .expect("request");
    request.extensions_mut().insert(AuthenticatedSession {
        organization_id: "org-a".into(),
        principal_id: principal.into(),
        session_id: "sid".into(),
        permission_version: 1,
        token_epoch: 1,
        auth_mode: crate::storage::login_sessions::LoginSessionMode::Cookie,
    });
    app.clone().oneshot(request).await.expect("infallible")
}

async fn send_with_ip(app: &Router, uri: &str, ip: &str) -> Response {
    let mut request = Request::builder()
        .uri(uri)
        .body(Body::empty())
        .expect("request");
    let addr: std::net::SocketAddr = format!("{ip}:44444").parse().expect("addr");
    request.extensions_mut().insert(ConnectInfo(addr));
    app.clone().oneshot(request).await.expect("infallible")
}

#[tokio::test]
async fn burst_beyond_capacity_returns_429() {
    let clock = FakeClock::default();
    let state = RateLimitState {
        limiter: Arc::new(limiter(clock.clone(), params(2, 0.001), params(2, 0.001))),
    };
    let app = app_with(state);
    assert_eq!(send(&app, "/api/v1/ping").await.status(), 200);
    assert_eq!(
        send(&app, "/api/v1/ping").await.status(),
        200,
        "突发吃满容量"
    );
    assert_eq!(
        send(&app, "/api/v1/ping").await.status(),
        429,
        "第 3 发超限"
    );
    // 补充速率极低且时钟未动：立刻重试仍是 429。
    assert_eq!(send(&app, "/api/v1/ping").await.status(), 429);
}

#[tokio::test]
async fn rejected_responses_carry_retry_after_and_the_api_error_body() {
    let clock = FakeClock::default();
    let state = RateLimitState {
        limiter: Arc::new(limiter(clock.clone(), params(1, 0.5), params(1, 0.5))),
    };
    let app = app_with(state);
    assert_eq!(send(&app, "/api/v1/ping").await.status(), 200);
    let rejected = send(&app, "/api/v1/ping").await;
    assert_eq!(rejected.status(), 429);
    let retry_after = rejected
        .headers()
        .get(header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .expect("Retry-After must exist (§9.2 429 行)")
        .to_string();
    let seconds: u64 = retry_after.parse().expect("integer seconds");
    assert!(
        seconds >= 1,
        "Retry-After 下限 1 秒（0 秒会诱发忙等）: {retry_after}"
    );
    // 2 枚余量的缺口 / 0.5 每秒 = 2 秒。
    assert_eq!(seconds, 2);
    let body = axum::body::to_bytes(rejected.into_body(), 64 * 1024)
        .await
        .expect("body");
    let parsed: serde_json::Value = serde_json::from_slice(&body).expect("ApiError JSON");
    assert_eq!(parsed["code"], "rateLimited");
    assert_eq!(parsed["retryDisposition"], "never");
    assert!(parsed["message"].is_string());
}

#[tokio::test]
async fn tokens_refill_over_the_injected_clock_and_cap_at_capacity() {
    let clock = FakeClock::default();
    let state = RateLimitState {
        limiter: Arc::new(limiter(clock.clone(), params(2, 1.0), params(2, 1.0))),
    };
    let app = app_with(state);
    assert_eq!(send(&app, "/api/v1/ping").await.status(), 200);
    assert_eq!(send(&app, "/api/v1/ping").await.status(), 200);
    assert_eq!(send(&app, "/api/v1/ping").await.status(), 429);
    clock.advance(1.0); // +1 枚令牌（速率 1/秒）
    assert_eq!(send(&app, "/api/v1/ping").await.status(), 200);
    assert_eq!(send(&app, "/api/v1/ping").await.status(), 429);
    clock.advance(60.0); // 长闲期：补充封顶在容量（2），不是无限累积
    assert_eq!(send(&app, "/api/v1/ping").await.status(), 200);
    assert_eq!(send(&app, "/api/v1/ping").await.status(), 200);
    assert_eq!(send(&app, "/api/v1/ping").await.status(), 429);
}

#[tokio::test]
async fn principals_get_isolated_buckets() {
    let clock = FakeClock::default();
    let state = RateLimitState {
        limiter: Arc::new(limiter(clock.clone(), params(1, 0.001), params(1, 0.001))),
    };
    let app = app_with(state);
    // user-1 打满自己的桶。
    assert_eq!(
        send_with_principal(&app, "/api/v1/ping", "user-1")
            .await
            .status(),
        200
    );
    assert_eq!(
        send_with_principal(&app, "/api/v1/ping", "user-1")
            .await
            .status(),
        429
    );
    // user-2 的桶独立（§9.1：按 principal 限流，不连坐）。
    assert_eq!(
        send_with_principal(&app, "/api/v1/ping", "user-2")
            .await
            .status(),
        200
    );
    assert_eq!(
        send_with_principal(&app, "/api/v1/ping", "user-2")
            .await
            .status(),
        429
    );
}

#[tokio::test]
async fn unauthenticated_requests_fall_back_to_client_ip_keys() {
    let clock = FakeClock::default();
    let state = RateLimitState {
        limiter: Arc::new(limiter(clock.clone(), params(1, 0.001), params(1, 0.001))),
    };
    let app = app_with(state);
    assert_eq!(
        send_with_ip(&app, "/api/v1/auth/login", "203.0.113.7")
            .await
            .status(),
        200
    );
    assert_eq!(
        send_with_ip(&app, "/api/v1/auth/login", "203.0.113.7")
            .await
            .status(),
        429,
        "同 IP 的未认证请求共用一个桶"
    );
    assert_eq!(
        send_with_ip(&app, "/api/v1/auth/login", "203.0.113.8")
            .await
            .status(),
        200,
        "另一 IP 独立"
    );
    // 无 ConnectInfo 的驱动归并进 unattributed 桶（显式可预期，不 panic）。
    assert_eq!(send(&app, "/api/v1/auth/login").await.status(), 200);
}

#[tokio::test]
async fn strict_routes_use_the_strict_bucket() {
    let clock = FakeClock::default();
    let state = RateLimitState {
        limiter: Arc::new(limiter(
            clock.clone(),
            params(10, 0.001), // 默认档宽松
            params(1, 0.001),  // 严格档紧
        )),
    };
    let app = app_with(state);
    // 严格档路径（契约 §6.2 的令牌签发）只放 1 发。
    assert_eq!(
        send_post(&app, "/api/v1/submission-tokens").await.status(),
        200
    );
    assert_eq!(
        send_post(&app, "/api/v1/submission-tokens").await.status(),
        429
    );
    // 开会话同属严格档。
    assert_eq!(send_post(&app, "/api/v1/sessions").await.status(), 429);
    // 默认档路径不受严格档余量影响。
    assert_eq!(send(&app, "/api/v1/ping").await.status(), 200);
    // 取消族后缀（§5.2 的 POST /cancel 语义）进严格档。
    assert_eq!(
        send_post(&app, "/api/v1/executions/ex-1/cancel")
            .await
            .status(),
        429
    );
}

#[tokio::test]
async fn non_api_paths_are_not_limited() {
    let clock = FakeClock::default();
    let state = RateLimitState {
        limiter: Arc::new(limiter(clock.clone(), params(1, 0.001), params(1, 0.001))),
    };
    let app = app_with(state);
    // §3.3：/healthz 只到 L0——探针不限流。
    assert_eq!(send(&app, "/healthz").await.status(), 200);
    assert_eq!(send(&app, "/healthz").await.status(), 200);
    assert_eq!(send(&app, "/healthz").await.status(), 200);
}

/// W8 刀4（t15，设计档 §6.3/§9.2）：`/wapps/` 前缀进 L5 默认档；
/// `/healthz` 依旧只到 L0；无 ConnectInfo 扩展的请求归并
/// "unattributed" 桶（显式可预期行为，不 panic——装配点接线
/// `into_make_service_with_connect_info` 后按 IP 分桶）。
#[tokio::test]
async fn wapps_static_paths_consume_the_default_bucket() {
    let clock = FakeClock::default();
    // 默认档容量 1、严格档容量 2：断言第二发 429 即钉死 `/wapps/`
    // 消耗的是**默认档**桶（若误入严格档，第二发仍 200）。
    let state = RateLimitState {
        limiter: Arc::new(limiter(clock.clone(), params(1, 0.001), params(2, 0.001))),
    };
    let app = app_with(state);
    // `/wapps/` 前缀消耗默认档桶：第一发放行，第二发超限。
    assert_eq!(
        send_with_ip(&app, "/wapps/acme.bill-audit/index.html", "203.0.113.7")
            .await
            .status(),
        200
    );
    assert_eq!(
        send_with_ip(&app, "/wapps/acme.bill-audit/main.js", "203.0.113.7")
            .await
            .status(),
        429,
        "同 IP 的第二发吃满默认档桶（容量 1）"
    );
    // 无 ConnectInfo 的驱动归并 "unattributed" 桶：与 IP 桶分立。
    assert_eq!(
        send(&app, "/wapps/acme.bill-audit/app.css").await.status(),
        200
    );
    assert_eq!(
        send(&app, "/wapps/acme.bill-audit/icon.svg").await.status(),
        429,
        "归并桶共享：第二发同样吃满"
    );
    // `/healthz` 依旧只到 L0——探针不消耗任何桶。
    assert_eq!(send(&app, "/healthz").await.status(), 200);
    assert_eq!(send(&app, "/healthz").await.status(), 200);
}

#[tokio::test]
async fn the_bucket_table_evicts_the_least_recently_active_entry_at_capacity() {
    let clock = FakeClock::default();
    let mut config = config(params(1, 0.001), params(1, 0.001));
    config.max_entries = 1;
    let state = RateLimitState {
        limiter: Arc::new(RateLimiter::new(config, Arc::new(clock.clone())).expect("limiter")),
    };
    let app = app_with(state);
    // 两个 principal 争 1 个槽：旧桶被逐出，新桶可用——表长不越界。
    assert_eq!(
        send_with_principal(&app, "/api/v1/ping", "user-1")
            .await
            .status(),
        200
    );
    assert_eq!(
        send_with_principal(&app, "/api/v1/ping", "user-2")
            .await
            .status(),
        200
    );
    // user-1 的桶已被逐出 → 重新从满桶开始（再放 1 发）。
    assert_eq!(
        send_with_principal(&app, "/api/v1/ping", "user-1")
            .await
            .status(),
        200
    );
    assert_eq!(
        send_with_principal(&app, "/api/v1/ping", "user-1")
            .await
            .status(),
        429
    );
}

#[test]
fn limiter_construction_rejects_invalid_params() {
    let clock: Arc<dyn RateClock> = Arc::new(FakeClock::default());
    assert!(RateLimiter::new(config(params(0, 1.0), params(1, 1.0)), clock.clone()).is_err());
    assert!(RateLimiter::new(config(params(1, 0.0), params(1, 1.0)), clock.clone()).is_err());
    assert!(RateLimiter::new(config(params(1, f64::NAN), params(1, 1.0)), clock.clone()).is_err());
    let mut broken = config(params(1, 1.0), params(1, 1.0));
    broken.max_entries = 0;
    assert!(RateLimiter::new(broken, clock).is_err());
}

#[test]
fn classify_pins_the_documented_strict_set() {
    // §9.1 严格档清单的现行可判定子集（契约 §6 已列路由）。
    assert_eq!(
        RateLimiter::classify(&Method::POST, "/api/v1/submission-tokens"),
        RouteClass::Strict
    );
    assert_eq!(
        RateLimiter::classify(&Method::POST, "/api/v1/sessions"),
        RouteClass::Strict
    );
    assert_eq!(
        RateLimiter::classify(&Method::POST, "/api/v1/connection-probes"),
        RouteClass::Strict
    );
    assert_eq!(
        RateLimiter::classify(&Method::POST, "/api/v1/executions/ex-1/cancel"),
        RouteClass::Strict
    );
    // W8 刀1对账：执行域提交路径（契约 §6.10 补行）。
    assert_eq!(
        RateLimiter::classify(&Method::POST, "/api/v1/executions"),
        RouteClass::Strict
    );
    assert_eq!(
        RateLimiter::classify(&Method::POST, "/api/v1/sessions/sess-1/executions"),
        RouteClass::Strict
    );
    assert_eq!(
        RateLimiter::classify(&Method::POST, "/api/v1/ai-host/execute-target"),
        RouteClass::Strict
    );
    // 过渡域 driver-gateway 的提交执行同词尾同语义。
    assert_eq!(
        RateLimiter::classify(&Method::POST, "/api/v1/driver-gateway/executions"),
        RouteClass::Strict
    );
    // 流式命令不是提交执行词尾（`-` 前缀不匹配 `/executions`）。
    assert_eq!(
        RateLimiter::classify(&Method::POST, "/api/v1/driver-gateway/stream-executions"),
        RouteClass::Default
    );
    // W8 刀3d：dashboard widget 手工执行受理面（契约 §6.15）。
    assert_eq!(
        RateLimiter::classify(&Method::POST, "/api/v1/dashboards/dash-1/widgets/w-1/run"),
        RouteClass::Strict
    );
    // 读、集合类与其他方法 → 默认档。
    assert_eq!(
        RateLimiter::classify(&Method::GET, "/api/v1/submission-tokens"),
        RouteClass::Default
    );
    assert_eq!(
        RateLimiter::classify(&Method::GET, "/api/v1/connections"),
        RouteClass::Default
    );
    assert_eq!(
        RateLimiter::classify(&Method::POST, "/api/v1/auth/login"),
        RouteClass::Default
    );
    // 组件创建/授权面不是执行受理（默认档——保存类操作）。
    assert_eq!(
        RateLimiter::classify(&Method::POST, "/api/v1/dashboards/dash-1/widgets/from-sql"),
        RouteClass::Default
    );
    assert_eq!(
        RateLimiter::classify(
            &Method::POST,
            "/api/v1/dashboards/dash-1/widgets/w-1/schedule-grant"
        ),
        RouteClass::Default
    );
}
