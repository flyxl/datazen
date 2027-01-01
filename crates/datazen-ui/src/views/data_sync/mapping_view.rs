//! Borrow the actual mapping verdicts and full comparison summaries.

use datazen_ui_api::native_data_sync::{MappingInspection, TablePair, TableSummary};
use std::{borrow::Cow, collections::HashSet};

use crate::views::data_sync::data_sync_compare_step::{DataSyncMappingStatus, TableDiffFilter};

/// Local exclusions dim a row and turn an otherwise matched verdict into Disabled.
pub fn mapping_status(
    row: &MappingInspection,
    disabled: &HashSet<String>,
) -> DataSyncMappingStatus {
    if row.status == DataSyncMappingStatus::Matched && disabled.contains(&row.table.source_table) {
        DataSyncMappingStatus::Disabled
    } else {
        row.status
    }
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

pub fn summarize_mappings(
    statuses: impl IntoIterator<Item = DataSyncMappingStatus>,
) -> MappingSummary {
    let mut summary = MappingSummary::default();
    for status in statuses {
        match status {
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
