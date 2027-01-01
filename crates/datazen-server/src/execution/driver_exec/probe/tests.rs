use super::*;
use crate::execution::budget::ServerBudgetCoordinator;
use crate::execution::budget_bridge::BudgetPortBridge;
use crate::execution::secret_provider::ServerSecretVault;
use crate::storage::{AdminStore, ServerConnections, ServerProfiles};
use datazen::execution::application::budget::BudgetCoordinator;
use datazen::execution::runtime::registry::backend::CancelHandleSink;
use datazen::shared::id::AuthenticationSessionId;
use datazen_driver_api::mock_driver::{MockDriver, MockDriverOptions};
use datazen_driver_api::resource_adapter::LegacyResourceAdapter;

const ORG: &str = "isolated-probe-org";

struct Fixture {
    backend: Arc<ServerDriverExecBackend>,
    budget: Arc<ServerBudgetCoordinator>,
    store: Arc<AdminStore>,
}

fn fixture(registry: DriverRegistry, limit: u64, egress: Option<EgressGate>) -> Fixture {
    let store = Arc::new(AdminStore::open_in_memory().unwrap());
    store.migrate().unwrap();
    let vault = Arc::new(
        ServerSecretVault::new(store.clone(), b"synthetic-local-probe-fixture".to_vec()).unwrap(),
    );
    let budget = Arc::new(ServerBudgetCoordinator::new(
        limit,
        limit,
        OrganizationId::new(ORG),
    ));
    let backend = Arc::new(ServerDriverExecBackend::new(
        Arc::new(registry),
        Arc::new(ServerConnections::new(store.clone(), vault)),
        Arc::new(ServerProfiles::new(store.clone())),
        ConnectionScope::new(ORG),
        Arc::new(BudgetPortBridge::new(
            budget.clone(),
            OrganizationId::new(ORG),
        )),
        egress,
    ));
    Fixture {
        backend,
        budget,
        store,
    }
}

impl Fixture {
    fn assert_no_saved_profile_or_secret(&self) {
        let conn = self.store.lock_for_adapter().unwrap();
        for sql in [
            "SELECT count(*) FROM connection_profile",
            "SELECT count(*) FROM connection_catalog",
            "SELECT count(*) FROM stored_secret",
            "SELECT count(*) FROM stored_secret_version",
        ] {
            let count: u64 = conn.query_row(sql, [], |row| row.get(0)).unwrap();
            assert_eq!(count, 0);
        }
        assert!(read_rows(&self.backend.by_session).is_empty());
    }
}

fn ctx(org: &str, authenticated: bool) -> RequestContext {
    RequestContext::new(
        OrganizationId::new(org),
        PrincipalId::new("isolated-fixture-principal"),
        authenticated.then(|| AuthenticationSessionId::new("isolated-fixture-auth")),
        ClientInstanceId::new("isolated-fixture-client"),
        RequestId::new("isolated-fixture-request"),
        None,
    )
}

fn draft(engine: &str) -> ProfileDraft {
    ProfileDraft::new("", engine)
        .with_public_option("host", serde_json::json!("127.0.0.1"))
        .with_public_option("port", serde_json::json!(1))
}

fn legacy_provider(options: MockDriverOptions) -> (Arc<MockDriver>, Arc<dyn dr::ResourceProvider>) {
    let driver = MockDriver::new("probe-fixture", options);
    let provider = Arc::new(LegacyResourceAdapter::new(
        driver.clone(),
        "probe-fixture",
        "probe-unit-test",
        1,
        Default::default(),
        Default::default(),
    ));
    (driver, provider)
}

fn request() -> dr::DescribeResourceRequest {
    dr::DescribeResourceRequest {
        connection_config: direct_network_probe_config(
            &draft("probe-fixture"),
            "single-fixture".into(),
        )
        .unwrap(),
        identity_scope: dr::IdentityScope::default(),
        target: Default::default(),
        purpose: dr::ResourcePurpose::InteractiveQuery,
    }
}

