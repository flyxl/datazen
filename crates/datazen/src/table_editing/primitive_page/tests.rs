use super::*;

fn names(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

fn actual_rows() -> Vec<Vec<Option<Value>>> {
    vec![
        vec![
            Some(Value::Integer(i64::MAX)),
            Some(Value::String("a".into())),
            Some(Value::String("old".into())),
        ],
        vec![
            Some(Value::Integer(i64::MAX)),
            Some(Value::String("b".into())),
            Some(Value::Null),
        ],
    ]
}

#[test]
fn composite_integer_identity_keeps_exact_driver_type_and_null_original() {
    let headers = names(&["id", "tenant", "note"]);
    let types = names(&["BIGINT", "VARCHAR(80)", "TEXT"]);
    let keys = names(&["id", "tenant"]);
    let rows = actual_rows();
    let proof = PrimitivePageIdentity::prove(&headers, &types, &keys, &rows).unwrap();
    let change = proof
        .text_change(
            1,
            &[
                ("id".into(), i64::MAX.to_string()),
                ("tenant".into(), "b".into()),
            ],
            &[("note".into(), None, Some("new".into()))],
        )
        .unwrap();
    assert_eq!(change.row_identity["id"], Some(Value::Integer(i64::MAX)));
    assert_eq!(
        change.row_identity["tenant"],
        Some(Value::String("b".into()))
    );
    assert_eq!(change.original_values["note"], None);
    assert_eq!(
        change.current_values["note"],
        Some(Value::String("new".into()))
    );
    assert_eq!(change.changed_columns, ["note"]);
    assert!(!change.delete_marked && !change.insert_marked);
}

#[test]
fn reject_null_missing_duplicate_mixed_or_legacy_coerced_identity() {
    let headers = names(&["id", "tenant", "note"]);
    let types = names(&["BIGINT", "TEXT", "TEXT"]);
    let keys = names(&["id", "tenant"]);
    let mut rows = actual_rows();
    rows[1][1] = rows[0][1].clone();
    assert!(PrimitivePageIdentity::prove(&headers, &types, &keys, &rows).is_none());
    for ambiguous in [
        None,
        Some(Value::Null),
        Some(Value::Json(serde_json::json!(1))),
        Some(Value::String(i64::MAX.to_string())),
        Some(Value::Float(1.0)),
        Some(Value::Bool(true)),
    ] {
        let mut rows = actual_rows();
        rows[1][0] = ambiguous;
        assert!(PrimitivePageIdentity::prove(&headers, &types, &keys, &rows).is_none());
    }
    assert!(
        PrimitivePageIdentity::prove(&headers, &types, &names(&["id", "id"]), &actual_rows())
            .is_none()
    );
    assert!(
        PrimitivePageIdentity::prove(&headers, &types, &names(&["missing"]), &actual_rows())
            .is_none()
    );
    assert!(PrimitivePageIdentity::prove(
        &headers,
        &types,
        &keys,
        &[vec![Some(Value::Integer(1))]]
    )
    .is_none());
}

#[test]
fn reject_wrong_ordinal_raw_key_duplicate_field_nontext_or_unknown_original() {
    let headers = names(&["id", "tenant", "note"]);
    let types = names(&["BIGINT", "TEXT", "TEXT"]);
    let keys = names(&["id", "tenant"]);
    let rows = actual_rows();
    let proof = PrimitivePageIdentity::prove(&headers, &types, &keys, &rows).unwrap();
    let good = [
        ("id".into(), i64::MAX.to_string()),
        ("tenant".into(), "a".into()),
    ];
    let change = [("note".into(), Some("old".into()), Some("new".into()))];
    for row in [1, 2] {
        assert!(proof.text_change(row, &good, &change).is_err());
    }
    assert!(proof.text_change(0, &good[..1], &change).is_err());
    assert!(proof
        .text_change(0, &good, &[change[0].clone(), change[0].clone()])
        .is_err());
    assert!(proof
        .text_change(
            0,
            &good,
            &[("tenant".into(), Some("a".into()), Some("new".into()))]
        )
        .is_err());
    assert!(proof
        .text_change(0, &good, &[("note".into(), None, Some("bad".into()))])
        .is_err());
    assert!(proof
        .text_change(
            0,
            &good,
            &[("note".into(), Some("old".into()), Some("bad\0".into()))]
        )
        .is_err());

    let mut rows = actual_rows();
    rows[0][2] = Some(Value::Json(serde_json::json!("old")));
    let proof = PrimitivePageIdentity::prove(&headers, &types, &keys, &rows).unwrap();
    assert!(proof.text_change(0, &good, &change).is_err());
}

#[test]
fn actual_empty_text_and_sql_null_remain_distinct() {
    let headers = names(&["id", "tenant", "note"]);
    let types = names(&["BIGINT", "TEXT", "TEXT"]);
    let keys = names(&["id", "tenant"]);
    let mut rows = actual_rows();
    rows[0][2] = Some(Value::String(String::new()));
    let proof = PrimitivePageIdentity::prove(&headers, &types, &keys, &rows).unwrap();
    let id = [
        ("id".into(), i64::MAX.to_string()),
        ("tenant".into(), "a".into()),
    ];
    let change = proof
        .text_change(0, &id, &[("note".into(), Some(String::new()), None)])
        .unwrap();
    assert_eq!(
        change.original_values["note"],
        Some(Value::String(String::new()))
    );
    assert_eq!(change.current_values["note"], None);
    assert!(proof
        .text_change(0, &id, &[("note".into(), None, Some("wrong".into()))])
        .is_err());
}
