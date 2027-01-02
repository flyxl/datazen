
use super::{StructureChangeMode, StructureChangeRequest};

pub use super::StructureChangeRequest as BuildStructureChangeRequestParams;

pub fn build_structure_change_request(
    mut draft: BuildStructureChangeRequestParams,
) -> StructureChangeRequest {
    draft.table = draft.table.trim().to_owned();
    draft
        .current_columns
        .retain(|column| !column.name.trim().is_empty());
    draft
        .current_indexes
        .retain(|index| !index.name.trim().is_empty());
    if draft.mode != StructureChangeMode::Alter {
        draft.original_columns.clear();
        draft.original_indexes.clear();
    }
    draft
}
