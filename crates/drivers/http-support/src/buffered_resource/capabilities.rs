use datazen_driver_api::capabilities::{
    Availability, CapabilityRegistry, CapabilitySet, CapabilitySnapshot, ContextObservation,
    DdlAtomicitySupport, NamespaceSwitch, PreciseCancelSupport, ResetForReuse,
    SessionScopedHandleSupport, SnapshotSupport, TransactionObservation, TransactionSupport,
};
use datazen_driver_api::capability_domains::{BackupSupport, DataSupport};
use datazen_driver_api::namespace::{CanonicalIdRules, NamespaceShape};
use datazen_driver_api::resource::ConnectionCostPolicy;
use datazen_driver_api::{ConnectionConfig, PROTOCOL_VERSION};

use super::BufferedReadOnlyHttpDriver;

const MAX_PHYSICAL_CONNECTIONS: u32 = 1;

pub fn namespace_shape() -> NamespaceShape {
    NamespaceShape {
        levels: Vec::new(),
        path_segments: Vec::new(),
        case_rules: Default::default(),
        canonical_id_rules: CanonicalIdRules {
            case_sensitive: true,
            delimiter: ".".to_string(),
        },
        aliases: Default::default(),
    }
}

pub(super) fn connection_cost(_config: &ConnectionConfig) -> ConnectionCostPolicy {
    ConnectionCostPolicy::PoolBounded {
        max_physical_connections: MAX_PHYSICAL_CONNECTIONS,
    }
}

pub fn capability_set() -> CapabilitySet {
    let mut capabilities = CapabilitySet::default();

    capabilities.stateful_session = Availability::Unsupported;
    capabilities.namespace_switch = NamespaceSwitch::Unsupported;
    capabilities.context_observation = ContextObservation::Unsupported;
    capabilities.transaction_observation = TransactionObservation::Unsupported;
    capabilities.session_scoped_handles = SessionScopedHandleSupport::Unsupported;
    capabilities.reset_for_reuse = ResetForReuse::Unsupported;
    capabilities.precise_cancel = PreciseCancelSupport::Unsupported;
    capabilities.snapshots = SnapshotSupport::Unsupported;
    capabilities.transactions = TransactionSupport {
        isolation_levels: Vec::new(),
        savepoints: Availability::Unsupported,
        max_open_transactions: None,
    };
    capabilities.ddl_atomicity = DdlAtomicitySupport::default();
    capabilities.data = DataSupport::default();
    capabilities.backup = BackupSupport::default();

    capabilities
}

pub fn capability_registry<D: BufferedReadOnlyHttpDriver>() -> CapabilityRegistry {
    let mut snapshot = CapabilitySnapshot::new(
        D::PROVIDER_ID,
        D::DRIVER_VERSION,
        PROTOCOL_VERSION,
        D::CAPABILITY_REVISION,
    );
    for (claim, evidence) in D::capability_evidence() {
        snapshot.confirmed.insert(claim.to_string(), evidence);
    }
    let mut registry = CapabilityRegistry::new(D::PROVIDER_ID, snapshot);
    registry.capabilities = capability_set();
    registry
}
