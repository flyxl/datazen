use super::*;
use crate::storage::AdminStore;

fn store() -> Arc<AdminStore> {
    let store = AdminStore::open_in_memory().expect("store");
    store.migrate().expect("migrate");
    Arc::new(store)
}

fn seed_profile(store: &AdminStore, revision: i64) {
    let conn = store.lock_for_adapter().expect("lock");
    conn.execute(
        "INSERT INTO connection_profile (organization_id, connection_id, name, driver_id,
                                             config_revision, credential_revision,
                                             initial_namespace_json, created_at, updated_at)
             VALUES ('org-a', 'conn-1', 'n', 'postgres', ?1, 1, '[]', '2026-01-01T00:00:00.000Z',
                     '2026-01-01T00:00:00.000Z')",
        [revision],
    )
    .expect("seed");
}

/// CAS 成功：revision 前进、正文替换、updated_at 规范化。
#[test]
fn cas_writes_only_when_the_expected_revision_matches() {
    let store = store();
    seed_profile(&store, 3);
    let cas = ProfileConfigCas::new(store.clone());
    let next = serde_json::json!({"pool": {"max": 4}});
    let snapshot = cas
        .compare_and_swap(
            "org-a",
            "conn-1",
            3,
            &next,
            Timestamp::new("2026-01-02T03:04:05.678Z"),
        )
        .expect("cas");
    assert_eq!(snapshot.config_revision, 4);
    assert_eq!(snapshot.updated_at, "2026-01-02T03:04:05.678Z");
    let reread = cas.read("org-a", "conn-1").expect("read").expect("row");
    assert_eq!(reread.config_revision, 4);
    assert_eq!(reread.driver_options_json, r#"{"pool":{"max":4}}"#);
}

/// CAS 冲突：版本不匹配拒绝且不覆盖写，错误携带当前版本。
#[test]
fn a_stale_expected_revision_is_rejected_without_overwriting() {
    let store = store();
    seed_profile(&store, 7);
    let cas = ProfileConfigCas::new(store.clone());
    let error = cas
        .compare_and_swap(
            "org-a",
            "conn-1",
            5,
            &serde_json::json!({}),
            Timestamp::new("2026-01-01T00:00:00.000Z"),
        )
        .expect_err("conflict");
    match &error {
        ConfigCasFailure::RevisionConflict { expected, current } => {
            assert_eq!(*expected, 5);
            assert_eq!(*current, 7);
        }
        other => panic!("expected revision conflict, got {other:?}"),
    }
    let wire = error.to_api_error();
    assert_eq!(
        wire.code,
        datazen::shared::error::ApiErrorCode::ConfigRevisionMismatch
    );
    // 未覆盖写：正文与版本都保持原样。
    let reread = cas.read("org-a", "conn-1").expect("read").expect("row");
    assert_eq!(reread.config_revision, 7);
    assert_eq!(reread.driver_options_json, "{}");
}

/// 行不存在（含越组织）：`NotFound` 而不是冲突。
#[test]
fn an_unknown_row_is_not_found_not_a_conflict() {
    let store = store();
    seed_profile(&store, 1);
    let cas = ProfileConfigCas::new(store);
    let error = cas
        .compare_and_swap(
            "org-b",
            "conn-1",
            1,
            &serde_json::json!({}),
            Timestamp::new("2026-01-01T00:00:00.000Z"),
        )
        .expect_err("not found");
    assert!(matches!(error, ConfigCasFailure::NotFound { .. }));
    assert_eq!(
        error.to_api_error().code,
        datazen::shared::error::ApiErrorCode::NotFound
    );
}
