//! Port of `packages/frontend/src/lib/structureEditor/buildStructureChangeRequest.ts`.
//!
//! The React helper filters blank (post-trim) draft names out of the two
//! `current*` arrays, trims the table name, passes `schema` through with `??`
//! semantics, and keeps the `original*` snapshots only in `alter` mode. Drafts
//! themselves are never mutated: a column named `"  id  "` survives with its
//! original text, exactly as the JS `filter` keeps the original object.

use super::{StructureChangeMode, StructureChangeRequest};

/// The editor owns the draft and hands it to the normalizer by value.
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
