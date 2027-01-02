mod capabilities;

#[cfg(test)]
mod tests;

use crate::vector::VectorDriver;
use datazen_driver_api::{async_trait, ConnectionHandle};
use datazen_driver_http_support::buffered_resource::{
    BufferedReadOnlyHttpDriver, BufferedReadOnlyHttpProvider, EndpointLiveness,
};

pub type VectorResourceProvider = BufferedReadOnlyHttpProvider<VectorDriver>;

#[async_trait]
impl BufferedReadOnlyHttpDriver for VectorDriver {
    const PROVIDER_ID: &'static str = capabilities::VECTOR_PROVIDER_ID;
    const DRIVER_VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const CAPABILITY_REVISION: u64 = 1;
    const REST_API: &'static str = "Qdrant REST API";
    const NO_TRANSACTIONS: &'static str =
        "the Qdrant REST API exposes no transaction endpoint, and this \
                                driver refuses writes outright (VectorDriver::execute), so there \
                                is no transaction on this resource to begin, commit or roll back";
    const PIN_REFUSAL: &'static str =
        "the scope requires pinning a server-side handle for streaming, and this driver \
                 issues none: query results are materialised in full before the first chunk is \
                 produced";

    fn capability_evidence() -> Vec<(&'static str, String)> {
        capabilities::vector_capability_evidence()
    }

    fn unsupported_result_shape(shape: &str) -> String {
        format!(
            "the command returned a payload this provider cannot decode: {}. Reporting it as an \
             empty success would be indistinguishable from a read that really returned no rows",
            shape
        )
    }

    async fn read_only_http_liveness(&self, handle: &ConnectionHandle) -> EndpointLiveness {
        self.probe_liveness(handle).await
    }
}
