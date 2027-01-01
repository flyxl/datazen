use super::*;
use crate::migration::data_sync::comparison_store::{
    default_comparison_storage_root, LocalComparisonStorageRoot,
};
use crate::migration::data_sync::plan_store::{
    selected_table_page, validate_selection_streaming, ComparisonStorage,
    SyncComparisonPageRequest, SyncRunSelection, SyncSelectionMode, SyncTableSelection,
};
use crate::migration::data_sync::{ChangeOperation, ComparisonResult, RowChange, TableResult};
use crate::shared::id::OrganizationId;
use datazen_driver_api::mock_driver::{MockDriver, MockDriverOptions};
use datazen_driver_api::Value;
use std::time::Duration;

const TEST_ORGANIZATION: &str = "datazen-data-sync-tests";

fn test_scope() -> OrganizationScope {
    OrganizationScope::new(OrganizationId::new(TEST_ORGANIZATION))
}

/// 另一个组织：用来验证越组织访问按「不存在」处理。
fn other_scope() -> OrganizationScope {
    OrganizationScope::new(OrganizationId::new("datazen-data-sync-other"))
}

fn test_root() -> LocalComparisonStorageRoot {
    LocalComparisonStorageRoot::new(
        default_comparison_storage_root(),
        OrganizationId::new(TEST_ORGANIZATION),
    )
}

fn comparison_store(comparison: ComparisonResult) -> ComparisonStorage {
    ComparisonStorage::from_comparison(comparison, &test_root(), &test_scope()).unwrap()
}

fn comparison() -> ComparisonResult {
    let options = SyncOptions::default();
    ComparisonResult::new(vec![TableResult::matched(
        "users",
        "users",
        vec![
            RowChange::insert(
                vec![Value::Integer(1)],
                vec![Some(Value::Integer(1))],
                &options,
            ),
            RowChange::insert(
                vec![Value::Integer(2)],
                vec![Some(Value::Integer(2))],
                &options,
            ),
        ],
    )])
}

fn table_scope(
    excluded_rows: Vec<crate::migration::data_sync::plan_store::SyncSelectionExclusion>,
) -> SyncTableSelection {
    SyncTableSelection {
        source_table: "users".into(),
        target_table: "users".into(),
        selection_mode: SyncSelectionMode::All,
        operations: vec![ChangeOperation::Insert],
        excluded_rows,
    }
}

fn issue(
    store: &InMemorySyncPlanRepository,
    source: &MockDriver,
    target: &MockDriver,
    comparison: ComparisonResult,
    plan_id: Option<String>,
) -> SyncComparisonPreview {
    issue_in(store, &test_scope(), source, target, comparison, plan_id).expect("签发应当成功")
}

/// 在**指定作用域**下签发计划。跨组织用例需要自己指定作用域。
fn issue_in(
    store: &InMemorySyncPlanRepository,
    scope: &OrganizationScope,
    source: &MockDriver,
    target: &MockDriver,
    comparison: ComparisonResult,
    plan_id: Option<String>,
) -> Result<SyncComparisonPreview, String> {
    store.issue(
        scope,
        source,
        target,
        SyncPlanIssue {
            plan_id,
            selection_revision: 1,
            source_db_session_id: "source-session".into(),
            target_db_session_id: "target-session".into(),
            source_database: "source-db".into(),
            target_database: "target-db".into(),
            source_schema: None,
            target_schema: None,
            source_schema_fingerprint: "source-fingerprint".into(),
            target_schema_fingerprint: "target-fingerprint".into(),
            comparison: comparison_store(comparison),
            options: SyncOptions::default(),
            target_read_only_at_preview: false,
        },
    )
}