async fn assert_session_operations_refused(fx: &Fixture, id: &str) {
    let (sender, _) = tokio::sync::mpsc::unbounded_channel();
    let result = fx
        .backend
        .execute(ExecuteOnResource {
            execution_id: rc::ExecutionId::new("not-a-probe-command"),
            resource_id: id.into(),
            command: rc::CommandCall {
                command: "query".into(),
                input: serde_json::json!({"sql":"SELECT 1"}),
            },
            expected_context_revision: 0,
            cancel_handle_sink: CancelHandleSink::new(sender),
        })
        .await;
    assert!(matches!(result, Err(rc::ProviderError::SessionLost(_))));
    assert!(matches!(
        fx.backend
            .close(CloseResource {
                resource_id: id.into(),
                registered_handles: 0
            })
            .await,
        Err(rc::ProviderError::SessionLost(_))
    ));
}

#[tokio::test]
async fn real_unbound_acquire_has_no_logical_access_even_before_close() {
    let fx = fixture(DriverRegistry::new(), 1, None);
    let (driver, provider) = legacy_provider(MockDriverOptions::default());
    let handle = acquire_described_resource(
        provider.as_ref(),
        &fx.backend.budget,
        request(),
        BudgetMode::Strict,
    )
    .await
    .unwrap();
    let row = Resource::new(provider, handle, None);
    let id = fx.backend.register_resource(row.clone());
    assert_eq!(fx.budget.snapshot().await.unwrap().in_use.get(), 1);
    assert!(row.binding.is_none());
    assert!(
        row.lifecycle.lock().unwrap().can_borrow(),
        "physically acquired, not just quarantined"
    );
    assert!(row.driver_handle().is_err());
    assert_session_operations_refused(&fx, &id).await;
    assert_eq!(driver.query_calls(), 0);
    assert_eq!(driver.disconnect_calls(), 0);
    assert!(row.claim_close().unwrap());
    assert_eq!(
        fx.backend
            .close_physical(&id, CloseObligation::new(&row, true))
            .await
            .unwrap(),
        CloseResourceOutcome::Closed
    );
    assert_eq!(driver.disconnect_calls(), 1);
    assert_eq!(fx.budget.snapshot().await.unwrap().in_use.get(), 0);
    assert!(read_rows(&fx.backend.resources).is_empty());
    fx.assert_no_saved_profile_or_secret();
}

#[tokio::test]
async fn unverifiable_readiness_is_not_test_success_even_with_confirmed_close() {
    let fx = fixture(DriverRegistry::new(), 1, None);
    let (driver, provider) = legacy_provider(MockDriverOptions::default());
    assert!(matches!(
        fx.backend.probe_resource(provider, request()).await,
        Ok(Err(dr::ResourceError::OperationNotSupported { .. }))
    ));
    assert_eq!(driver.connect_calls(), 1);
    assert_eq!(driver.disconnect_calls(), 1);
    assert_eq!(driver.query_calls(), 0);
    assert_eq!(fx.budget.snapshot().await.unwrap().in_use.get(), 0);
    assert!(read_rows(&fx.backend.resources).is_empty());
    fx.assert_no_saved_profile_or_secret();
}

#[tokio::test]
async fn unconfirmed_probe_close_keeps_the_only_physical_obligation() {
    let fx = fixture(DriverRegistry::new(), 1, None);
    let (driver, provider) = legacy_provider(MockDriverOptions {
        disconnect_error: Some("synthetic unconfirmed close".into()),
        ..Default::default()
    });
    assert!(matches!(
        fx.backend.probe_resource(provider, request()).await,
        Err(ApiError {
            code: ApiErrorCode::CleanupFailed,
            ..
        })
    ));
    let id = {
        let rows = read_rows(&fx.backend.resources);
        assert_eq!(rows.len(), 1);
        let (id, row) = rows.iter().next().unwrap();
        assert!(row.binding.is_none());
        id.clone()
    };
    assert_session_operations_refused(&fx, &id).await;
    fx.backend
        .reclaim_resources_due(Instant::now() + std::time::Duration::from_secs(301))
        .await;
    assert_eq!(
        driver.disconnect_calls(),
        1,
        "a legacy unknown close may not be blindly repeated"
    );
    assert_eq!(driver.query_calls(), 0);
    assert_eq!(fx.budget.snapshot().await.unwrap().in_use.get(), 1);
    assert_eq!(read_rows(&fx.backend.resources).len(), 1);
    fx.assert_no_saved_profile_or_secret();
}

