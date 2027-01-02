use super::*;
use datazen_driver_api::mock_driver::{MockDriver, MockDriverOptions};
use datazen_driver_api::resource::{
    BudgetPermit, ResourceProvider, ResourcePurpose, ResourceScope,
};
use std::sync::atomic::AtomicU32;

#[async_trait]
impl BufferedReadOnlyHttpDriver for MockDriver {
    const PROVIDER_ID: &'static str = "controlled-http";
    const DRIVER_VERSION: &'static str = "fixture";
    const CAPABILITY_REVISION: u64 = 1;
    const REST_API: &'static str = "controlled fixture";
    const NO_TRANSACTIONS: &'static str = "controlled fixture";
    const PIN_REFUSAL: &'static str = "controlled fixture";

    fn capability_evidence() -> Vec<(&'static str, String)> {
        Vec::new()
    }

    fn unsupported_result_shape(shape: &str) -> String {
        shape.to_owned()
    }

    async fn read_only_http_liveness(&self, _: &ConnectionHandle) -> EndpointLiveness {
        EndpointLiveness::Unreachable
    }
}

#[derive(Default)]
struct ControlledLedger {
    acquired: AtomicU32,
    released: AtomicU32,
}

#[async_trait]
impl BudgetPort for ControlledLedger {
    async fn acquire_physical_connections(
        &self,
        requested: u32,
    ) -> Result<BudgetPermit, ResourceError> {
        assert_eq!(requested, 1);
        assert_eq!(self.acquired.fetch_add(requested, Ordering::SeqCst), 0);
        Ok(BudgetPermit {
            permit_id: "controlled-1".into(),
            physical_connections: requested,
        })
    }

    async fn release_physical_connections(
        &self,
        permit: &BudgetPermit,
    ) -> Result<(), ResourceError> {
        assert_eq!(permit.permit_id, "controlled-1");
        self.released
            .fetch_add(permit.physical_connections, Ordering::SeqCst);
        Ok(())
    }
}

#[tokio::test]
async fn controlled_disconnect_refusal_retains_exact_original_resource_and_permit() {
    let driver = MockDriver::new(
        "controlled-http",
        MockDriverOptions {
            disconnect_error: Some("controlled disconnect cannot confirm closure".into()),
            ..Default::default()
        },
    );
    let provider = BufferedReadOnlyHttpProvider::new(driver.clone());
    let config = serde_json::from_value(serde_json::json!({
        "id":"controlled", "name":"controlled", "databaseType":"controlled-http",
        "host":"127.0.0.1", "port":1, "connectionTimeout":1, "maxPoolSize":1
    }))
    .unwrap();
    let ledger = Arc::new(ControlledLedger::default());
    let budget: Arc<dyn BudgetPort> = ledger.clone();
    let handle = provider
        .acquire_resource(
            &AcquireResourceRequest {
                connection_config: config,
                target: NamespaceTarget::empty(),
                scope: ResourceScope {
                    purpose: ResourcePurpose::InteractiveQuery,
                    max_physical_connections: 1,
                    holds_open_transaction: false,
                    pin_for_streaming: false,
                },
                identity_scope: Default::default(),
                baseline: Default::default(),
            },
            &budget,
        )
        .await
        .unwrap();
    let connection = provider.connection_handle(&handle).unwrap();
    let clone = handle.clone();
    assert_eq!(driver.connect_calls(), 1);
    for attempt in 1..=2 {
        assert_eq!(
            provider.close_resource(&clone).await.unwrap(),
            CloseDisposition::CloseUnconfirmed
        );
        assert!(!handle.is_closed() && !clone.is_closed());
        assert_eq!(
            provider.connection_handle(&handle).unwrap().id,
            connection.id
        );
        assert_eq!(driver.disconnect_calls(), attempt);
        assert_eq!(driver.connect_calls(), 1);
        assert_eq!(ledger.acquired.load(Ordering::SeqCst), 1);
        assert_eq!(ledger.released.load(Ordering::SeqCst), 0);
    }
}
