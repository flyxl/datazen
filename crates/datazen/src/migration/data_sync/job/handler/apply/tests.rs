use super::{build_batches, ChangeBlock, ChangeOperation, RelationIdentity, SyncOptions};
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
fn batches_retain_old_order_boundary_digest_and_reference_original_value_rows() {
    use ChangeOperation::*;
    let key = 9_007_199_254_740_993;
    // Interleave relation, schema, operation and batch boundaries. None and
    // Some("") group together under the historical canonical string key.
    let selection = [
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
    let batches = build_batches("review-id", &selection, &options);
    let expected: [(&str, &[usize]); 5] = [
        ("review-id:a:update:0", &[0, 2]),
        ("review-id:a:update:1", &[5]),
        ("review-id:a:insert:0", &[1, 6]),
        ("review-id:a:insert:0", &[3]),
        ("review-id:a:delete:0", &[4]),
    ];
    assert_eq!(batches.len(), expected.len());
    for (batch, (id, indices)) in batches.iter().zip(expected) {
        let first = &selection[indices[0]];
        assert_eq!(batch.batch_id, id);
        assert!(std::ptr::eq(batch.relation, &first.relation));
        assert!(std::ptr::eq(
            batch.source_table.as_ptr(),
            first.source_table.as_ptr()
        ));
        assert_eq!(batch.operation, first.operation);
        assert_eq!(batch.blocks.len(), indices.len());
        let mut old_wire_digest = Sha256::new();
        old_wire_digest.update(id.as_bytes());
        for (borrowed, index) in batch.blocks.iter().zip(indices) {
            assert!(std::ptr::eq(*borrowed, &selection[*index]));
            old_wire_digest.update(serde_json::to_vec(&selection[*index]).unwrap());
        }
        assert_eq!(
            batch.payload_digest,
            format!("{:x}", old_wire_digest.finalize())
        );
    }
    assert!(build_batches("empty", &[], &options).is_empty());
}
