use super::*;
use serde_json::{json, Value};

fn step() -> Value {
    json!({
        "rows":[
            {"id":9_007_199_254_740_993_i64,"label":"夜班 O'Neil","data":null,
                "rows":[7,8],"nested":{"0":"digit","tags":["first","second"]}},
            {"id":-2,"label":"second","data":"explicit","nested":{"tags":[]}},
        ],
        "data":null,
        "":"literal empty field",
        "zero":{"0":"object key"," ": "untrimmed"},
        "nullable":null
    })
}

#[test]
fn borrowed_normal_paths_preserve_bracket_and_null_fallback_contracts() {
    let value = step();
    let ctx = WorkflowContext::new(&json!({}));
    let first = &value["rows"][0];
    for (path, expected) in [
        ("rows.0.id", first["id"].clone()),
        (" rows . . 0 . label ", first["label"].clone()),
        ("rows[0].label", first["label"].clone()),
        ("rows[0.label", first["label"].clone()),
        ("rows[0][1]", value["rows"].clone()),
        ("rows[not-an-index]", value["rows"].clone()),
        ("rows[0].data[1]", json!(8)),
        ("rows[1].data", json!("explicit")),
        ("data.0.id", first["id"].clone()),
        ("result[0].label", first["label"].clone()),
        ("zero.0", Value::Null),
        ("nullable", Value::Null),
        ("rows.999", Value::Null),
        ("rows[0].nested.tags.1", json!("second")),
        ("", value.clone()),
    ] {
        assert_eq!(
            ctx.resolve_json_path_value(&value, path),
            expected,
            "{path}"
        );
        assert_eq!(
            ctx.resolve_json_path(&value, path),
            json_value_to_string(&expected),
            "{path}"
        );
    }
    assert!(std::ptr::eq(
        borrowed_path(&value, "rows[0].label"),
        &first["label"]
    ));
    assert!(std::ptr::eq(borrowed_path(&value, "data"), &value["rows"]));
}

#[test]
fn deep_and_typed_expression_paths_keep_their_distinct_missing_and_index_rules() {
    let value = step();
    let mut ctx = WorkflowContext::new(&json!({}));
    ctx.set_step_result("q", value.clone());
    ctx.set_loop_var("item", value.clone());
    assert_eq!(
        ctx.resolve_expression_value("steps.q.rows[0].id").unwrap(),
        value["rows"][0]["id"]
    );
    assert_eq!(
        ctx.resolve_expression_value("item.data.0.id").unwrap(),
        value["rows"][0]["id"]
    );
    assert_eq!(
        ctx.resolve_expression_value("steps.q.missing").unwrap(),
        Value::Null
    );
    assert_eq!(ctx.resolve_expression("steps.q.missing"), "");
    for (expr, expected) in [
        ("steps.q.rows.0.id", Some(value["rows"][0]["id"].clone())),
        ("steps.q.rows[0].id", Some(Value::Null)),
        ("steps.q.rows. 0.id", Some(Value::Null)),
        ("steps.q.", Some(json!("literal empty field"))),
        ("steps.q.zero. ", Some(json!("untrimmed"))),
        (
            "steps.q.data.0.label",
            Some(value["rows"][0]["label"].clone()),
        ),
        ("steps.q.does_not_exist", Some(Value::Null)),
        ("steps.missing.id", None),
        ("steps.q", None),
        ("item.rows.0.id", None),
    ] {
        assert_eq!(ctx.resolve_deep_path(expr), expected, "{expr}");
    }
    for expr in [
        "steps.q",
        "steps.q.",
        "steps.q..rows",
        "steps.q.rows.",
        "steps.missing.id",
        "item..rows",
        "item.",
    ] {
        assert!(ctx.resolve_expression_value(expr).is_err(), "{expr}");
    }
    let mut selected = ctx.resolve_deep_path("steps.q.rows.0").unwrap();
    selected["label"] = json!("changed");
    assert_eq!(
        ctx.resolve_expression_value("steps.q.rows[0].label")
            .unwrap(),
        value["rows"][0]["label"]
    );
}

#[test]
fn wildcard_paths_keep_raw_suffix_fields_and_legacy_nonexact_star_behavior() {
    let value = step();
    let ctx = WorkflowContext::new(&json!({}));
    let labels = "'夜班 O'Neil','second'";
    for (path, expected) in [
        ("rows.*.label", labels),
        ("data.*.label", labels),
        ("result.*.id", "'9007199254740993','-2'"),
        ("rows.*.data", "'','explicit'"),
        ("rows.*.nested.0", "'digit',''"),
        ("rows.*.nested.tags.0", "'',''"),
        ("rows.*. label", "'',''"),
        (" rows.*.label", ""),
        ("rows.*literal", ""),
        ("rows[0].rows.*", ""),
    ] {
        assert_eq!(ctx.resolve_json_path(&value, path), expected, "{path}");
        assert_eq!(
            ctx.resolve_json_path_value(&value, path),
            json!(expected),
            "{path}"
        );
    }
    let direct_array = json!([{"*literal":"value"},{"*literal":null}]);
    assert_eq!(
        ctx.resolve_json_path(&direct_array, "rows.*literal"),
        "'value',''"
    );
    assert_eq!(
        ctx.resolve_json_path(&value, "rows.*"),
        format!("'{}','{}'", value["rows"][0], value["rows"][1])
    );
}
