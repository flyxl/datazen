//! Shared comparison model, translation keys and table identity.

use datazen_ui::i18n::{has, t};
use datazen_ui::views::{
    table_page_key, DataSyncMappingStatus, DataSyncOperation, DataSyncRowChange,
    DataSyncTableResult, SyncConflictPolicy, SyncLargeValueMode, SyncMatchingStrategy, SyncOptions,
    TableDiffFilter,
};

fn audit_table(source: &str, target: &str) -> DataSyncTableResult {
    DataSyncTableResult {
        source_table: source.to_owned(),
        target_table: target.to_owned(),
        ..DataSyncTableResult::default()
    }
}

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
            matching_strategy: Some(SyncMatchingStrategy::PrimaryKey),
            batch_size: Some(1000),
            large_value_mode: Some(SyncLargeValueMode::Full),
            conflict_policy: Some(SyncConflictPolicy::Abort),
        }
    );
    // A non-default options value round-trips through the mirror.
    let custom = SyncOptions {
        insert: false,
        update: false,
        delete: true,
        matching_strategy: None,
        batch_size: None,
        large_value_mode: Some(SyncLargeValueMode::Hash),
        conflict_policy: Some(SyncConflictPolicy::Skip),
    };
    assert!(!custom.insert && custom.delete);
    assert_eq!(custom.large_value_mode, Some(SyncLargeValueMode::Hash));
    assert_eq!(custom.conflict_policy, Some(SyncConflictPolicy::Skip));
    assert_eq!(custom.matching_strategy, None);
    assert_eq!(TableDiffFilter::default(), TableDiffFilter::All);
}

#[test]
fn audit_table_result_default_is_the_empty_inspect_face() {
    // backend-client dataSync.ts TableResult: every optional face is
    // absent by default; the mirror keeps them Option/empty.
    let result = DataSyncTableResult::default();
    assert_eq!(result.source_table, "");
    assert_eq!(result.target_table, "");
    assert_eq!(result.status, DataSyncMappingStatus::Matched);
    assert_eq!(result.incompatible_reason, None);
    assert!(result.warnings.is_empty());
    assert!(result.columns.is_empty());
    assert!(result.column_types.is_empty());
    assert!(result.primary_keys.is_empty());
    assert_eq!(result.unchanged_count, None);
    assert_eq!(result.insert_count, None);
    assert_eq!(result.update_count, None);
    assert_eq!(result.delete_count, None);
    assert_eq!(result.row_count, None);
    assert_eq!(result.page_size, None);
    assert_eq!(result.first_cursor, None);
    assert_eq!(result.has_more, None);
    assert!(result.rows.is_empty());
}

#[test]
fn audit_row_change_round_trips_through_the_mirror() {
    let change = DataSyncRowChange {
        operation: DataSyncOperation::Update,
        key: vec![serde_json::Value::from("cust-7")],
        source_row: Some(vec![serde_json::Value::from(1), serde_json::Value::Null]),
        target_row: Some(vec![serde_json::Value::from(2), serde_json::Value::Null]),
        changed_columns: vec!["balance".to_owned()],
        selected: true,
    };
    // A JSON null cell rides as Value::Null inside the row vector.
    assert_eq!(
        change.source_row.as_ref().unwrap()[1],
        serde_json::Value::Null
    );
    assert_eq!(change.changed_columns, vec!["balance".to_owned()]);
    assert!(change.selected);
    let mut result = audit_table("customers", "customers");
    result.rows = vec![change];
    assert_eq!(result.rows.len(), 1);
    assert_eq!(result.rows[0].operation, DataSyncOperation::Update);
}

// ---------------------------------------------------------------------------
// Pure derivations — values chosen independently of the coder's tests
// ---------------------------------------------------------------------------

#[test]
fn audit_table_page_key_is_nul_separated() {
    // mappingView.ts:74-79: `${source}\u0000${target}`.
    let key = table_page_key("customers", "customers_archive");
    assert_eq!(key, "customers\u{0}customers_archive");
    assert_eq!(key.len(), "customers".len() + 1 + "customers_archive".len());
    assert_eq!(key.chars().filter(|c| *c == '\u{0}').count(), 1);
    // No separator collision: pairs that concat identically stay apart.
    assert_ne!(table_page_key("ab", "c"), table_page_key("a", "bc"));
    assert_ne!(table_page_key("orders", "a"), table_page_key("orders", "b"));
    // (A NUL *inside* a table name could still collide — out of contract:
    // database identifiers cannot contain NUL.)
    assert_eq!(table_page_key("", "only-target"), "\u{0}only-target");
}
