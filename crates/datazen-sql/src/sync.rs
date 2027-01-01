//! Table mapping vocabulary shared by Data Sync domains and their clients.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TableMappingStatus {
    #[default]
    Matched,
    UnmappedSource,
    UnmappedTarget,
    Disabled,
    Incompatible,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TablePair {
    pub source_table: String,
    pub target_table: String,
}

/// The mapping-list verdict. Column metadata belongs to the selected
/// table's separately requested editor metadata, not every list row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingInspection {
    pub table: TablePair,
    pub status: TableMappingStatus,
    pub incompatible_reason: Option<String>,
}

/// A one-sided catalog entry is a display verdict, never a complete
/// pair eligible for row comparison, filtering or writes.
pub enum UnmappedTable<'a> {
    Source(&'a str),
    Target(&'a str),
}

/// Preserve source then target catalog order (including repeated names).
/// Call only for automatic discovery over the already scoped base tables.
/// Explicit pairs reserve their original names; an empty target does not.
pub fn unmapped_tables<'a, 'b>(
    source: impl IntoIterator<Item = &'a str>,
    target: impl IntoIterator<Item = &'a str>,
    pairs: impl IntoIterator<Item = (&'b str, &'b str)>,
) -> Vec<UnmappedTable<'a>> {
    let (mut sources, mut targets) = (HashSet::new(), HashSet::new());
    for (source, target) in pairs {
        sources.insert(source);
        if !target.is_empty() {
            targets.insert(target);
        }
    }
    source
        .into_iter()
        .filter(|name| !sources.contains(name))
        .map(UnmappedTable::Source)
        .chain(
            target
                .into_iter()
                .filter(|name| !targets.contains(name))
                .map(UnmappedTable::Target),
        )
        .collect()
}
