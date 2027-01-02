use super::*;

#[test]
fn owned_projection_preserves_source_order_missing_fields_and_typed_values() {
    let sources = [
        "nested", "integer", "payload", "missing", "null", "bool", "float", "unsigned", "min",
    ]
    .map(String::from);
    let row: Map<String, Json> = serde_json::from_str(
        r#"{"integer":9223372036854775807,"nested":{"a":[1,null,"值"]},"payload":"O'Reilly","null":null,"bool":false,"float":1.25,"unsigned":18446744073709551615,"min":-9223372036854775808,"unused":"drop"}"#,
    )
    .unwrap();
    let nested = row["nested"].clone();
    let text_pointer = row["payload"].as_str().unwrap().as_ptr();
    let nested_pointer = row["nested"]["a"].as_array().unwrap().as_ptr();
    let values = project_unique_sources(vec![row, Map::new()], sources.iter());
    assert_eq!(
        values,
        vec![
            vec![
                Value::Json(nested),
                Value::Integer(i64::MAX),
                Value::String("O'Reilly".into()),
                Value::Null,
                Value::Null,
                Value::Bool(false),
                Value::Float(1.25),
                Value::Float(u64::MAX as f64),
                Value::Integer(i64::MIN),
            ],
            vec![Value::Null; sources.len()],
        ],
    );
    let Value::String(text) = &values[0][2] else {
        panic!("expected owned string");
    };
    let Value::Json(json) = &values[0][0] else {
        panic!("expected owned JSON value");
    };
    assert_eq!(text.as_ptr(), text_pointer);
    assert_eq!(json["a"].as_array().unwrap().as_ptr(), nested_pointer);
    assert!(project_unique_sources(Vec::new(), sources.iter()).is_empty());
}
