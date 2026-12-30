//! Table filter drafts use the same typed operator rules as the editor.

pub use crate::components::filter::{value_input_for, FilterValueInputKind};
use crate::components::filter::{FilterCondition, FilterConnector};

pub fn is_complete_filter(filter: &FilterCondition) -> bool {
    crate::components::filter::complete_for_table(filter)
}

/// `cloneFilters` (`filterUtils.ts:47`).
///
/// Generic since T254 (`stores/tableData/panelSeed.ts`): React's single
/// `FilterCondition` type serves both the chip family and the table state,
/// and the seed path clones the state-side mirror
/// (`connection_state::FilterCondition`). `to_vec` is the deep clone for
/// either family; the chip-side call sites are unchanged.
pub fn clone_filters<T: Clone>(filters: &[T]) -> Vec<T> {
    filters.to_vec()
}

/// `filterDraftEqualsApplied` (`filterUtils.ts:59`): the draft equals the
/// applied list — same wide logic and the same conditions in the same
/// order (React's `JSON.stringify` comparison is order-sensitive; the
/// typed conditions compare field by field with the same meaning).
pub fn filter_draft_equals_applied(
    draft_filters: &[FilterCondition],
    draft_logic: FilterConnector,
    applied_filters: &[FilterCondition],
    applied_logic: FilterConnector,
) -> bool {
    draft_logic == applied_logic && draft_filters == applied_filters
}
