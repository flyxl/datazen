//! Shared comparison model, translation keys and table identity.

use datazen_ui::i18n::{has, t};
use datazen_ui::views::{
    table_page_key, DataSyncMappingStatus, DataSyncOperation, DataSyncRowChange,
    DataSyncTableResult, SyncConflictPolicy, SyncLargeValueMode, SyncMatchingStrategy, SyncOptions,
};

fn table(source: &str, target: &str) -> DataSyncTableResult {
    DataSyncTableResult {
        source_table: source.to_owned(),
        target_table: target.to_owned(),
        ..DataSyncTableResult::default()
    }
}

fn row_change(operation: DataSyncOperation) -> DataSyncRowChange {
    DataSyncRowChange {
        operation,
        key: vec![serde_json::Value::from(1)],
        source_row: None,
        target_row: None,
        changed_columns: Vec::new(),
        selected: false,
    }
}

#[test]
fn the_i18n_keys_the_step_asks_for_resolve() {
    for key in [
        "sync.comparing",
        "sync.comparePrompt",
        "sync.selectTableForDetail",
        "common.cancel",
    ] {
        assert!(has(key), "{key} must be in the zh-CN locale table");
        assert_ne!(t(key), key, "{key} must not echo the key");
    }
}

#[test]
fn sync_options_default_is_the_react_default() {
    // commands/sync.ts:88-96 DEFAULT_SYNC_OPTIONS.
    assert_eq!(
        SyncOptions::default(),
        SyncOptions {
            insert: true,
            update: true,
            delete: false,
            matching_strategy: Some(SyncMatchingStrategy::PrimaryKey),
            batch_size: Some(1000),
            large_value_mode: Some(SyncLargeValueMode::Full),
            conflict_policy: Some(SyncConflictPolicy::Abort),
        }
    );
}

#[test]
fn table_page_key_joins_with_nul() {
    // mappingView.ts:74-79.
    assert_eq!(table_page_key("orders", "orders"), "orders\u{0}orders");
    assert_eq!(table_page_key("", ""), "\u{0}");
    // The NUL separator is what keeps pairs apart: without it, "a"+"bc"
    // and "ab"+"c" would collide; with it they cannot.
    assert_ne!(table_page_key("a", "bc"), table_page_key("ab", "c"));
}

#[test]
fn table_result_defaults_carry_the_preview_face() {
    // The frontend TableResult spans the inspect face (rows) and the
    // preview face (counts/paging); the mirror keeps both optional.
    let mut result = table("orders", "orders");
    result.rows = vec![
        row_change(DataSyncOperation::Insert),
        row_change(DataSyncOperation::Unchanged),
    ];
    result.insert_count = Some(1);
    result.status = DataSyncMappingStatus::Matched;
    assert_eq!(result.rows.len(), 2);
    assert_eq!(result.insert_count, Some(1));
    assert_eq!(result.page_size, None);
    assert_eq!(result.first_cursor, None);
    assert_eq!(result.has_more, None);
}
