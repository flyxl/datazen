use std::collections::BTreeMap;
use std::sync::Arc;

use datazen_driver_api::resource::{BudgetPermit, BudgetPort};
use datazen_driver_api::ConnectionHandle;

#[derive(Clone)]
pub(super) struct LiveResource {
    pub(super) connection: ConnectionHandle,
    pub(super) permit: BudgetPermit,
    pub(super) budget: Arc<dyn BudgetPort>,
    pub(super) revision: u64,
}

#[derive(Clone, Default)]
pub(super) struct ResourceRegistry {
    pub(super) live: BTreeMap<String, LiveResource>,
}
