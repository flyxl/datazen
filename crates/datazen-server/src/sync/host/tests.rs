use super::*;
use datazen::migration::data_sync::{
    job::artifact::{artifact_digest, ColumnMeta, RelationIdentity, TableMeta},
    plan_store::{
        InMemorySyncPlanRepository, StoredSyncSelection, SyncRunSelection, SyncSelectedRow,
    },
    ChangeOperation, Endpoint, SyncOptions, TableMapping,
};
use datazen::shared::id::OrganizationId;
use datazen_driver_api::Value;

#[tokio::test]
async fn artifact_sharing_never_grants_another_owner_or_replays_a_consumed_revision() {
    let repo = Arc::new(InMemorySyncPlanRepository::new());
    let scope = OrganizationScope::new(OrganizationId::new("sync-artifact-owner"));
    let other_scope = OrganizationScope::new(OrganizationId::new("sync-artifact-other"));
    let owner = ServerSyncArtifacts::new(repo.clone(), scope.clone());
    let outsider = ServerSyncArtifacts::new(repo.clone(), other_scope);
    let source = Endpoint::new("source-session", "source-db", Some("source-schema".into()));
    let target = Endpoint::new("target-session", "target-db", Some("target-schema".into()));
    let relation = RelationIdentity {
        database: target.database.clone(),
        schema: target.schema.clone(),
        table: "target_users".into(),
    };
    let key = Value::Integer(9_007_199_254_740_993);
    let blocks = vec![ChangeBlock {
        relation: relation.clone(),
        operation: ChangeOperation::Insert,
        key: vec![key.clone()],
        before: None,
        after: Some(vec![Some(key.clone()), Some(Value::String("exact".into()))]),
        column_names: vec!["id".into(), "name".into()],
        pk_columns: vec!["id".into()],
        changed_columns: vec![],
        source_table: "source_users".into(),
    }];
    let digest = artifact_digest(&blocks, &source, &target);
    let artifact = ChangeSetArtifact {
        plan_id: "once".into(),
        source,
        target,
        family: "fixture".into(),
        mappings: vec![TableMapping::mapped("source_users", "target_users")],
        blocks,
        table_meta: vec![TableMeta {
            relation,
            columns: vec![
                ColumnMeta {
                    name: "id".into(),
                    data_type: "BIGINT".into(),
                },
                ColumnMeta {
                    name: "name".into(),
                    data_type: "TEXT".into(),
                },
            ],
            pk_columns: vec!["id".into()],
            unchanged_count: 0,
            source_filter: None,
        }],
        structure_fingerprint: "exact-structure".into(),
        digest: digest.clone(),
        created_at: "2027-01-01T00:00:00Z".into(),
    };
    owner.store_artifact(artifact).await.unwrap();
    let first = owner.load_artifact("once").await.unwrap().unwrap();
    let again = owner.load_artifact("once").await.unwrap().unwrap();
    assert!(Arc::ptr_eq(&first, &again));
    assert!(outsider.load_artifact("once").await.unwrap().is_none());
    assert!(owner.load_artifact("expired").await.unwrap().is_none());

    let reviewed_selection = || StoredSyncSelection {
        selection: SyncRunSelection {
            revision: 7,
            rows: vec![SyncSelectedRow {
                source_table: "source_users".into(),
                target_table: "target_users".into(),
                operation: ChangeOperation::Insert,
                key: vec![key.clone()],
            }],
            scopes: vec![],
        },
        options: SyncOptions::default(),
    };
    repo.install_selection(&scope, "once", reviewed_selection());
    assert!(outsider.selection("once", 7).await.is_err());
    assert!(owner.selection("once", 6).await.is_err());
    // Existing stale-revision contract consumes that one review.
    assert!(owner.selection("once", 7).await.is_err());

    // Explicit separately installed review for this fixture. The same
    // authoritative row is selected, and cannot execute a second time.
    repo.install_selection(&scope, "once", reviewed_selection());
    let selected = owner.selection("once", 7).await.unwrap();
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].key, vec![key]);
    assert_eq!(
        serde_json::to_vec(&selected[0]).unwrap(),
        serde_json::to_vec(&first.blocks[0]).unwrap()
    );
    assert!(owner.selection("once", 7).await.is_err());
    assert_eq!(first.digest, digest);
    assert!(Arc::ptr_eq(
        &first,
        &owner.load_artifact("once").await.unwrap().unwrap()
    ));
}
