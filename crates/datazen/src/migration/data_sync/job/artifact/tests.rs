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
