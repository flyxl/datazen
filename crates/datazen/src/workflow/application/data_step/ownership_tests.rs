use super::*;
use crate::workflow::domain::model::{MergeSource, TransformColumn};
use serde_json::json;

#[test]
fn row_access_borrows_the_selected_leaf_without_changing_data_step_path_rules() {
    let root = json!({
        "rows":[{"v":"原始 O'Neil"}],
        "data":null,
        "0":"numeric-key",
        "nested":{"0":[10,20]},
        "nullable":null,
    });
    let obj = root.as_object().unwrap();
    for (path, expected) in [
        ("rows.0.v", json!("原始 O'Neil")),
        (" rows . . 0 . v ", json!("原始 O'Neil")),
        ("rows[0].v", json!("原始 O'Neil")),
        ("rows[0.v", json!("原始 O'Neil")),
        ("rows[bad]", Value::Null),
        ("rows[0][1]", Value::Null),
        ("[0]", Value::Null),
        ("data.0.v", Value::Null),
        ("result", Value::Null),
        ("0", Value::Null),
        ("nested.0", Value::Null),
        ("nested.0[1]", json!(20)),
        ("nullable", Value::Null),
        ("rows[99]", Value::Null),
        ("", root.clone()),
        (" . ", root.clone()),
    ] {
        assert_eq!(access(obj, path).as_ref(), &expected, "{path}");
    }
    let leaf = access(obj, "rows[0].v");
    assert!(matches!(leaf, Cow::Borrowed(_)));
    assert!(std::ptr::eq(leaf.as_ref(), &root["rows"][0]["v"]));
    assert!(matches!(access(obj, " . "), Cow::Owned(_)));
}

#[test]
fn owned_rows_and_table_move_payloads_and_retain_scalar_shape_and_exact_bits() {
    let item = json!({"text":"kept", "i":i64::MAX, "u":u64::MAX, "zero":-0.0});
    let pointer = item["text"].as_str().unwrap().as_ptr();
    let bare = rows_to_objects(Value::Array(vec![item, Value::Null, json!(7)])).unwrap();
    assert_eq!(bare[1], json!({"value":null}));
    assert_eq!(bare[2], json!({"value":7}));
    assert_eq!(bare[0]["text"].as_str().unwrap().as_ptr(), pointer);
    let output = build_table(bare, vec!["text".into(), "text".into(), "i".into()]);
    assert_eq!(
        output["rows"][0]["text"].as_str().unwrap().as_ptr(),
        pointer
    );
    assert_eq!(output["rows"][0]["i"].as_i64(), Some(i64::MAX));
    assert_eq!(output["rows"][0]["u"].as_u64(), Some(u64::MAX));
    assert_eq!(
        output["rows"][0]["zero"].as_f64().unwrap().to_bits(),
        (-0.0_f64).to_bits()
    );
    assert_eq!(output["rows_count"], 3);
    assert_eq!(output["columns"], json!(["text", "text", "i"]));
    assert_eq!(
        rows_to_objects(json!({"rows":[null,7]})).unwrap(),
        vec![Value::Null, json!(7)]
    );
    assert!(rows_to_objects(Value::Null).unwrap().is_empty());
    assert_eq!(
        rows_to_objects(json!({"rows":7})).unwrap_err(),
        "expression resolved to an object whose `rows` is not an array"
    );
    assert_eq!(
        rows_to_objects(json!({"other":7})).unwrap_err(),
        "expression resolved to non-array value: {\"other\":7}"
    );
}

#[test]
fn transform_and_merge_keep_ties_reverse_offset_errors_and_global_column_list() {
    let mut context = WorkflowContext::new(&json!({}));
    let records = json!([
        {"label":"first", "score":i64::MAX-1, "n":null},
        {"label":"second", "score":i64::MAX-1, "n":null},
        {"label":"third", "score":i64::MAX, "n":null},
        {"label":"empty","score":null,"n":null},
    ]);
    context.set_step_result("source", json!({"rows":records.clone()}));
    let output = run_transform(
        "steps.source.rows",
        &[],
        &None,
        &Some("-score".into()),
        Some(1),
        Some(2),
        &context,
    )
    .unwrap();
    assert_eq!(
        output["rows"],
        json!([records[1].clone(), records[0].clone()])
    );
    assert_eq!(
        context.resolve_deep_path("steps.source.rows"),
        Some(records)
    );
    let bad_filter = run_transform(
        "steps.source.rows",
        &[],
        &Some("!".into()),
        &None,
        None,
        None,
        &context,
    )
    .unwrap();
    assert_eq!(bad_filter["rows_count"], 0);
    let compute = [TransformColumn {
        name: "bad".into(),
        expr: "5 / 0".into(),
    }];
    assert_eq!(
        run_transform(
            "steps.source.rows",
            &compute,
            &Some("0".into()),
            &None,
            None,
            None,
            &context
        )
        .unwrap_err(),
        "division by zero"
    );

    let source = MergeSource {
        source: "[{\"a\":1,\"z\":2}]".into(),
        columns: Map::new(),
        add: Map::new(),
    };
    let expected = json!({"rows":[{"a":1,"z":2}],"columns":["z","z","a"],"rows_count":1});
    assert_eq!(
        run_merge(
            &[source.clone()],
            &Some(vec!["z".into(), "z".into(), "a".into()]),
            &context
        )
        .unwrap(),
        expected
    );
    let mut malformed = source;
    malformed.columns.insert("bad".into(), json!(7));
    assert_eq!(
        run_merge(&[malformed], &None, &context).unwrap_err(),
        "merge: column 'bad' must map to a string field path"
    );
    let scalar = MergeSource {
        source: "{\"rows\":[7]}".into(),
        columns: Map::new(),
        add: Map::new(),
    };
    assert_eq!(
        run_merge(&[scalar], &None, &context).unwrap_err(),
        "merge source resolved to a non-object row: 7"
    );
    assert_eq!(
        run_transform(
            "{\"rows\":[7]}",
            &compute,
            &None,
            &None,
            None,
            None,
            &context
        )
        .unwrap_err(),
        "transform: row is not an object (use merge for scalar sources)"
    );
}