#[test]
fn comparison_preview_is_summary_only_and_pages_are_cursor_bound() {
    let source = MockDriver::new("postgres", MockDriverOptions::default());
    let target = MockDriver::new("postgres", MockDriverOptions::default());
    let options = SyncOptions::default();
    let rows = (0..205)
        .map(|value| {
            RowChange::insert(
                vec![Value::Integer(value)],
                vec![Some(Value::Integer(value))],
                &options,
            )
        })
        .collect();
    let store = InMemorySyncPlanRepository::new();
    let preview = issue(
        &store,
        &source,
        &target,
        ComparisonResult::new(vec![TableResult::matched("users", "users", rows)]),
        None,
    );
    let summary = &preview.tables[0];
    assert_eq!(summary.insert_count, 205);
    assert_eq!(summary.row_count, 205);
    assert!(summary.first_cursor.is_some());

    let first = super::super::get_comparison_page(
        &store,
        &test_scope(),
        SyncComparisonPageRequest {
            plan_id: preview.plan_id.clone(),
            source_table: "users".into(),
            target_table: "users".into(),
            cursor: summary.first_cursor.clone(),
            limit: Some(2),
        },
    )
    .unwrap();
    assert_eq!(first.rows.len(), 2);
    assert!(first.has_more);
    assert_ne!(first.next_cursor, first.cursor);
    let repeated = super::super::get_comparison_page(
        &store,
        &test_scope(),
        SyncComparisonPageRequest {
            plan_id: preview.plan_id.clone(),
            source_table: "users".into(),
            target_table: "users".into(),
            cursor: first.cursor.clone(),
            limit: Some(2),
        },
    )
    .unwrap();
    assert_eq!(
        serde_json::to_string(&repeated.rows[0].key).unwrap(),
        serde_json::to_string(&first.rows[0].key).unwrap()
    );

    let forged = super::super::get_comparison_page(
        &store,
        &test_scope(),
        SyncComparisonPageRequest {
            plan_id: preview.plan_id.clone(),
            source_table: "users".into(),
            target_table: "users".into(),
            cursor: Some("v1.999.not-a-valid-signature".into()),
            limit: Some(2),
        },
    );
    assert!(forged.is_err());
    assert!(super::super::get_comparison_page(
        &store,
        &test_scope(),
        SyncComparisonPageRequest {
            plan_id: preview.plan_id.clone(),
            source_table: "unknown".into(),
            target_table: "users".into(),
            cursor: None,
            limit: Some(2),
        },
    )
    .is_err());
    assert!(super::super::get_comparison_page(
        &store,
        &test_scope(),
        SyncComparisonPageRequest {
            plan_id: preview.plan_id,
            source_table: "users".into(),
            target_table: "users".into(),
            cursor: None,
            limit: Some(0),
        },
    )
    .is_err());
}

#[test]
fn comparison_page_rejects_claimed_plan_and_overlarge_limit() {
    let source = MockDriver::new("postgres", MockDriverOptions::default());
    let target = MockDriver::new("postgres", MockDriverOptions::default());
    let store = InMemorySyncPlanRepository::new();
    let preview = issue(
        &store,
        &source,
        &target,
        ComparisonResult::new(vec![comparison().tables[0].clone()]),
        None,
    );
    assert!(super::super::get_comparison_page(
        &store,
        &test_scope(),
        SyncComparisonPageRequest {
            plan_id: preview.plan_id.clone(),
            source_table: "users".into(),
            target_table: "users".into(),
            cursor: None,
            limit: Some(super::super::SYNC_COMPARISON_PAGE_MAX_LIMIT + 1),
        },
    )
    .is_err());
    let claimed = store.claim(&test_scope(), &preview.plan_id).unwrap();
    drop(claimed);
    assert!(super::super::get_comparison_page(
        &store,
        &test_scope(),
        SyncComparisonPageRequest {
            plan_id: preview.plan_id,
            source_table: "users".into(),
            target_table: "users".into(),
            cursor: None,
            limit: Some(1),
        },
    )
    .is_err());
}

#[test]
fn indexed_plan_summary_and_page_do_not_call_full_load() {
    let source = MockDriver::new("postgres", MockDriverOptions::default());
    let target = MockDriver::new("postgres", MockDriverOptions::default());
    let large_row = RowChange::insert(
        vec![Value::Integer(7)],
        vec![Some(Value::String("x".repeat(
            crate::migration::data_sync::comparison_store::COMPARISON_MEMORY_LIMIT + 1,
        )))],
        &SyncOptions::default(),
    );
    let store = InMemorySyncPlanRepository::new();
    let preview = issue(
        &store,
        &source,
        &target,
        ComparisonResult::new(vec![
            TableResult::matched("users", "users", vec![large_row]),
            TableResult::matched(
                "orders",
                "orders",
                vec![RowChange::insert(
                    vec![Value::Integer(8)],
                    vec![Some(Value::Integer(8))],
                    &SyncOptions::default(),
                )],
            ),
        ]),
        None,
    );
    let plan = store.peek(&test_scope(), &preview.plan_id).unwrap();
    assert!(plan.comparison.is_spilled());
    assert_eq!(preview.tables[0].row_count, 1);
    let before = plan.comparison.full_load_calls();
    let page = super::super::get_comparison_page(
        &store,
        &test_scope(),
        SyncComparisonPageRequest {
            plan_id: preview.plan_id,
            source_table: "users".into(),
            target_table: "users".into(),
            cursor: None,
            limit: Some(1),
        },
    )
    .unwrap();
    assert_eq!(page.rows.len(), 1);
    assert_eq!(plan.comparison.full_load_calls(), before);
}

