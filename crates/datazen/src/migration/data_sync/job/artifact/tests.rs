use super::*;

#[test]
fn digest_is_stable_and_sensitive_to_block_changes() {
    let source = Endpoint::new("a", "db", None);
    let target = Endpoint::new("b", "db", None);
    let block = ChangeBlock {
        relation: RelationIdentity {
            database: "db".into(),
            schema: None,
            table: "t".into(),
        },
        operation: ChangeOperation::Insert,
        key: vec![Value::Integer(1)],
        before: None,
        after: Some(vec![Some(Value::Integer(1))]),
        column_names: vec!["id".into()],
        pk_columns: vec!["id".into()],
        changed_columns: vec![],
        source_table: "t".into(),
    };
    let d1 = artifact_digest(&[block.clone()], &source, &target);
    let d2 = artifact_digest(&[block.clone()], &source, &target);
    assert_eq!(d1, d2);
    let mut mutated = block.clone();
    mutated.after = Some(vec![Some(Value::Integer(2))]);
    let d3 = artifact_digest(&[mutated], &source, &target);
    assert_ne!(d1, d3);
}

#[test]
fn streamed_artifact_and_structure_digests_match_the_exact_previous_json_bytes() {
    use datazen_driver_api::{ColumnSchema, TableSchema};
    let source = Endpoint::new("source-session", "db", Some("来源".into()));
    let target = Endpoint::new("target-session", "db", Some("目标".into()));
    let blocks = (0..3)
        .map(|i| {
            let id = 9_007_199_254_740_993_i64 + i;
            ChangeBlock {
                relation: RelationIdentity {
                    database: "db".into(),
                    schema: Some("目标".into()),
                    table: "table/quoted".into(),
                },
                operation: ChangeOperation::Update,
                key: vec![Value::Integer(id), Value::String("复合\n键\"".into())],
                before: Some(vec![
                    Some(Value::Bytes(vec![0, 255, 32, 128].repeat(16_384))),
                    None,
                ]),
                after: Some(vec![
                    Some(Value::String("值🎉\n\t\\".repeat(16_384))),
                    Some(Value::Json(
                        serde_json::json!({"nested":[null,id,{"text":"a\"b"}]}),
                    )),
                ]),
                column_names: vec!["payload".into(), "note".into()],
                pk_columns: vec!["id".into(), "group".into()],
                changed_columns: vec!["payload".into(), "note".into()],
                source_table: "source".into(),
            }
        })
        .collect::<Vec<_>>();
    let mut previous = Sha256::new();
    for block in &blocks {
        previous.update(serde_json::to_vec(block).unwrap());
        previous.update(b"|");
    }
    previous.update(serde_json::to_vec(&source).unwrap());
    previous.update(serde_json::to_vec(&target).unwrap());
    assert_eq!(
        artifact_digest(&blocks, &source, &target),
        format!("{:x}", previous.finalize())
    );

    let schema = TableSchema {
        table_name: "quoted\"表".into(),
        columns: vec![ColumnSchema {
            name: "id".into(),
            data_type: "BIGINT".into(),
            nullable: false,
            default_value: None,
            comment: Some("字段注释\n".repeat(1024)),
            is_primary_key: true,
            is_auto_increment: false,
        }],
        primary_keys: vec!["id".into()],
        indexes: vec![],
        foreign_keys: vec![],
        check_constraints: vec![],
        table_options: Default::default(),
    };
    let mut other = schema.clone();
    other.table_name = "other".into();
    let mut previous = Sha256::new();
    for item in [&schema, &other] {
        previous.update(serde_json::to_vec(item).unwrap());
        previous.update(b"|");
    }
    assert_eq!(
        structure_fingerprint([&schema, &other]),
        format!("{:x}", previous.finalize())
    );
}

#[test]
fn failed_partial_serialization_does_not_contribute_any_digest_bytes() {
    use serde::ser::{Error, SerializeSeq, Serializer};
    struct PartialFailure;
    impl Serialize for PartialFailure {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            let mut seq = serializer.serialize_seq(Some(2))?;
            seq.serialize_element(&"already serialized".repeat(200))?;
            Err(S::Error::custom("fixture rejects remaining element"))
        }
    }
    let mut previous = Sha256::new();
    previous.update(b"prefix");
    assert!(serde_json::to_vec(&PartialFailure).is_err());
    let mut partial = previous.clone();
    assert!(serde_json::to_writer(&mut partial, &PartialFailure).is_err());
    assert_ne!(partial.finalize(), previous.clone().finalize());
    let mut actual = CanonicalJsonDigest::new();
    actual.update(b"prefix");
    actual.json(&PartialFailure);
    assert_eq!(
        actual.finish(),
        format!("{:x}", previous.clone().finalize())
    );
    let value = serde_json::json!({"precise":9_007_199_254_740_993_i64,"after":true});
    previous.update(b"|");
    previous.update(serde_json::to_vec(&value).unwrap());
    actual.update(b"|");
    actual.json(&value);
    assert_eq!(actual.finish(), format!("{:x}", previous.finalize()));
}
