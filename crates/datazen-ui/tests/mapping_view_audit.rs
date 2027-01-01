//! Independent checks of actual mapping presentation and full-result counters.

use datazen_ui::i18n::has;
use datazen_ui::views::data_sync::data_sync_compare_step::{
    DataSyncMappingStatus, DataSyncTableResult, TableDiffFilter,
};
use datazen_ui::views::data_sync::mapping_view::*;

#[test]
fn audit_absent_mapping_counts_stay_zero() {
    let row = DataSyncTableResult {
        insert_count: Some(501),
        ..Default::default()
    };
    let counts = row_diff_counts(&row);
    assert_eq!(counts.inserts, 501);
    assert_eq!(counts.updates, 0);
    assert_eq!(counts.deletes, 0);
    assert_eq!(counts.unchanged, 0);
}

#[test]
fn audit_every_label_key_resolves_in_the_packs() {
    for status in [
        DataSyncMappingStatus::Matched,
        DataSyncMappingStatus::UnmappedSource,
        DataSyncMappingStatus::UnmappedTarget,
        DataSyncMappingStatus::Disabled,
        DataSyncMappingStatus::Incompatible,
    ] {
        let key = mapping_label_key(status);
        assert!(has(key), "{key} has no zh-CN entry");
    }
}

#[test]
fn audit_the_filter_query_uses_the_display_name_not_the_key() {
    // A renamed pair (src → tgt): the query matches the "src → tgt"
    // spelling, not the bare source table.
    let mut row = DataSyncTableResult::default();
    row.source_table = "legacy".to_string();
    row.target_table = "modern".to_string();
    row.status = DataSyncMappingStatus::Matched;
    assert!(table_matches_filter(&row, TableDiffFilter::All, "legacy \u{2192} modern"));
    assert!(table_matches_filter(&row, TableDiffFilter::All, "modern"));
    // Lowercased name vs uppercased query.
    assert!(table_matches_filter(&row, TableDiffFilter::All, "MODERN"));
    // The NUL key spelling is NOT what the query sees.
    assert!(!table_matches_filter(&row, TableDiffFilter::All, "\u{0}"));
}