#[test]
fn streaming_selection_reads_spilled_rows_in_pages_without_full_load() {
    let source = MockDriver::new("postgres", MockDriverOptions::default());
    let target = MockDriver::new("postgres", MockDriverOptions::default());
    let options = SyncOptions::default();
    let payload =
        "x".repeat(crate::migration::data_sync::comparison_store::COMPARISON_MEMORY_LIMIT + 1);
    let mut rows = Vec::with_capacity(501);
    rows.push(RowChange::insert(
        vec![Value::Integer(0)],
        vec![Some(Value::String(payload))],
        &options,
    ));
    rows.extend((1..=500).map(|key| {
        RowChange::insert(
            vec![Value::Integer(key)],
            vec![Some(Value::Integer(key))],
            &options,
        )
    }));
    let comparison = ComparisonResult::new(vec![TableResult::matched("users", "users", rows)]);
    let store = InMemorySyncPlanRepository::new();
    let preview = store
        .issue(
            &test_scope(),
            source.as_ref(),
            target.as_ref(),
            SyncPlanIssue {
                plan_id: Some("plan-stream".into()),
                selection_revision: 1,
                source_db_session_id: "source-session".into(),
                target_db_session_id: "target-session".into(),
                source_database: "source-db".into(),
                target_database: "target-db".into(),
                source_schema: None,
                target_schema: None,
                source_schema_fingerprint: "source-fingerprint".into(),
                target_schema_fingerprint: "target-fingerprint".into(),
                comparison: comparison_store(comparison),
                options: options.clone(),
                target_read_only_at_preview: false,
            },
        )
        .unwrap();
    let plan = store.peek(&test_scope(), &preview.plan_id).unwrap();
    let selection = SyncRunSelection {
        revision: 1,
        rows: Vec::new(),
        scopes: vec![table_scope(Vec::new())],
    };
    let matcher = validate_selection_streaming(&plan.comparison, &selection, &options).unwrap();
    assert_eq!(plan.comparison.full_load_calls(), 0);
    let table = plan
        .comparison
        .summaries()
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
    let rows = plan
        .comparison
        .load_table_page("users", "users", 500, 1)
        .unwrap();
    let page = selected_table_page(&table, rows, &matcher, &options)
        .unwrap()
        .unwrap();
    assert_eq!(page.rows.len(), 1);
    assert!(matches!(page.rows[0].key.as_slice(), [Value::Integer(500)]));
    assert_eq!(plan.comparison.full_load_calls(), 0);
}

#[test]
fn expired_plan_drops_spilled_comparison_store() {
    let source = MockDriver::new("postgres", MockDriverOptions::default());
    let target = MockDriver::new("postgres", MockDriverOptions::default());
    let large = ComparisonResult::new(vec![TableResult::matched(
        "users",
        "users",
        vec![RowChange::insert(
            vec![Value::Integer(1)],
            vec![Some(Value::String("x".repeat(
                crate::migration::data_sync::comparison_store::COMPARISON_MEMORY_LIMIT + 1,
            )))],
            &SyncOptions::default(),
        )],
    )]);
    let store = InMemorySyncPlanRepository::new();
    let preview = issue(&store, &source, &target, large, None);
    let path = {
        let plan = store.peek(&test_scope(), &preview.plan_id).unwrap();
        plan.comparison.path().unwrap()
    };
    assert!(path.exists());
    store
        .plans()
        .lock()
        .unwrap()
        .get_mut(&plan_key(&test_scope(), &preview.plan_id))
        .unwrap()
        .expires_at = Instant::now() - Duration::from_secs(1);
    assert!(store.peek(&test_scope(), &preview.plan_id).is_err());
    assert!(!path.exists());
}

#[test]
fn claiming_plan_removes_owner_and_cleans_file_after_claimed_handle_drops() {
    let source = MockDriver::new("postgres", MockDriverOptions::default());
    let target = MockDriver::new("postgres", MockDriverOptions::default());
    let large = ComparisonResult::new(vec![TableResult::matched(
        "users",
        "users",
        vec![RowChange::insert(
            vec![Value::Integer(1)],
            vec![Some(Value::String("x".repeat(
                crate::migration::data_sync::comparison_store::COMPARISON_MEMORY_LIMIT + 1,
            )))],
            &SyncOptions::default(),
        )],
    )]);
    let store = InMemorySyncPlanRepository::new();
    let preview = issue(&store, &source, &target, large, None);
    let claimed = store.claim(&test_scope(), &preview.plan_id).unwrap();
    let path = claimed.comparison.path().unwrap();
    assert!(store.peek(&test_scope(), &preview.plan_id).is_err());
    assert!(path.exists());
    drop(claimed);
    assert!(!path.exists());
}

