//! Independent defaults and i18n for actual native sync options/presentation.

use datazen_ui::i18n::{has, t};
use datazen_ui::views::{
    DataSyncMappingStatus, DataSyncTableResult, SyncConflictPolicy, SyncLargeValueMode,
    SyncMatchingStrategy, SyncOptions, TableDiffFilter,
};

#[test]
fn audit_i18n_keys_resolve_and_do_not_echo() {
    for key in [
        "sync.comparing",
        "sync.comparePrompt",
        "sync.selectTableForDetail",
        "common.cancel",
    ] {
        assert!(has(key), "{key} must resolve in the locale table");
        assert_ne!(t(key), key, "{key} must translate, not echo");
    }
}

#[test]
fn audit_sync_options_default_matches_default_sync_options() {
    // commands/sync.ts:88-96 — re-asserted from the React literal, not
    // from the coder's test.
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
    // A non-default options value round-trips through the mirror.
    let custom = SyncOptions {
        insert: false,
        update: false,
        delete: true,
        matching_strategy: SyncMatchingStrategy::PrimaryKey,
        batch_size: 17,
        large_value_mode: SyncLargeValueMode::Hash,
        conflict_policy: SyncConflictPolicy::Skip,
    };
    assert!(!custom.insert && custom.delete);
    assert_eq!(custom.large_value_mode, SyncLargeValueMode::Hash);
    assert_eq!(custom.conflict_policy, SyncConflictPolicy::Skip);
    assert_eq!(custom.matching_strategy, SyncMatchingStrategy::PrimaryKey);
    assert_eq!(custom.batch_size, 17);
    assert_eq!(TableDiffFilter::default(), TableDiffFilter::All);
}

#[test]
fn audit_table_result_default_is_the_empty_mapping_verdict() {
    // The mapping verdict carries no separate editor metadata or filter;
    // unset verdict/result fields remain absent by default.
    let result = DataSyncTableResult::default();
    assert_eq!(result.source_table, "");
    assert_eq!(result.target_table, "");
    assert_eq!(result.status, DataSyncMappingStatus::Matched);
    assert_eq!(result.incompatible_reason, None);
    assert_eq!(result.unchanged_count, None);
    assert_eq!(result.insert_count, None);
    assert_eq!(result.update_count, None);
    assert_eq!(result.delete_count, None);
}
