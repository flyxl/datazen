//! Presentation tests for authoritative Data Sync mapping counts and labels.

use datazen_ui::views::data_sync::data_sync_compare_step::{
    DataSyncMappingStatus, DataSyncTableResult, TableDiffFilter,
};
use datazen_ui::views::data_sync::mapping_view::*;
use datazen_ui_api::native_data_sync::{TablePair, TableSummary};
use std::borrow::Cow;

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

fn summary(
    source: &str,
    target: &str,
    inserts: usize,
    updates: usize,
    deletes: usize,
) -> TableSummary {
    TableSummary {
        table: TablePair {
            source_table: source.into(),
            target_table: target.into(),
        },
        columns: vec![],
        inserts,
        updates,
        deletes,
        unchanged: 800,
    }
}

#[test]
fn row_diff_presence_and_unchanged() {
    let changed = DataSyncTableResult {
        insert_count: Some(1),
        ..Default::default()
    };
    assert!(table_has_row_diffs(&changed));
    assert!(!table_has_row_diffs(&DataSyncTableResult::default()));

    let dirty = summary("dirty", "dirty", 1, 0, 0);
    let clean = summary("clean", "clean", 0, 0, 0);
    assert!(!table_matches_filter(
        &dirty.table,
        DataSyncMappingStatus::Matched,
        Some(&dirty),
        TableDiffFilter::Unchanged,
        ""
    ));
    assert!(table_matches_filter(
        &clean.table,
        DataSyncMappingStatus::Matched,
        Some(&clean),
        TableDiffFilter::Unchanged,
        ""
    ));
    assert!(table_matches_filter(
        &clean.table,
        DataSyncMappingStatus::Matched,
        None,
        TableDiffFilter::Unchanged,
        ""
    ));
    assert!(!table_matches_filter(
        &clean.table,
        DataSyncMappingStatus::Incompatible,
        None,
        TableDiffFilter::Unchanged,
        ""
    ));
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
    assert_eq!(
        display_table_name("src_users", "tgt_users"),
        "src_users → tgt_users"
    );
    let name = String::from("users");
    assert!(
        matches!(display_table_name(&name, "users"), Cow::Borrowed(value)
        if value.as_ptr() == name.as_ptr()),
        "same name borrows the source"
    );
    assert!(matches!(
        display_table_name("", "tgt"),
        Cow::Borrowed("tgt")
    ));
    assert!(matches!(
        display_table_name("src", ""),
        Cow::Borrowed("src")
    ));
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
    use DataSyncMappingStatus::{Disabled, Incompatible, Matched, UnmappedSource, UnmappedTarget};
    use TableDiffFilter::{All, Delete, Insert, Unchanged, Update};
    let dirty = summary("users", "users", 3, 2, 1);
    let clean = summary("audit", "audit", 0, 0, 0);
    let incompatible = TablePair {
        source_table: "legacy".into(),
        target_table: "legacy".into(),
    };
    let unmapped = TablePair {
        source_table: "orphan".into(),
        target_table: "".into(),
    };
    let target_only = TablePair {
        source_table: "".into(),
        target_table: "only_target".into(),
    };
    let matches = |pair: &TablePair, status, counts, filter, query: &str| {
        table_matches_filter(pair, status, counts, filter, &query.to_lowercase())
    };
    for (pair, status, counts) in [
        (&dirty.table, Matched, Some(&dirty)),
        (&clean.table, Matched, Some(&clean)),
        (&incompatible, Incompatible, None),
        (&unmapped, UnmappedSource, None),
        (&target_only, UnmappedTarget, None),
        (&dirty.table, Disabled, Some(&dirty)),
    ] {
        assert!(matches(pair, status, counts, All, ""));
        assert_eq!(
            matches(pair, status, counts, TableDiffFilter::Incompatible, ""),
            status == Incompatible
        );
        for filter in [Insert, Update, Delete] {
            assert_eq!(
                matches(pair, status, counts, filter, ""),
                pair == &dirty.table && status == Matched
            );
        }
        assert_eq!(
            matches(pair, status, counts, Unchanged, ""),
            pair == &clean.table && status == Matched
        );
    }
    assert!(matches(&dirty.table, Matched, Some(&dirty), All, "USE"));
    assert!(!matches(&dirty.table, Matched, Some(&dirty), All, "nope"));
    assert!(matches(&dirty.table, Matched, Some(&dirty), All, ""));
}
