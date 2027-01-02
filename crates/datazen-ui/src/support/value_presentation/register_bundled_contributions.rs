
use crate::support::value_presentation::registry::ValuePresentationRegistry;
use crate::support::value_presentation::timestamp_contribution::{
    timestamp_contribution, TIMESTAMP_CONTRIBUTION_ID,
};

pub fn register_bundled_value_presentation_contributions(registry: &mut ValuePresentationRegistry) {
    if registry.get(TIMESTAMP_CONTRIBUTION_ID).is_some() {
        return;
    }
    let _ = registry.register(timestamp_contribution());
}
