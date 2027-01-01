use super::*;
use datazen::migration::data_sync::{job::artifact::RelationIdentity, ChangeOperation};
use datazen_driver_api::Value;

fn fixture(selected_indices: Vec<usize>, count: usize) -> Artifact {
    let mut full = ChangeSetArtifact {
        plan_id: "plan-fixture".into(),
        source: Endpoint::new("source-session", "source-db", Some("source-schema".into())),
        target: Endpoint::new("target-session", "target-db", Some("target-schema".into())),
        family: "fixture".into(),
        mappings: Vec::new(),
        blocks: (0..count)
            .map(|i| {
                let id = 9_007_199_254_740_993_i64 + i as i64;
                ChangeBlock {
                    relation: RelationIdentity {
                        database: "target-db".into(),
                        schema: Some("target-schema".into()),
                        table: if i < count / 2 { "a" } else { "b" }.into(),
                    },
                    operation: ChangeOperation::Update,
                    key: vec![Value::Integer(id)],
                    before: Some(vec![
                        Some(Value::Integer(id)),
                        None,
                        Some(Value::Bytes(vec![0x42; 4096])),
                    ]),
                    after: Some(vec![
                        Some(Value::Integer(id)),
                        Some(Value::Json(serde_json::json!({"note":"测试","exact":id}))),
                        Some(Value::Bytes(vec![0x99; 4096])),
                    ]),
                    column_names: vec!["id".into(), "note".into(), "payload".into()],
                    pk_columns: vec!["id".into()],
                    changed_columns: vec!["note".into(), "payload".into()],
                    source_table: "source_table".into(),
                }
            })
            .collect(),
        table_meta: Vec::new(),
        structure_fingerprint: "fixture-structure".into(),
        digest: String::new(),
        created_at: "2026-01-01T00:00:00Z".into(),
    };
    full.digest = artifact_digest(&full.blocks, &full.source, &full.target);
    Artifact {
        full: Arc::new(full),
        selected_indices,
    }
}

#[test]
fn selection_reads_original_sparse_typed_blocks_without_retaining_another_copy() {
    let artifact = fixture(vec![1, 98, 101, 199], 200);
    let digest = artifact.full.digest.clone();
    let selection = futures_executor::block_on(artifact.selection("plan-fixture", 1)).unwrap();
    let old: Vec<_> = [1, 98, 101, 199]
        .into_iter()
        .map(|i| artifact.full.blocks[i].clone())
        .collect();
    assert_eq!(
        serde_json::to_vec(&selection).unwrap(),
        serde_json::to_vec(&old).unwrap()
    );
    assert_eq!(selection.len(), 4);
    assert_eq!(selection[0].key, [Value::Integer(9_007_199_254_740_994)]);
    assert_eq!(selection[3].relation.table, "b");
    assert_eq!(selection[0].before.as_ref().unwrap()[1], None);
    assert_eq!(
        selection[0].after.as_ref().unwrap()[1],
        Some(Value::Json(
            serde_json::json!({"note":"测试","exact":9_007_199_254_740_994_i64})
        ))
    );
    // All immutable evidence and digest remain identical across repeated reads.
    assert_eq!(artifact.full.digest, digest);
    assert_eq!(
        artifact_digest(
            &artifact.full.blocks,
            &artifact.full.source,
            &artifact.full.target
        ),
        digest
    );
    let again = futures_executor::block_on(artifact.selection("plan-fixture", 1)).unwrap();
    assert_eq!(
        serde_json::to_vec(&again).unwrap(),
        serde_json::to_vec(&selection).unwrap()
    );
    let full = futures_executor::block_on(artifact.load_artifact("plan-fixture"))
        .unwrap()
        .unwrap();
    assert_eq!(full.digest, digest);
    assert_eq!(full.blocks.len(), 200);
    assert!(Arc::ptr_eq(&full, &artifact.full));
    let again = futures_executor::block_on(artifact.load_artifact("plan-fixture"))
        .unwrap()
        .unwrap();
    assert!(Arc::ptr_eq(&full, &again));
    assert!(
        futures_executor::block_on(artifact.load_artifact("different"))
            .unwrap()
            .is_none()
    );

    // Lower bound of the removed selected clone: row bytes and block-array
    // storage only, excluding JSON/string/nested vector allocations.
    let former_bytes = old.capacity() * std::mem::size_of::<ChangeBlock>()
        + old
            .iter()
            .flat_map(|b| [&b.before, &b.after])
            .filter_map(Option::as_ref)
            .flat_map(|row| row.iter())
            .filter_map(|v| match v {
                Some(Value::Bytes(bytes)) => Some(bytes.capacity()),
                _ => None,
            })
            .sum::<usize>();
    let index_bytes = artifact.selected_indices.capacity() * std::mem::size_of::<usize>();
    assert!(former_bytes > index_bytes);
    println!("Extra selected retention lower bound: {former_bytes} -> {index_bytes} bytes (4 selected of 200 typed rows)");
}

#[test]
fn selection_preserves_owner_revision_and_rejects_corrupt_indices() {
    let artifact = fixture(vec![0, 2], 3);
    for (plan, revision) in [("other", 1), ("plan-fixture", 0), ("plan-fixture", 2)] {
        assert!(futures_executor::block_on(artifact.selection(plan, revision)).is_err());
    }
    for indices in [[0, 0], [2, 1], [0, 3], [0, usize::MAX]] {
        let corrupt = fixture(indices.to_vec(), 3);
        assert!(futures_executor::block_on(corrupt.selection("plan-fixture", 1)).is_err());
    }
    // User-facing Plan::preview already refuses an empty selection; the
    // internal artifact contract still returns the empty subset unchanged.
    let empty = fixture(Vec::new(), 3);
    assert!(
        futures_executor::block_on(empty.selection("plan-fixture", 1))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn post_apply_table_pairs_borrow_only_reviewed_blocks_and_reject_corrupt_indices() {
    let artifact = fixture(vec![1, 98], 200);
    let selected = selected_blocks(&artifact.full, &artifact.selected_indices)
        .unwrap()
        .collect::<Vec<_>>();
    assert!(std::ptr::eq(selected[0], &artifact.full.blocks[1]));
    assert!(std::ptr::eq(selected[1], &artifact.full.blocks[98]));
    let tables = selected
        .iter()
        .map(|block| (block.source_table.as_str(), block.relation.table.as_str()))
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(
        tables,
        std::collections::HashSet::from([("source_table", "a")])
    );
    assert!(!tables.contains(&("source_table", "b")));
    for invalid in [&[1, 1][..], &[98, 1], &[200], &[1, 200]] {
        assert!(selected_blocks(&artifact.full, invalid).is_none());
    }
    assert_eq!(selected_blocks(&artifact.full, &[]).unwrap().count(), 0);
}
