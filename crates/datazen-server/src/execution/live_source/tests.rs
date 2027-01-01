use super::*;
use crate::execution::budget::ServerBudgetCoordinator;
use crate::execution::budget_bridge::BudgetPortBridge;
use crate::execution::secret_provider::ServerSecretVault;
use crate::storage::{AdminStore, ServerConnections, ServerProfiles};
use datazen::connection::domain::profile::ProfileRepository as _;
use datazen::connection::dto::ProfileDraft;
use datazen::execution::application::budget::BudgetCoordinator;
use datazen::execution::runtime::connection::{
    ConfigRevision, DbSessionId, NamespaceTarget, OwnerRef,
};
use datazen::execution::runtime::registry::backend::{
    CancelHandleSink, CloseResource, CloseResourceOutcome, ExecuteOnResource, OpenResource,
    SessionBackend as _,
};
use datazen::shared::context::RequestContext;
use datazen::shared::id::{
    ClientInstanceId, ConnectionId as PublicConnectionId, OrganizationId, PrincipalId, RequestId,
};
use datazen_driver_api::capabilities;
use datazen_driver_api::mock_driver::{MockDriver, MockDriverOptions};
use datazen_driver_api::resource_adapter::LegacyResourceAdapter;
use datazen_driver_api::{DatabaseDriver, DatabaseDriverFactory, SslMode};

/// 把 [`MockDriver`] 连同 [`LegacyResourceAdapter`] 包成静态工厂
/// （`register_test_factory` 吃 `&'static dyn DatabaseDriverFactory`）。
struct WireMockFactory {
    driver_id: &'static str,
    driver: Arc<dyn DatabaseDriver>,
}

impl DatabaseDriverFactory for WireMockFactory {
    fn create(&self) -> Arc<dyn DatabaseDriver> {
        Arc::clone(&self.driver)
    }

    fn driver_id(&self) -> &'static str {
        self.driver_id
    }

    fn resource_provider(&self) -> Option<Arc<dyn datazen_driver_api::resource::ResourceProvider>> {
        let shape = datazen_driver_api::namespace::NamespaceShape {
            levels: vec![
                datazen_driver_api::namespace::NamespaceLevel::present(
                    datazen_driver_api::namespace::NamespaceLevelKind::Database,
                    false,
                ),
                datazen_driver_api::namespace::NamespaceLevel::absent(
                    datazen_driver_api::namespace::NamespaceLevelKind::Catalog,
                ),
                datazen_driver_api::namespace::NamespaceLevel::present(
                    datazen_driver_api::namespace::NamespaceLevelKind::Schema,
                    false,
                ),
            ],
            ..datazen_driver_api::namespace::NamespaceShape::default()
        };
        let mut caps = capabilities::CapabilitySet::default();
        caps.stateful_session = capabilities::Availability::Supported;
        caps.namespace_switch = capabilities::NamespaceSwitch::Unsupported;
        caps.context_observation = capabilities::ContextObservation::Full;
        caps.session_scoped_handles = capabilities::SessionScopedHandleSupport::Supported;
        caps.reset_for_reuse = capabilities::ResetForReuse::Unsupported;
        Some(Arc::new(LegacyResourceAdapter::new(
            Arc::clone(&self.driver),
            self.driver_id,
            "live-source-test",
            1,
            shape,
            caps,
        )))
    }
}

/// 四步适配器的最小装配（管理库行 + backend + 真资源一份）。
struct Fixture {
    _dir: std::path::PathBuf,
    _store: Arc<AdminStore>,
    backend: Arc<ServerDriverExecBackend>,
    budget: Arc<ServerBudgetCoordinator>,
    connections: Arc<ServerConnections>,
    registry: Arc<DriverRegistry>,
    _driver: Arc<MockDriver>,
    source: ServerLiveConnectionSource,
    scope: ConnectionScope,
    connection_id: String,
}

async fn fixture() -> Fixture {
    fixture_with_options(MockDriverOptions::default()).await
}