/// CM-05：越组织访问按「不存在」处理——措辞与真正不存在完全一致，
/// 既不返回「无权限」，也不泄漏「存在但无权」。
#[test]
fn another_organization_sees_no_plan_at_all() {
    let source = MockDriver::new("postgres", MockDriverOptions::default());
    let target = MockDriver::new("postgres", MockDriverOptions::default());
    let store = InMemorySyncPlanRepository::new();
    let preview = issue(&store, &source, &target, comparison(), None);

    let missing = store.peek(&other_scope(), "no-such-plan").unwrap_err();
    let cross = store.peek(&other_scope(), &preview.plan_id).unwrap_err();
    assert_eq!(cross, missing, "越组织访问必须与「不存在」同词");
    assert!(!cross.to_lowercase().contains("permission"));
    assert!(!cross.to_lowercase().contains("forbidden"));

    assert!(store.claim(&other_scope(), &preview.plan_id).is_err());
    assert!(store
        .attach_endpoint_identities(
            &other_scope(),
            &preview.plan_id,
            endpoint_identity("source-connection"),
            endpoint_identity("target-connection"),
        )
        .is_err());
    // 越组织的认领不能把计划摘走：它对当前组织依然可见。
    assert!(store.peek(&test_scope(), &preview.plan_id).is_ok());
}

/// D-02：注册表的键**带组织维度**，因此两个组织用**同一个**计划 id 各自
/// 签发时，谁也覆盖不了谁。
///
/// 旧实现的键只有计划 id：第二个组织用同一个 id 签发会**无条件覆盖**另一个
/// 组织的计划，对方那份计划被凭空销毁。键改成 (组织, 计划 id) 之后，
/// 「按组织分区」是**结构**而不是「读出来再比一次 value 上的字段」的约定。
#[test]
fn two_organizations_issue_the_same_plan_id_without_overwriting_each_other() {
    let source = MockDriver::new("postgres", MockDriverOptions::default());
    let target = MockDriver::new("postgres", MockDriverOptions::default());
    let store = InMemorySyncPlanRepository::new();
    let shared_id = "shared-plan-id".to_string();

    let mine = issue(
        &store,
        &source,
        &target,
        comparison(),
        Some(shared_id.clone()),
    );
    let theirs = issue_in(
        &store,
        &other_scope(),
        &source,
        &target,
        comparison(),
        Some(shared_id.clone()),
    )
    .expect("另一个组织用同一个计划 id 签发必须成功——它占的是另一个格子");

    assert_eq!(mine.plan_id, theirs.plan_id);
    // 两份计划各自可见、互不覆盖。
    assert!(store.peek(&test_scope(), &shared_id).is_ok());
    assert!(store.peek(&other_scope(), &shared_id).is_ok());
    // 各自认领自己的那份：认领一个不影响另一个。
    assert!(store.claim(&test_scope(), &shared_id).is_ok());
    assert!(store.peek(&other_scope(), &shared_id).is_ok());
}

/// 一个 (组织, 计划 id) 只能有一份计划：重复签发被**拒绝**，而不是覆盖。
///
/// 计划 id 是「一份不可变计划」的身份；覆盖会让已在审阅中的计划凭空消失。
#[test]
fn a_second_issue_under_the_same_plan_id_is_refused_instead_of_overwriting() {
    let source = MockDriver::new("postgres", MockDriverOptions::default());
    let target = MockDriver::new("postgres", MockDriverOptions::default());
    let store = InMemorySyncPlanRepository::new();
    let shared_id = "one-plan-id".to_string();

    let first = issue(
        &store,
        &source,
        &target,
        comparison(),
        Some(shared_id.clone()),
    );
    let second = issue_in(
        &store,
        &test_scope(),
        &source,
        &target,
        comparison(),
        Some(shared_id.clone()),
    );
    assert!(second.is_err(), "同一个 (组织, 计划 id) 不得签发两次");
    // 拒绝之后，原计划**仍在**：不是被覆盖。
    let plan = store
        .peek(&test_scope(), &shared_id)
        .expect("被拒绝的重复签发不得销毁原计划");
    assert_eq!(plan.selection_revision, first.selection_revision);
}

fn endpoint_identity(connection_id: &str) -> EndpointIdentity {
    EndpointIdentity {
        connection_id: crate::shared::id::ConnectionId::new(connection_id),
        service_key: format!("service:{connection_id}"),
    }
}

