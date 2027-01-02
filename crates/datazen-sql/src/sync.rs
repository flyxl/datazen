//! Table mapping vocabulary shared by Data Sync domains and their clients.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum MatchingStrategy {
    #[default]
    PrimaryKey,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum LargeValueMode {
    #[default]
    Full,
    Hash,
}

/// Behaviour when an UPDATE or DELETE no longer matches the target row that
/// was captured during comparison.
///
/// `Abort` is deliberately the default. `Skip` is useful for long-running
/// synchronizations where independent rows may continue after a concurrent
/// edit. `Force` only removes the optimistic target-row predicate from
/// UPDATE/DELETE; INSERT conflicts remain database errors.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum ConflictPolicy {
    #[default]
    Abort,
    Skip,
    Force,
}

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
pub fn unmapped_tables<'a, 'b, S, T, P>(
    source: S,
    target: T,
    pairs: P,
) -> impl Iterator<Item = UnmappedTable<'a>> + use<'a, 'b, S, T, P>
where
    S: IntoIterator<Item = &'a str>,
    T: IntoIterator<Item = &'a str>,
    P: IntoIterator<Item = (&'b str, &'b str)>,
{
    let pairs = pairs.into_iter();
    let mut sources = HashSet::with_capacity(pairs.size_hint().0);
    let mut targets = HashSet::new();
    for (source, target) in pairs {
        sources.insert(source);
        if !target.is_empty() {
            targets.insert(target);
        }
    }
    source
        .into_iter()
        .filter(move |name| !sources.contains(name))
        .map(UnmappedTable::Source)
        .chain(
            target
                .into_iter()
                .filter(move |name| !targets.contains(name))
                .map(UnmappedTable::Target),
        )
}
