//! Actual mapping-panel presentation over the native comparison verdicts.
//! Counts come from the authoritative comparison; mapping-only rows carry
//! no counts and render as zero until a comparison exists.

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

/// `tableIsUnchanged`: a matched table without row diffs.
pub fn table_is_unchanged(row: &DataSyncTableResult) -> bool {
    row.status == DataSyncMappingStatus::Matched && !table_has_row_diffs(row)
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
pub fn display_table_name(row: &DataSyncTableResult) -> String {
    if !row.source_table.is_empty()
        && !row.target_table.is_empty()
        && row.source_table != row.target_table
    {
        return format!("{} \u{2192} {}", row.source_table, row.target_table);
    }
    if !row.source_table.is_empty() {
        return row.source_table.clone();
    }
    row.target_table.clone()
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

/// `tableMatchesFilter`: the query matches the display name
/// case-insensitively, then the status/diff-count filter applies.
pub fn table_matches_filter(
    row: &DataSyncTableResult,
    filter: TableDiffFilter,
    query: &str,
) -> bool {
    let name = display_table_name(row).to_lowercase();
    if !query.is_empty() && !name.contains(&query.to_lowercase()) {
        return false;
    }
    if filter == TableDiffFilter::All {
        return true;
    }
    if filter == TableDiffFilter::Incompatible {
        return row.status == DataSyncMappingStatus::Incompatible;
    }
    if row.status != DataSyncMappingStatus::Matched {
        return false;
    }
    match filter {
        TableDiffFilter::Insert => row_diff_counts(row).inserts > 0,
        TableDiffFilter::Update => row_diff_counts(row).updates > 0,
        TableDiffFilter::Delete => row_diff_counts(row).deletes > 0,
        TableDiffFilter::Unchanged => table_is_unchanged(row),
        // The two early returns above already handled All and Incompatible.
        TableDiffFilter::All | TableDiffFilter::Incompatible => true,
    }
}