/// The plan repository owns the immutable, typed artifact. Repeated reads
/// must not materialize another row matrix, nor let another organization see it.
#[test]
fn artifact_reads_share_one_snapshot_without_cross_organization_or_selection_authority() {
    use crate::migration::data_sync::job::artifact::{
        artifact_digest, ChangeBlock, RelationIdentity,
    };
    use crate::migration::data_sync::Endpoint;
    fn artifact(key: i64) -> ChangeSetArtifact {
        let source = Endpoint::new("source", "source-db", None);
        let target = Endpoint::new("target", "target-db", Some("scope".into()));
        let blocks = vec![ChangeBlock {
            relation: RelationIdentity {
                database: "target-db".into(),
                schema: Some("scope".into()),
                table: "users".into(),
            },
            operation: ChangeOperation::Insert,
            key: vec![Value::Integer(key)],
            before: None,
            after: Some(vec![
                Some(Value::Integer(key)),
                Some(Value::Bytes(vec![3; 4096])),
            ]),
            column_names: vec!["id".into(), "payload".into()],
            pk_columns: vec!["id".into()],
            changed_columns: vec![],
            source_table: "source_users".into(),
        }];
        let digest = artifact_digest(&blocks, &source, &target);
        ChangeSetArtifact {
            plan_id: "same-plan".into(),
            source,
            target,
            family: "fixture".into(),
            mappings: vec![],
            blocks,
            table_meta: vec![],
            structure_fingerprint: "immutable-structure".into(),
            digest,
            created_at: "2027-01-01T00:00:00Z".into(),
        }
    }
    let store = InMemorySyncPlanRepository::new();
    let owner = test_scope();
    let other = other_scope();
    let first_key = 9_007_199_254_740_993;
    store.store_artifact(&owner, artifact(first_key));
    let first = store.load_artifact(&owner, "same-plan").unwrap();
    let repeat = store.load_artifact(&owner, "same-plan").unwrap();
    assert!(Arc::ptr_eq(&first, &repeat));
    assert!(std::ptr::eq(&first.blocks[0], &repeat.blocks[0]));
    assert!(store.load_artifact(&owner, "unknown-plan").is_none());
    assert!(store.load_artifact(&other, "same-plan").is_none());
    store.store_artifact(&other, artifact(first_key + 1));
    let foreign = store.load_artifact(&other, "same-plan").unwrap();
    assert!(!Arc::ptr_eq(&first, &foreign));
    assert_eq!(first.blocks[0].key, vec![Value::Integer(first_key)]);
    assert_eq!(foreign.blocks[0].key, vec![Value::Integer(first_key + 1)]);

    // An explicitly mutable independent copy cannot alter the stored digest
    // or typed payload. Copying is no longer the normal read contract.
    let mut private = Arc::clone(&first);
    Arc::make_mut(&mut private).blocks[0].after = None;
    assert_ne!(private.blocks[0].after, first.blocks[0].after);
    assert!(Arc::ptr_eq(
        &first,
        &store.load_artifact(&owner, "same-plan").unwrap()
    ));

    // As with the old owned read, subsequent repository replacement does not
    // rewrite a snapshot already loaded by a worker.
    store.store_artifact(&owner, artifact(first_key + 2));
    let latest = store.load_artifact(&owner, "same-plan").unwrap();
    assert!(!Arc::ptr_eq(&latest, &first));
    assert_ne!(latest.digest, first.digest);
    assert_eq!(latest.blocks[0].key, vec![Value::Integer(first_key + 2)]);
    assert!(Arc::ptr_eq(
        &foreign,
        &store.load_artifact(&other, "same-plan").unwrap()
    ));

    // A read authorizes no selection. The existing one-use, organization-
    // scoped selection gate remains independent from artifact ownership.
    assert!(store.take_selection(&owner, "same-plan").is_none());
    store.install_selection(
        &owner,
        "same-plan",
        StoredSyncSelection {
            selection: SyncRunSelection {
                revision: 7,
                rows: vec![],
                scopes: vec![],
            },
            options: SyncOptions::default(),
        },
    );
    assert!(store.take_selection(&other, "same-plan").is_none());
    assert_eq!(
        store
            .take_selection(&owner, "same-plan")
            .unwrap()
            .selection
            .revision,
        7
    );
    assert!(store.take_selection(&owner, "same-plan").is_none());
    assert!(Arc::ptr_eq(
        &latest,
        &store.load_artifact(&owner, "same-plan").unwrap()
    ));
}
