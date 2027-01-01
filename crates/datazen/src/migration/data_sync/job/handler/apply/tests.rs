use super::{
    build_batches, take_row_parts, ChangeBlock, ChangeOperation, RelationIdentity, SyncOptions,
};
use crate::migration::data_sync::model::{Row, RowChange};
use datazen_driver_api::Value;
use sha2::{Digest, Sha256};

fn block(
    database: &str,
    schema: Option<&str>,
    table: &str,
    operation: ChangeOperation,
    key: i64,
) -> ChangeBlock {
    ChangeBlock {
        relation: RelationIdentity {
            database: database.into(),
            schema: schema.map(str::to_owned),
            table: table.into(),
        },
        operation,
        key: vec![Value::Integer(key), Value::String("compound".into())],
        before: (operation != ChangeOperation::Insert).then(|| {
            vec![
                Some(Value::Integer(key)),
                Some(Value::Bytes(vec![1, 2, 3])),
                None,
            ]
        }),
        after: (operation != ChangeOperation::Delete).then(|| {
            vec![
                Some(Value::Integer(key)),
                Some(Value::String("new".into())),
                None,
            ]
        }),
        column_names: vec!["id".into(), "payload".into(), "other".into()],
        pk_columns: vec!["id".into(), "compound".into()],
        changed_columns: if operation == ChangeOperation::Update {
            vec!["payload".into()]
        } else {
            vec![]
        },
        source_table: format!("source_{key}"),
    }
}

#[test]
fn batches_retain_old_order_boundary_digest_and_move_original_value_rows() {
    use ChangeOperation::*;
    let key = 9_007_199_254_740_993;
    // Interleave relation, schema, operation and batch boundaries. None and
    // Some("") group together under the historical canonical string key.
    let mut selection = vec![
        block("db", None, "a", Update, key),
        block("db", Some("s"), "a", Insert, key + 1),
        block("db", Some(""), "a", Update, key + 2),
        block("other", Some("s"), "a", Insert, key + 3),
        block("db", None, "a", Delete, key + 4),
        block("db", None, "a", Update, key + 5),
        block("db", Some("s"), "a", Insert, key + 6),
    ];
    let options = SyncOptions {
        batch_size: 2,
        ..SyncOptions::default()
    };
    // Capture the old canonical JSON and heap allocation identities before
    // passing ownership. No address is dereferenced after moving the row.
    let witnesses: Vec<_> = selection
        .iter()
        .map(|block| {
            (
                serde_json::to_vec(block).unwrap(),
                serde_json::to_vec(&RowChange {
                    operation: block.operation,
                    key: block.key.clone(),
                    source_row: block.after.clone(),
                    target_row: block.before.clone(),
                    changed_columns: block.changed_columns.clone(),
                    selected: true,
                })
                .unwrap(),
                pointers(
                    &block.key,
                    &block.before,
                    &block.after,
                    &block.changed_columns,
                ),
                block.relation.database.as_ptr() as usize,
                block.source_table.as_ptr() as usize,
                block as *const ChangeBlock as usize,
            )
        })
        .collect();
    let batches = build_batches("review-id", &mut selection, &options).unwrap();
    let expected: [(&str, &[usize]); 5] = [
        ("review-id:a:update:0", &[0, 2]),
        ("review-id:a:update:1", &[5]),
        ("review-id:a:insert:0", &[1, 6]),
        ("review-id:a:insert:0", &[3]),
        ("review-id:a:delete:0", &[4]),
    ];
    assert_eq!(batches.len(), expected.len());
    for (batch, (id, indices)) in batches.into_iter().zip(expected) {
        let first = &witnesses[indices[0]];
        assert_eq!(batch.batch_id, id);
        assert_eq!(batch.first.relation.database.as_ptr() as usize, first.3);
        assert_eq!(batch.first.source_table.as_ptr() as usize, first.4);
        assert_eq!(1 + batch.rest.len(), indices.len());
        let mut old_wire_digest = Sha256::new();
        old_wire_digest.update(id.as_bytes());
        for (block, index) in std::iter::once(&*batch.first)
            .chain(batch.rest.iter().map(|block| &**block))
            .zip(indices)
        {
            let witness = &witnesses[*index];
            assert_eq!(block as *const ChangeBlock as usize, witness.5);
            assert_eq!(serde_json::to_vec(block).unwrap(), witness.0);
            assert_eq!(
                pointers(
                    &block.key,
                    &block.before,
                    &block.after,
                    &block.changed_columns
                ),
                witness.2
            );
            old_wire_digest.update(&witness.0);
        }
        assert_eq!(
            batch.payload_digest,
            format!("{:x}", old_wire_digest.finalize())
        );
        let (relation, source_table, first_change) = take_row_parts(batch.first);
        assert_eq!(relation.database.as_ptr() as usize, first.3);
        assert_eq!(source_table.as_ptr() as usize, first.4);
        for (row, index) in std::iter::once(first_change)
            .chain(batch.rest.into_iter().map(|block| take_row_parts(block).2))
            .zip(indices)
        {
            let witness = &witnesses[*index];
            assert_eq!(serde_json::to_vec(&row).unwrap(), witness.1);
            assert_eq!(
                pointers(
                    &row.key,
                    &row.target_row,
                    &row.source_row,
                    &row.changed_columns
                ),
                witness.2
            );
        }
    }
    assert!(selection.iter().all(|block| {
        block.key.is_empty()
            && block.before.is_none()
            && block.after.is_none()
            && block.changed_columns.is_empty()
    }));
    assert!(build_batches("empty", &mut [], &options)
        .unwrap()
        .is_empty());
}

fn pointers(
    key: &[Value],
    before: &Option<Row>,
    after: &Option<Row>,
    changed: &[String],
) -> [usize; 4] {
    [
        key.as_ptr() as usize,
        before.as_ref().map_or(0, |row| row.as_ptr() as usize),
        after.as_ref().map_or(0, |row| row.as_ptr() as usize),
        changed.as_ptr() as usize,
    ]
}

#[test]
fn batches_keep_nonempty_bounds_and_reject_invalid_options() {
    for size in [1, 1000] {
        let mut selection: Vec<_> = (0..1001)
            .map(|i| block("db", Some("s"), "a", ChangeOperation::Insert, i))
            .collect();
        let options = SyncOptions {
            batch_size: size,
            ..SyncOptions::default()
        };
        let batches = build_batches("review-id", &mut selection, &options).unwrap();
        assert_eq!(batches.len(), if size == 1 { 1001 } else { 2 });
        assert_eq!(1 + batches[0].rest.len(), size as usize);
        assert_eq!(batches.last().unwrap().rest.len(), 0);
    }
    for size in [0, 1001] {
        let options = SyncOptions {
            batch_size: size,
            ..SyncOptions::default()
        };
        let err = build_batches("invalid", &mut [], &options).err().unwrap();
        assert!(err
            .to_string()
            .contains("batchSize must be between 1 and 1000"));
    }
}
