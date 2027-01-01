//! DataZen path driver: redis

// Linking the fixture into the same instrumented application avoids mismatched
// function maps from two separately built executables. Normal builds omit it.
#[cfg(feature = "e2e-fixture")]
extern crate self as datazen_driver_redis;
#[cfg(feature = "e2e-fixture")]
#[doc(hidden)]
#[path = "../examples/redis_driver_e2e/fixture.rs"]
pub mod e2e_fixture;

use std::sync::{Arc, OnceLock};

use datazen_driver_api::capabilities::CapabilitySet;
use datazen_driver_api::resource::ResourceProvider;
use datazen_driver_api::*;

mod commands;
mod connect;
mod decode;
mod driver;
/// A private `redis-server` child for the live tests. Crate-level rather than
/// nested under `resource`, because `connect::tests` needs it too — a live
/// harness that only one module can reach is a live harness that stays
/// `#[ignore]`d in the other one.
#[cfg(test)]
mod live_server_test_support;
mod ops;
mod resource;
mod types;
mod value;
pub use connect::profile;
pub use connect::{build_connection_plan, ConnectionPlan, RedisLiveConn, TlsPlan, Topology};
pub use ops::{set_settings_allow_flush, settings_allow_flush};
pub use resource::RedisResourceProvider;

/// Plugin settings key used by the host to locate this driver's settings block.
/// Avoids the host hard-coding `"redis"` — the driver owns its key identity.
pub const SETTINGS_KEY: &str = "redis";
pub use driver::*;

static SHARED: OnceLock<Arc<RedisDriver>> = OnceLock::new();

/// Process-wide Redis driver instance (shared by the host registry and the
/// resource provider).
pub(crate) fn shared_driver() -> Arc<RedisDriver> {
    SHARED.get_or_init(|| Arc::new(RedisDriver::new())).clone()
}

static RESOURCE_PROVIDER: OnceLock<Arc<RedisResourceProvider>> = OnceLock::new();

/// The one [`ResourceProvider`] this process will ever hand out.
///
/// Memoized for two reasons, and the second is the load-bearing one:
///
/// 1. Every provider instance takes the next runtime epoch
///    (`resource::provider`), so a handle issued by an older instance would
///    fail [`ResourceHandle::check`] on the next call. Re-creating the provider
///    per lookup would invalidate every live Redis session.
/// 2. The provider holds the *same* `Arc<RedisDriver>` the factory hands out,
///    because `RedisDriver::connect` writes into `RedisDriver::connections` and
///    every later command resolves it by `handle.pool_id`. A second
///    `RedisDriver` would be a driver with no connections at all.
fn resource_provider() -> Arc<RedisResourceProvider> {
    RESOURCE_PROVIDER
        .get_or_init(|| Arc::new(RedisResourceProvider::new(shared_driver())))
        .clone()
}

struct RedisFactory;
impl DatabaseDriverFactory for RedisFactory {
    fn create(&self) -> Arc<dyn DatabaseDriver> {
        shared_driver()
    }
    fn driver_id(&self) -> &'static str {
        "redis"
    }

    fn host_profile(&self) -> datazen_driver_api::DriverHostProfile {
        datazen_driver_api::DriverHostProfile {
            category: Some(datazen_driver_api::DriverCategory::KeyValue),
            ..datazen_driver_api::DriverHostProfile::default()
        }
    }

    /// Redis reaches a real provider, so
    /// [`DatabaseDriverFactory::require_resource_provider`] returns a
    /// handle-issuing provider instead of `ResourceProviderMissing`.
    fn resource_provider(&self) -> Option<Arc<dyn ResourceProvider>> {
        Some(resource_provider())
    }

    /// What this crate can honestly claim. It comes from the provider's own
    /// registry rather than being restated, so the factory's view and the
    /// provider's view cannot drift apart.
    fn resource_capabilities(&self) -> CapabilitySet {
        resource_provider().capabilities().capabilities.clone()
    }
}
datazen_driver_api::register_driver!(&RedisFactory);

/// The host's entry into this crate (E4): the one redis factory — the same
/// factory `register_driver!` submits, in the list form a host chains with
/// its other drivers for static registry assembly
/// (`DriverRegistry::with_factories`) instead of inventory scanning at
/// link time.
pub fn factories() -> Vec<&'static dyn datazen_driver_api::DatabaseDriverFactory> {
    vec![&RedisFactory]
}

/// The Redis Pub/Sub event outlet.
///
/// Form-neutral by construction: the driver declares that it *has* an event
/// outlet, and the host installs the sink that actually delivers the
/// messages. The driver never names a host framework — that is the whole
/// point of the contract, because the previous injection channel (a Tauri
/// plugin) made Pub/Sub desktop-only by dragging `tauri` into this crate's
/// dependency closure.
pub struct RedisPubSubOutlet;

impl DriverEventOutlet for RedisPubSubOutlet {
    fn outlet_id(&self) -> &'static str {
        "redis-pubsub"
    }

    fn install(&self, sink: Arc<dyn DriverEventSink>) {
        crate::ops::pubsub::set_pubsub_sink(sink);
    }
}
datazen_driver_api::register_event_outlet!(&RedisPubSubOutlet);
