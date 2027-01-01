//! Independent checks of actual mapping presentation and full-result counters.

use datazen_ui::i18n::has;
use datazen_ui::views::data_sync::data_sync_compare_step::{
    DataSyncMappingStatus, TableDiffFilter,
};
use datazen_ui::views::data_sync::mapping_view::*;
use datazen_ui_api::native_data_sync::TablePair;

#[test]
fn audit_missing_summary_is_not_invented_change_data() {
    let pair = TablePair {
        source_table: "a".into(),
        target_table: "a".into(),
    };
    for filter in [
        TableDiffFilter::Insert,
        TableDiffFilter::Update,
        TableDiffFilter::Delete,
    ] {
        assert!(!table_matches_filter(
            &pair,
            DataSyncMappingStatus::Matched,
            None,
            filter,
            ""
        ));
    }
    assert!(table_matches_filter(
        &pair,
        DataSyncMappingStatus::Matched,
        None,
        TableDiffFilter::Unchanged,
        ""
    ));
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
    let pair = TablePair {
        source_table: "legacy".into(),
        target_table: "modern".into(),
    };
    let matches = |query: &str| {
        table_matches_filter(
            &pair,
            DataSyncMappingStatus::Matched,
            None,
            TableDiffFilter::All,
            &query.to_lowercase(),
        )
    };
    assert!(matches("legacy → modern"));
    assert!(matches("modern"));
    assert!(matches("MODERN"));
    // The NUL key spelling is NOT what the query sees.
    assert!(!matches("\u{0}"));
}
