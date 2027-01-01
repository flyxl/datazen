//! Actual mapping-panel presentation over the native comparison verdicts.
//! Counts come from the authoritative comparison; mapping-only rows carry
//! no counts and render as zero until a comparison exists.

use datazen_ui_api::native_data_sync::{TablePair, TableSummary};
use std::borrow::Cow;

use crate::views::data_sync::data_sync_compare_step::{
    DataSyncMappingStatus, DataSyncTableResult, TableDiffFilter,
};

/// The four row-diff counters of one table result.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RowDiffCounts {
    pub inserts: usize,
    pub updates: usize,
    pub deletes: usize,
    pub unchanged: usize,
}

/// The host has already counted the full result. Never rescan a visible page.
pub fn row_diff_counts(row: &DataSyncTableResult) -> RowDiffCounts {
    RowDiffCounts {
        inserts: row.insert_count.unwrap_or(0),
        updates: row.update_count.unwrap_or(0),
        deletes: row.delete_count.unwrap_or(0),
        unchanged: row.unchanged_count.unwrap_or(0),
    }
}

/// `tableHasRowDiffs`: any of the three change kinds present.
pub fn table_has_row_diffs(row: &DataSyncTableResult) -> bool {
    let counts = row_diff_counts(row);
    counts.inserts + counts.updates + counts.deletes > 0
}

/// `mappingLabelKey`: the zh-CN key of one mapping status's label.
pub fn mapping_label_key(status: DataSyncMappingStatus) -> &'static str {
    match status {
        DataSyncMappingStatus::Matched => "sync.mappingMatched",
        DataSyncMappingStatus::UnmappedSource => "sync.mappingUnmappedSource",
        DataSyncMappingStatus::UnmappedTarget => "sync.mappingUnmappedTarget",
        DataSyncMappingStatus::Disabled => "sync.mappingDisabled",
        DataSyncMappingStatus::Incompatible => "sync.mappingIncompatible",
    }
}

/// `displayTableName`: `source → target` when both exist and differ;
/// whichever exists otherwise.
pub fn display_table_name<'a>(source: &'a str, target: &'a str) -> Cow<'a, str> {
    if !source.is_empty() && !target.is_empty() && source != target {
        Cow::Owned(format!("{source} → {target}"))
    } else if !source.is_empty() {
        Cow::Borrowed(source)
    } else {
        Cow::Borrowed(target)
    }
}

/// `summarizeMappings`: the four status buckets of the mapping step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MappingSummary {
    pub matched: usize,
    pub incompatible: usize,
    pub unmapped: usize,
    pub disabled: usize,
}

pub fn summarize_mappings(rows: &[DataSyncTableResult]) -> MappingSummary {
    let mut summary = MappingSummary::default();
    for row in rows {
        match row.status {
            DataSyncMappingStatus::Matched => summary.matched += 1,
            DataSyncMappingStatus::Incompatible => summary.incompatible += 1,
            DataSyncMappingStatus::UnmappedSource | DataSyncMappingStatus::UnmappedTarget => {
                summary.unmapped += 1
            }
            DataSyncMappingStatus::Disabled => summary.disabled += 1,
        }
    }
    summary
}

pub use super::data_sync_compare_step::CompareSummaryStats;

/// The caller folds the typed search text once for the entire table list.
/// A blank search needs no display name, and the counts remain in the
/// authoritative summary rather than a copied presentation record.
pub fn table_matches_filter(
    pair: &TablePair,
    status: DataSyncMappingStatus,
    summary: Option<&TableSummary>,
    filter: TableDiffFilter,
    normalized_query: &str,
) -> bool {
    if !normalized_query.is_empty()
        && !display_table_name(&pair.source_table, &pair.target_table)
            .to_lowercase()
            .contains(normalized_query)
    {
        return false;
    }
    use DataSyncMappingStatus::Matched;
    use TableDiffFilter::*;
    match (status, filter) {
        (_, All) | (DataSyncMappingStatus::Incompatible, Incompatible) => true,
        (Matched, Insert) => summary.is_some_and(|table| table.inserts > 0),
        (Matched, Update) => summary.is_some_and(|table| table.updates > 0),
        (Matched, Delete) => summary.is_some_and(|table| table.deletes > 0),
        (Matched, Unchanged) => summary
            .is_none_or(|table| table.inserts == 0 && table.updates == 0 && table.deletes == 0),
        _ => false,
    }
}