async fn fixture_with_options(options: MockDriverOptions) -> Fixture {
    let dir: std::path::PathBuf =
        std::env::temp_dir().join(format!("dz-live-source-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let store = Arc::new(AdminStore::open(&dir.join("admin.sqlite")).expect("file store"));
    store.migrate().expect("migrations apply v1..=v9");

    let ctx = RequestContext::new(
        OrganizationId::new("org-1"),
        PrincipalId::new("user-1"),
        None,
        ClientInstanceId::new("live-source-test"),
        RequestId::new("req-live-source"),
        None,
    );

    let registry = Arc::new(DriverRegistry::new());
    let driver = MockDriver::new("mockdb", options);
    registry
        .register_test_driver("mockdb", driver.clone())
        .await;
    registry
        .register_test_factory(
            "mockdb",
            Box::leak(Box::new(WireMockFactory {
                driver_id: "mockdb",
                driver: driver.clone(),
            })),
        )
        .await;

    let vault = Arc::new(
        ServerSecretVault::new(store.clone(), b"live-source-secret".to_vec())
            .expect("secret vault"),
    );
    let connections = Arc::new(ServerConnections::new(store.clone(), vault));
    let profiles = Arc::new(ServerProfiles::new(store.clone()));

    let record = profiles
        .create(
            &ctx,
            ProfileDraft::new("live-conn", "mockdb"),
            &datazen::shared::id::IdempotencyKey::new("idem-live-source-profile"),
        )
        .await
        .expect("profile create");
    let connection_id = record.connection_id.as_str().to_owned();
    let scope = ConnectionScope::new("org-1");
    connections
        .save(
            &scope,
            datazen_driver_api::ConnectionConfig {
                id: connection_id.clone(),
                name: "live conn".into(),
                database_type: "mockdb".into(),
                host: Some("localhost".into()),
                port: Some(1),
                database: Some("app".into()),
                schema: None,
                username: None,
                password: None,
                ssl_mode: SslMode::Disable,
                connection_timeout: 30,
                max_pool_size: 10,
                ssh_tunnel: None,
                tunnel_kind: None,
                tunnel_id: None,
                http_proxy_tunnel: None,
                websocket_tunnel: None,
                color_tag: None,
                group: None,
                last_connected_at: None,
                server_version: None,
                options: None,
                read_only: false,
                pinned: false,
            },
        )
        .await
        .expect("connection config saved");

    let budget = Arc::new(ServerBudgetCoordinator::new(
        8,
        10_000,
        OrganizationId::new("org-1"),
    ));
    let backend = Arc::new(ServerDriverExecBackend::new(
        registry.clone(),
        connections.clone(),
        profiles,
        scope.clone(),
        Arc::new(BudgetPortBridge::new(
            budget.clone(),
            OrganizationId::new("org-1"),
        )),
        None,
    ));

    let source = ServerLiveConnectionSource::new(
        backend.clone(),
        connections.clone(),
        registry.clone(),
        scope.clone(),
    );

    Fixture {
        _dir: dir,
        _store: store,
        backend,
        budget,
        connections,
        registry,
        _driver: driver,
        source,
        scope,
        connection_id,
    }
}

/// 经 `backend.open` 开一份真物理资源（同帧写入 `by_session` 反向索引）。
async fn open_resource_for(fx: &Fixture, db_session_id: &str, epoch: u64) -> String {
    fx.backend
        .open(OpenResource {
            connection_id: PublicConnectionId::new(fx.connection_id.clone()),
            config_revision: ConfigRevision(1),
            owner: OwnerRef::Editor {
                organization_id: OrganizationId::new("org-1"),
                principal_id: PrincipalId::new("user-1"),
                connection_id: PublicConnectionId::new(fx.connection_id.clone()),
                client_instance_id: ClientInstanceId::new("live-source-test"),
                editor_session_id: datazen::shared::id::EditorSessionId::new("editor-1"),
            },
            initial_target: NamespaceTarget {
                database: "app".into(),
                catalog: String::new(),
                schema: String::new(),
                path: String::new(),
            },
            runtime_epoch: epoch,
            db_session_id: DbSessionId::new(db_session_id),
        })
        .await
        .expect("resource opens through the real backend")
        .resource_id
}

fn request(db_session_id: &str, epoch: u64, connection_id: &str) -> LiveConnectionRequest {
    LiveConnectionRequest {
        handle: datazen::execution::runtime::connection::SessionHandle {
            db_session_id: DbSessionId::new(db_session_id),
            runtime_epoch: datazen::execution::runtime::connection::Counter::new(epoch),
        },
        connection_id: PublicConnectionId::new(connection_id),
        purpose: datazen::execution::application::LivePurpose::CommandExecution,
    }
}

/// 反查 miss：未登记的 dbSessionId → `SessionLost`，绝不新建连接。
#[tokio::test]
async fn an_unknown_session_yields_session_lost() {
    let fx = fixture().await;
    let error = fx
        .source
        .open_live(request("s-none", 7, &fx.connection_id))
        .await
        .expect_err("unknown session refuses");
    assert!(
        matches!(error, LiveConnectionError::SessionLost(_)),
        "{error}"
    );
}

/// epoch 漂移：上一个纪元的残留行 → `SessionLost`（INV-07 在第①步内
/// 拒绝，绝不透明替换）。
#[tokio::test]
async fn an_epoch_mismatch_yields_session_lost() {
    let fx = fixture().await;
    open_resource_for(&fx, "s-1", 7).await;
    let error = fx
        .source
        .open_live(request("s-1", 8, &fx.connection_id))
        .await
        .expect_err("stale epoch refuses");
    assert!(
        matches!(error, LiveConnectionError::SessionLost(_)),
        "{error}"
    );
}

/// profile 缺席：连接目录答不出 driver type → `Refused`，绝不猜驱动。
#[tokio::test]
async fn a_missing_profile_refuses_to_guess_a_driver() {
    let fx = fixture().await;
    open_resource_for(&fx, "s-1", 7).await;
    let error = fx
        .source
        .open_live(request("s-1", 7, "conn-missing"))
        .await
        .expect_err("missing profile refuses");
    match &error {
        LiveConnectionError::Refused(message) => {
            assert!(message.contains("conn-missing"), "{message}");
            assert!(message.contains("refusing to guess a driver"), "{message}");
        }
        other => panic!("expected Refused, got {other:?}"),
    }
}

/// 驱动缺席：profile 在场但 registry 无方言 → `Refused`，绝不换驱动。
#[tokio::test]
async fn a_missing_driver_refuses_to_substitute_another() {
    let fx = fixture().await;
    open_resource_for(&fx, "s-1", 7).await;
    // 第二份连接配置：database_type 指向未装配的方言。
    fx.connections
        .save(
            &fx.scope,
            datazen_driver_api::ConnectionConfig {
                id: "conn-ghost".into(),
                name: "ghost conn".into(),
                database_type: "ghostdb".into(),
                host: Some("localhost".into()),
                port: Some(1),
                database: Some("app".into()),
                schema: None,
                username: None,
                password: None,
                ssl_mode: SslMode::Disable,
                connection_timeout: 30,
                max_pool_size: 10,
                ssh_tunnel: None,
                tunnel_kind: None,
                tunnel_id: None,
                http_proxy_tunnel: None,
                websocket_tunnel: None,
                color_tag: None,
                group: None,
                last_connected_at: None,
                server_version: None,
                options: None,
                read_only: false,
                pinned: false,
            },
        )
        .await
        .expect("ghost config saved");
    let error = fx
        .source
        .open_live(request("s-1", 7, "conn-ghost"))
        .await
        .expect_err("missing driver refuses");
    match &error {
        LiveConnectionError::Refused(message) => {
            assert!(message.contains("ghostdb"), "{message}");
            assert!(message.contains("refusing to substitute"), "{message}");
        }
        other => panic!("expected Refused, got {other:?}"),
    }
}

/// 同实例钉：`registry.get_sql_driver_by_name` 两次取出的是**同一个**
/// `Arc`——`factory.create()` 与 `factory.resource_provider()` 共享进程内
/// 单例（桌面模块头的工厂义务，server 端镜像）。绿路径顺带钉住：适配器
/// 交出的驱动与 registry 项指针相等，句柄来自 provider 的真实持有。
#[tokio::test]
async fn the_registry_hands_out_one_driver_instance_and_the_green_path_lends_it() {
    let fx = fixture().await;
    open_resource_for(&fx, "s-1", 7).await;

    let first = fx
        .registry
        .get_sql_driver_by_name("mockdb")
        .await
        .expect("driver loaded");
    let second = fx
        .registry
        .get_sql_driver_by_name("mockdb")
        .await
        .expect("driver loaded");
    assert!(
        Arc::ptr_eq(&first, &second),
        "same registry entry must yield the same Arc"
    );

    let connection = fx
        .source
        .open_live(request("s-1", 7, &fx.connection_id))
        .await
        .expect("live connection lends");
    assert!(
        Arc::ptr_eq(connection.driver(), &first),
        "the adapter must hand out the registry's own driver Arc"
    );
    assert!(
        !connection.handle().id.is_empty(),
        "the provider lent its actual routing handle"
    );
}

fn close_request(id: &str) -> CloseResource {
    CloseResource {
        resource_id: id.to_owned(),
        registered_handles: 0,
    }
}

/// Exercise the real backend/legacy provider, whose observed protocol is
/// unobservable until an actual completed command has drained its output.
async fn try_fixture_execution(
    fx: &Fixture,
    id: &str,
    execution_id: &str,
) -> Result<
    datazen::execution::runtime::registry::backend::ResourceExecution,
    datazen::execution::runtime::connection::ProviderError,
> {
    fx.backend
        .set_publisher(Arc::new(|_, _| Box::pin(async { Ok(()) })))
        .unwrap();
    let (sender, _receiver) = tokio::sync::mpsc::unbounded_channel();
    fx.backend
        .execute(ExecuteOnResource {
            execution_id: datazen::execution::runtime::connection::ExecutionId::new(execution_id),
            resource_id: id.to_owned(),
            command: datazen::execution::runtime::connection::CommandCall {
                command: "fixture-drain".into(),
                input: serde_json::json!({}),
            },
            expected_context_revision: 0,
            cancel_handle_sink: CancelHandleSink::new(sender),
        })
        .await
}

async fn drained_resource(fx: &Fixture, id: &str) {
    let result = try_fixture_execution(fx, id, "test-execution")
        .await
        .unwrap();
    assert_eq!(
        result.state,
        datazen::execution::runtime::connection::ExecutionState::Succeeded
    );
}

fn options_with_drain() -> MockDriverOptions {
    MockDriverOptions {
        command_results: [("fixture-drain".to_owned(), serde_json::json!({"ok":true}))].into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn confirmed_close_unbinds_the_real_resource_and_releases_the_authoritative_budget() {
    let fx = fixture_with_options(options_with_drain()).await;
    let id = open_resource_for(&fx, "close-confirmed", 7).await;
    drained_resource(&fx, &id).await;
    let before = fx.budget.snapshot().await.unwrap().in_use.get();
    assert!(before > 0);
    assert_eq!(
        fx.backend.close(close_request(&id)).await.unwrap(),
        CloseResourceOutcome::Closed
    );
    assert_eq!(fx.budget.snapshot().await.unwrap().in_use.get(), 0);
    assert_eq!(fx._driver.disconnect_calls(), 1);
    assert!(fx
        .source
        .open_live(request("close-confirmed", 7, &fx.connection_id))
        .await
        .is_err());
    assert!(
        fx.backend.close(close_request(&id)).await.is_err(),
        "confirmed resources leave the physical table"
    );
}

#[tokio::test]
async fn unconfirmed_close_retains_the_resource_and_budget_but_never_reborrows_or_disconnects_blindly(
) {
    let fx = fixture_with_options(MockDriverOptions {
        disconnect_error: Some("synthetic unconfirmed transport".into()),
        ..options_with_drain()
    })
    .await;
    let id = open_resource_for(&fx, "close-unconfirmed", 8).await;
    drained_resource(&fx, &id).await;
    let before = fx.budget.snapshot().await.unwrap().in_use.get();
    assert!(before > 0);
    let first = fx.backend.close(close_request(&id)).await.unwrap();
    assert!(matches!(
        first,
        CloseResourceOutcome::Undecidable {
            reason: "driver close unconfirmed"
        }
    ));
    assert_eq!(fx._driver.disconnect_calls(), 1);
    assert!(fx
        .source
        .open_live(request("close-unconfirmed", 8, &fx.connection_id))
        .await
        .is_err());
    // A retained quarantine is a row, not a fake confirmed close or a missing handle.
    assert!(matches!(
        fx.backend.close(close_request(&id)).await.unwrap(),
        CloseResourceOutcome::Undecidable { .. }
    ));
    assert!(matches!(
        try_fixture_execution(&fx, &id, "forbidden-after-close").await,
        Err(datazen::execution::runtime::connection::ProviderError::SessionLost(_))
    ));
    fx.backend
        .reclaim_resources_due(std::time::Instant::now() + std::time::Duration::from_secs(301))
        .await;
    assert_eq!(
        fx._driver.disconnect_calls(),
        1,
        "legacy provider must not blindly retry disconnect"
    );
    assert!(matches!(
        fx.backend.close(close_request(&id)).await.unwrap(),
        CloseResourceOutcome::Undecidable { .. }
    ));
    assert_eq!(fx.budget.snapshot().await.unwrap().in_use.get(), before);
}

#[tokio::test]
async fn unresolved_protocol_quarantine_is_not_an_automatic_physical_close() {
    let fx = fixture().await;
    let id = open_resource_for(&fx, "close-unsafe", 9).await;
    let before = fx.budget.snapshot().await.unwrap().in_use.get();
    let result = fx.backend.close(close_request(&id)).await.unwrap();
    assert!(matches!(
        result,
        CloseResourceOutcome::Undecidable {
            reason: "protocol not drained or live handles"
        }
    ));
    assert!(fx
        .source
        .open_live(request("close-unsafe", 9, &fx.connection_id))
        .await
        .is_err());
    assert!(matches!(
        try_fixture_execution(&fx, &id, "forbidden-after-close").await,
        Err(datazen::execution::runtime::connection::ProviderError::SessionLost(_))
    ));
    fx.backend
        .reclaim_resources_due(std::time::Instant::now() + std::time::Duration::from_secs(1000))
        .await;
    assert_eq!(fx._driver.disconnect_calls(), 0);
    assert_eq!(fx.budget.snapshot().await.unwrap().in_use.get(), before);
    assert!(matches!(
        fx.backend.close(close_request(&id)).await.unwrap(),
        CloseResourceOutcome::Undecidable { .. }
    ));
}
