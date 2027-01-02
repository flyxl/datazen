mod capabilities;
mod probe;

#[cfg(test)]
mod tests;

use crate::hbase::HBaseDriver;
use datazen_driver_api::{async_trait, ConnectionHandle};
use datazen_driver_http_support::buffered_resource::{
    BufferedReadOnlyHttpDriver, BufferedReadOnlyHttpProvider, EndpointLiveness,
};

pub type HBaseResourceProvider = BufferedReadOnlyHttpProvider<HBaseDriver>;

#[async_trait]
impl BufferedReadOnlyHttpDriver for HBaseDriver {
    const PROVIDER_ID: &'static str = capabilities::HBASE_PROVIDER_ID;
    const DRIVER_VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const CAPABILITY_REVISION: u64 = 1;
    const REST_API: &'static str = "Stargate REST API";
    const NO_TRANSACTIONS: &'static str =
        "the Stargate REST API exposes no transaction endpoint, and this \
                                driver refuses writes outright (HBaseDriver::execute), so there \
                                is no transaction on this resource to begin, commit or roll back";
    const PIN_REFUSAL: &'static str =
        "the scope requires pinning a server-side handle for streaming, and this driver \
                 issues none: a scan is read to exhaustion and its scanner deleted inside one \
                 command, so nothing survives the call that could be pinned";

    fn capability_evidence() -> Vec<(&'static str, String)> {
        capabilities::hbase_capability_evidence()
    }

    fn unsupported_result_shape(shape: &str) -> String {
        format!(
            "the command returned {}, which the ResultSink channel cannot carry as a ResultChunk \
             — a Stargate catalog listing is an object, not a row set. Reporting it as an empty \
             success would hide the result; run this command through the driver command API on a \
             connection handle instead.",
            shape
        )
    }

    async fn read_only_http_liveness(&self, handle: &ConnectionHandle) -> EndpointLiveness {
        probe::probe_liveness(self, handle).await
    }
}
