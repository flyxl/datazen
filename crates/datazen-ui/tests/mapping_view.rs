//! Presentation tests for authoritative Data Sync mapping counts and labels.

use datazen_ui::views::data_sync::data_sync_compare_step::{
    DataSyncMappingStatus, DataSyncTableResult, TableDiffFilter,
};
use datazen_ui::views::data_sync::mapping_view::*;

#[test]
fn authoritative_counts_are_not_reconstructed_from_pages() {
    let row = DataSyncTableResult {
        insert_count: Some(700),
        update_count: Some(3),
        delete_count: Some(2),
        unchanged_count: Some(800),
        ..Default::default()
    };
    assert_eq!(
        row_diff_counts(&row),
        RowDiffCounts { inserts: 700, updates: 3, deletes: 2, unchanged: 800 }
    );
    assert_eq!(row_diff_counts(&DataSyncTableResult::default()), RowDiffCounts::default());
}

#[test]
fn row_diff_presence_and_unchanged() {
    let mut changed = DataSyncTableResult::default();
    changed.status = DataSyncMappingStatus::Matched;
    changed.insert_count = Some(1);
    assert!(table_has_row_diffs(&changed));
    assert!(!table_is_unchanged(&changed));

    // Matched with no diffs: unchanged.
    let mut clean = DataSyncTableResult::default();
    clean.status = DataSyncMappingStatus::Matched;
    assert!(!table_has_row_diffs(&clean));
    assert!(table_is_unchanged(&clean));

    // A non-matched table is never "unchanged" by this predicate.
    let mut incompatible = DataSyncTableResult::default();
    incompatible.status = DataSyncMappingStatus::Incompatible;
    assert!(!table_is_unchanged(&incompatible));
}

#[test]
fn the_label_keys_map_one_to_one() {
    assert_eq!(mapping_label_key(DataSyncMappingStatus::Matched), "sync.mappingMatched");
    assert_eq!(
        mapping_label_key(DataSyncMappingStatus::UnmappedSource),
        "sync.mappingUnmappedSource"
    );
    assert_eq!(
        mapping_label_key(DataSyncMappingStatus::UnmappedTarget),
        "sync.mappingUnmappedTarget"
    );
    assert_eq!(mapping_label_key(DataSyncMappingStatus::Disabled), "sync.mappingDisabled");
    assert_eq!(
        mapping_label_key(DataSyncMappingStatus::Incompatible),
        "sync.mappingIncompatible"
    );
}

#[test]
fn display_names_follow_the_arrow_rule() {
    let mut both = DataSyncTableResult::default();
    both.source_table = "src_users".to_string();
    both.target_table = "tgt_users".to_string();
    assert_eq!(display_table_name(&both), "src_users \u{2192} tgt_users");

    // Same name on both sides: one spelling.
    let mut same = DataSyncTableResult::default();
    same.source_table = "users".to_string();
    same.target_table = "users".to_string();
    assert_eq!(display_table_name(&same), "users");

    // Only the target exists.
    let mut target_only = DataSyncTableResult::default();
    target_only.target_table = "tgt".to_string();
    assert_eq!(display_table_name(&target_only), "tgt");
}

#[test]
fn mapping_summary_buckets_the_statuses() {
    let mut matched = DataSyncTableResult::default();
    matched.status = DataSyncMappingStatus::Matched;
    matched.insert_count = Some(2);
    matched.update_count = Some(5);

    let mut incompatible = DataSyncTableResult::default();
    incompatible.status = DataSyncMappingStatus::Incompatible;

    let mut unmapped_source = DataSyncTableResult::default();
    unmapped_source.status = DataSyncMappingStatus::UnmappedSource;

    let mut unmapped_target = DataSyncTableResult::default();
    unmapped_target.status = DataSyncMappingStatus::UnmappedTarget;

    let mut disabled = DataSyncTableResult::default();
    disabled.status = DataSyncMappingStatus::Disabled;

    let rows = [matched, incompatible, unmapped_source, unmapped_target, disabled];
    let summary = summarize_mappings(&rows);
    assert_eq!(
        (summary.matched, summary.incompatible, summary.unmapped, summary.disabled),
        (1, 1, 2, 1)
    );
}

#[test]
fn the_filter_applies_query_then_status_then_counts() {
    let mut matched_dirty = DataSyncTableResult::default();
    matched_dirty.source_table = "users".to_string();
    matched_dirty.status = DataSyncMappingStatus::Matched;
    matched_dirty.insert_count = Some(3);

    let mut incompatible = DataSyncTableResult::default();
    incompatible.source_table = "legacy".to_string();
    incompatible.status = DataSyncMappingStatus::Incompatible;

    let mut clean = DataSyncTableResult::default();
    clean.source_table = "audit".to_string();
    clean.status = DataSyncMappingStatus::Matched;

    let mut unmapped = DataSyncTableResult::default();
    unmapped.source_table = "orphan".to_string();
    unmapped.status = DataSyncMappingStatus::UnmappedSource;

    // all: everything passes without a query.
    for row in [&matched_dirty, &incompatible, &clean, &unmapped] {
        assert!(table_matches_filter(row, TableDiffFilter::All, ""));
    }
    // incompatible: only the incompatible one.
    assert!(table_matches_filter(&incompatible, TableDiffFilter::Incompatible, ""));
    assert!(!table_matches_filter(&matched_dirty, TableDiffFilter::Incompatible, ""));
    // insert: only the dirty one; unmapped is not MATCHED so fails outright.
    assert!(table_matches_filter(&matched_dirty, TableDiffFilter::Insert, ""));
    assert!(!table_matches_filter(&clean, TableDiffFilter::Insert, ""));
    assert!(!table_matches_filter(&unmapped, TableDiffFilter::Insert, ""));
    // unchanged: only the clean matched one.
    assert!(table_matches_filter(&clean, TableDiffFilter::Unchanged, ""));
    assert!(!table_matches_filter(&matched_dirty, TableDiffFilter::Unchanged, ""));

    // The query matches the display name case-insensitively.
    assert!(table_matches_filter(&matched_dirty, TableDiffFilter::All, "USE"));
    assert!(!table_matches_filter(&matched_dirty, TableDiffFilter::All, "nope"));
    // An empty query never filters.
    assert!(table_matches_filter(&matched_dirty, TableDiffFilter::All, ""));
}
