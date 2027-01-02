use datazen_driver_api::namespace::NamespaceTarget;
use datazen_driver_api::resource::{
    AcquireResourceRequest, Baseline, BudgetPermit, BudgetPort, IdentityScope, ResourceError,
    ResourceProvider, ResourcePurpose, ResourceScope,
};
use datazen_driver_api::session::CloseDisposition;
use datazen_driver_api::{ConnectionConfig, ResourceHandle};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Ledger {
    state: Mutex<(Option<BudgetPermit>, u32, u32)>,
}

#[async_trait::async_trait]
impl BudgetPort for Ledger {
    async fn acquire_physical_connections(&self, n: u32) -> Result<BudgetPermit, ResourceError> {
        assert_eq!(n, 1);
        let permit = BudgetPermit {
            permit_id: "memoized-owner-fixture".into(),
            physical_connections: n,
        };
        let mut state = self.state.lock().unwrap();
        assert!(state.0.replace(permit.clone()).is_none());
        state.1 += 1;
        Ok(permit)
    }

    async fn release_physical_connections(
        &self,
        permit: &BudgetPermit,
    ) -> Result<(), ResourceError> {
        let mut state = self.state.lock().unwrap();
        assert_eq!(state.0.take().as_ref(), Some(permit));
        state.2 += 1;
        Ok(())
    }
}

pub(super) async fn exercise(
    first: Arc<dyn ResourceProvider>,
    second: Arc<dyn ResourceProvider>,
    mut config: ConnectionConfig,
    expected_epoch: u64,
    stray_provider: impl FnOnce() -> Arc<dyn ResourceProvider>,
) {
    assert!(
        Arc::ptr_eq(&first, &second),
        "two lookups handed back different provider instances, so a handle minted by the first is rejected by the second"
    );

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    config.host = Some("127.0.0.1".into());
    config.port = Some(listener.local_addr().unwrap().port());
    config.connection_timeout = 1;
    let ledger = Arc::new(Ledger::default());
    let budget: Arc<dyn BudgetPort> = ledger.clone();
    let handle = first
        .acquire_resource(
            &AcquireResourceRequest {
                connection_config: config,
                identity_scope: IdentityScope::default(),
                target: NamespaceTarget::empty().with_database("main"),
                baseline: Baseline::default(),
                scope: ResourceScope {
                    purpose: ResourcePurpose::InteractiveQuery,
                    max_physical_connections: 1,
                    holds_open_transaction: false,
                    pin_for_streaming: false,
                },
            },
            &budget,
        )
        .await
        .expect("acquire a genuine logical HTTP resource from the first memoized provider");
    assert_eq!(handle.runtime_epoch(), expected_epoch);
    assert_eq!(handle.provider_id(), first.provider_id());
    assert!(!handle.is_closed());
    let first_connection = first.connection_handle(&handle).unwrap();
    let second_connection = second.connection_handle(&handle).unwrap();
    assert_eq!(first_connection.id, second_connection.id);
    assert_eq!(first_connection.pool_id, second_connection.pool_id);
    assert_eq!(handle.resource_key(), first_connection.id);
    {
        let state = ledger.state.lock().unwrap();
        assert!(state.0.is_some());
        assert_eq!((state.1, state.2), (1, 0));
    }
    assert_eq!(
        second.close_resource(&handle).await.expect(
            "a handle the provider minted must still validate against the provider the host looks up next time",
        ),
        CloseDisposition::Closed
    );
    assert!(handle.is_closed());
    assert!(first.connection_handle(&handle).is_err());
    assert_eq!(
        first.close_resource(&handle).await.unwrap(),
        CloseDisposition::Closed
    );
    {
        let state = ledger.state.lock().unwrap();
        assert!(state.0.is_none());
        assert_eq!((state.1, state.2), (1, 1));
    }

    let stray = stray_provider();
    assert!(
        !Arc::ptr_eq(&first, &stray),
        "the stray provider must not be the memoized one"
    );
    let rejection = stray
        .close_resource(&handle)
        .await
        .expect_err("a provider built outside the memo must not accept the handle");
    assert!(
        matches!(rejection, ResourceError::StaleRuntimeEpoch { .. }),
        "got {rejection:?}"
    );
    let never_held = ResourceHandle::issue(
        first.provider_id(),
        "never-acquired-fixture",
        expected_epoch,
    );
    let rejected = second.close_resource(&never_held).await;
    assert!(
        matches!(rejected, Err(ResourceError::InvalidResourceState { .. })),
        "a never-acquired resource still cannot claim confirmed close"
    );
    assert!(!never_held.is_closed());
    {
        let state = ledger.state.lock().unwrap();
        assert!(state.0.is_none());
        assert_eq!((state.1, state.2), (1, 1));
    }
    drop(listener);
}