#[tokio::test]
async fn probe_requires_scope_and_an_explicit_egress_gate_before_provider_admission() {
    let calls = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let counter = calls.clone();
    let fx = fixture(
        DriverRegistry::new(),
        1,
        Some(Arc::new(move |_| {
            counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Err("synthetic secret-like raw gate rejection never leaves server".into())
        })),
    );
    for (context, expected) in [
        (ctx(ORG, false), ApiErrorCode::Unauthenticated),
        (ctx("another-org", true), ApiErrorCode::PermissionDenied),
    ] {
        assert!(matches!(
            fx.backend.probe_authorized_profile(&context, draft("probe-fixture")).await,
            Err(ApiError { code, .. }) if code == expected
        ));
    }
    assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 0);
    let failure = fx
        .backend
        .probe_authorized_profile(&ctx(ORG, true), draft("probe-fixture"))
        .await;
    assert!(
        matches!(failure, Err(ApiError { code: ApiErrorCode::PermissionDenied, ref message, .. })
        if message == "Connection endpoint is not allowed.")
    );
    assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 1);
    assert_eq!(fx.budget.snapshot().await.unwrap().in_use.get(), 0);
    fx.assert_no_saved_profile_or_secret();

    let no_gate = fixture(DriverRegistry::new(), 1, None);
    assert!(matches!(
        no_gate
            .backend
            .probe_authorized_profile(&ctx(ORG, true), draft("probe-fixture"))
            .await,
        Err(ApiError {
            code: ApiErrorCode::ServiceUnavailable,
            ..
        })
    ));
    no_gate.assert_no_saved_profile_or_secret();
}

#[cfg(feature = "driver-postgres")]
fn pg_input() -> (u16, ProfileDraft) {
    // A fresh fixture runner writes only a temporary port and synthetic
    // password. Host, database and user cannot be supplied by the environment.
    let path = std::env::var_os("DOT_WEB_PROBE_FIXTURE").expect("local fixture file");
    let input: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let port = input["port"]
        .as_u64()
        .filter(|port| (1..=65535).contains(port))
        .unwrap() as u16;
    let password = input["password"].as_str().unwrap();
    let mut draft = draft("postgresql")
        .with_initial_namespace(datazen::connection::NamespaceTarget::database("rune_web_a"))
        .with_public_option("port", serde_json::json!(port))
        .with_public_option("username", serde_json::json!("rune_web_fixture"));
    draft.credentials = Some([("password".into(), password.to_owned())].into());
    (port, draft)
}

#[cfg(feature = "driver-postgres")]
fn pg_backend(port: u16) -> Fixture {
    let registry = DriverRegistry::with_factories(datazen_driver_postgres::factories()).unwrap();
    let gate = Arc::new(move |config: &datazen_driver_api::ConnectionConfig| {
        if config.host.as_deref() == Some("127.0.0.1") && config.port == Some(port) {
            Ok(())
        } else {
            Err("non-fixture endpoint denied".into())
        }
    });
    fixture(registry, 2, Some(gate))
}

