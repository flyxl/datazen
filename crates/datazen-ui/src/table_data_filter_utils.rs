
pub use crate::components::filter::{value_input_for, FilterValueInputKind};
use crate::components::filter::{FilterCondition, FilterConnector};

pub fn is_complete_filter(filter: &FilterCondition) -> bool {
    crate::components::filter::complete_for_table(filter)
}

pub fn clone_filters<T: Clone>(filters: &[T]) -> Vec<T> {
    filters.to_vec()
}

pub fn filter_draft_equals_applied(
    draft_filters: &[FilterCondition],
    draft_logic: FilterConnector,
    applied_filters: &[FilterCondition],
    applied_logic: FilterConnector,
) -> bool {
    draft_logic == applied_logic && draft_filters == applied_filters
}
