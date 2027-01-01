use super::*;
use crate::execution::budget::ServerBudgetCoordinator;
use crate::execution::budget_bridge::BudgetPortBridge;
use crate::execution::secret_provider::ServerSecretVault;
use crate::storage::{AdminStore, ServerConnections, ServerProfiles};
use datazen::connection::domain::profile::ProfileRepository as _;
use datazen::connection::dto::ProfileDraft;
use datazen::execution::runtime::connection::{
    ConfigRevision, DbSessionId, NamespaceTarget, OwnerRef,
};
use datazen::execution::runtime::registry::backend::{OpenResource, SessionBackend as _};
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
    connections: Arc<ServerConnections>,
    registry: Arc<DriverRegistry>,
    _driver: Arc<MockDriver>,
    source: ServerLiveConnectionSource,
    scope: ConnectionScope,
    connection_id: String,
}

async fn fixture() -> Fixture {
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
    let driver = MockDriver::new("mockdb", MockDriverOptions::default());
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

    let backend = Arc::new(ServerDriverExecBackend::new(
        registry.clone(),
        connections.clone(),
        profiles,
        scope.clone(),
        Arc::new(BudgetPortBridge::new(
            Arc::new(ServerBudgetCoordinator::new(
                8,
                10_000,
                OrganizationId::new("org-1"),
            )),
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
        connections,
        registry,
        _driver: driver,
        source,
        scope,
        connection_id,
    }
}

/// 经 `backend.open` 开一份真物理资源（同帧写入 `by_session` 反向索引）。
async fn open_resource_for(fx: &Fixture, db_session_id: &str, epoch: u64) {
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
        .expect("resource opens through the real backend");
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