#[cfg(feature = "driver-postgres")]
#[tokio::test]
#[ignore = "requires a disposable loopback PostgreSQL fixture; explicit local invocation only"]
async fn actual_postgres_unsaved_probe_releases_budget_and_never_persists() {
    let (port, mut input) = pg_input();
    let fx = pg_backend(port);
    assert!(
        matches!(
            fx.backend
                .probe_authorized_profile(&ctx(ORG, true), input.clone())
                .await,
            Ok(Ok(()))
        ),
        "successful observed PostgreSQL probe and confirmed physical close"
    );
    assert_eq!(fx.budget.snapshot().await.unwrap().in_use.get(), 0);
    assert!(read_rows(&fx.backend.resources).is_empty());
    fx.assert_no_saved_profile_or_secret();

    input.credentials = Some(
        [(
            "password".into(),
            "deliberately-invalid-fixture-password".into(),
        )]
        .into(),
    );
    // Report only the safe error category. The retained PG connection path
    // can currently generalize an invalid password to ConnectionFailed; the
    // test must not claim an AuthenticationFailed discriminant without proof.
    match fx
        .backend
        .probe_authorized_profile(&ctx(ORG, true), input)
        .await
    {
        Ok(Err(dr::ResourceError::Driver(
            datazen_driver_api::DriverError::AuthenticationFailed(_),
        ))) => {
            println!("Actual invalid credentials category: AuthenticationFailed");
        }
        Ok(Err(dr::ResourceError::Driver(datazen_driver_api::DriverError::ConnectionFailed(
            _,
        )))) => {
            println!("Actual invalid credentials category: ConnectionFailed");
        }
        _ => panic!("provider must reject actual invalid credentials"),
    }
    assert_eq!(fx.budget.snapshot().await.unwrap().in_use.get(), 0);
    assert!(read_rows(&fx.backend.resources).is_empty());
    fx.assert_no_saved_profile_or_secret();
}

#[cfg(feature = "driver-postgres")]
#[tokio::test]
#[ignore = "requires a disposable loopback PostgreSQL fixture; explicit local invocation only"]
async fn dropping_real_probe_wait_during_socket_creation_still_closes_its_owned_resource() {
    use std::time::Duration;
    use tokio::net::{TcpListener, TcpStream};
    use tokio::sync::{mpsc, watch};

    let (database_port, input) = pg_input();
    // Pause the handshake on a strictly local relay. The actual PostgreSQL
    // protocol and provider stay in use; no mock substitutes the connection.
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let relay_port = listener.local_addr().unwrap().port();
    let (accepted_tx, mut accepted_rx) = mpsc::unbounded_channel();
    let (release_tx, release_rx) = watch::channel(false);
    let relay = tokio::spawn(async move {
        while let Ok((mut inbound, _)) = listener.accept().await {
            let mut release_rx = release_rx.clone();
            let _ = accepted_tx.send(());
            tokio::spawn(async move {
                while !*release_rx.borrow() {
                    if release_rx.changed().await.is_err() {
                        return;
                    }
                }
                if let Ok(mut upstream) = TcpStream::connect(("127.0.0.1", database_port)).await {
                    let _ = tokio::io::copy_bidirectional(&mut inbound, &mut upstream).await;
                }
            });
        }
    });

    let fx = pg_backend(relay_port);
    let backend = fx.backend.clone();
    let waiting = tokio::spawn(async move {
        backend
            .probe_authorized_profile(
                &ctx(ORG, true),
                input.with_public_option("port", serde_json::json!(relay_port)),
            )
            .await
    });
    let accepted = tokio::time::timeout(Duration::from_secs(3), accepted_rx.recv()).await;
    assert!(
        matches!(accepted, Ok(Some(()))),
        "actual socket sent a connect"
    );
    // The provider charges the fixed connection before the first
    // handshake; the shared control socket is acquired separately later.
    assert_eq!(fx.budget.snapshot().await.unwrap().in_use.get(), 1);
    waiting.abort();
    assert!(waiting.await.is_err());
    release_tx.send(true).unwrap();

    // The internal task, not an HTTP wait, owns admission to close. The
    // same charged resource must reach verified close without a second probe.
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if fx.budget.snapshot().await.unwrap().in_use.get() == 0
                && read_rows(&fx.backend.resources).is_empty()
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("detached physical observation/close releases budget");
    assert!(
        accepted_rx.try_recv().is_ok(),
        "actual fixed/control resource opened after release"
    );
    relay.abort();
    fx.assert_no_saved_profile_or_secret();
}
