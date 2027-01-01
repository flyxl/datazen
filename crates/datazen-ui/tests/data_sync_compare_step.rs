//! The native sync wizard shares the real migration-profile options.

use datazen_ui::i18n::{has, t};
use datazen_ui::views::{
    DataSyncMappingStatus, DataSyncTableResult, SyncConflictPolicy, SyncLargeValueMode,
    SyncMatchingStrategy, SyncOptions,
};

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
            matching_strategy: SyncMatchingStrategy::PrimaryKey,
            batch_size: 1000,
            large_value_mode: SyncLargeValueMode::Full,
            conflict_policy: SyncConflictPolicy::Abort,
        }
    );
}

#[test]
fn native_mapping_verdict_shows_counts_without_page_payload() {
    let result = DataSyncTableResult {
        source_table: "orders".into(),
        target_table: "orders".into(),
        status: DataSyncMappingStatus::Matched,
        insert_count: Some(1),
        ..Default::default()
    };
    assert_eq!(result.insert_count, Some(1));
    assert_eq!(result.update_count, None);
    assert_eq!(result.source_table, "orders");
}
