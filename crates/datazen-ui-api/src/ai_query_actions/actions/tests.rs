use super::*;
use crate::ai_query_actions::build_query_diagnosis_context;
use serde_json::json;

fn source() -> QueryDiagnosisContextLike {
    let input = json!({
        "sql": "SELECT * FROM users WHERE id = 1",
        "error": "boom",
        "connectionId": "conn-1",
        "dbSessionId": "sess-1",
        "databaseType": "postgres",
        "database": "app",
    });
    QueryDiagnosisContextLike::from(build_query_diagnosis_context(Some(&input)))
}

#[test]
fn explain_descriptor_reuses_diagnosis_params_and_guards_invoke() {
    let descriptor = build_explain_action(&source());
    assert!(descriptor.enabled);
    assert!(descriptor.error.is_none());
    let params = descriptor.diagnosis_params.as_ref().unwrap();
    assert_eq!(params.db_session_id, "sess-1");
    assert_eq!(params.database, "app");
    let mut called = 0;
    assert!(descriptor.invoke(|_| called += 1));
    assert_eq!(called, 1);

    let empty = build_explain_action(&QueryDiagnosisContextLike::Null);
    assert!(!empty.enabled);
    assert_eq!(
        empty.error.as_ref().map(|e| e.code),
        Some(QueryActionErrorCode::EmptyContext)
    );
    assert!(!empty.invoke(|_| panic!("disabled descriptors must not invoke")));
}

#[test]
fn sql_diff_preserves_original_and_suggested_text_byte_for_byte() {
    let original = "SELECT a\r\nFROM t\nWHERE x = 1";
    let suggested = "SELECT a\r\nFROM t\nWHERE x = 2";
    let input = json!({
        "sql": original,
        "error": "boom",
        "connectionId": "c",
        "dbSessionId": "s",
        "databaseType": "postgres",
        "database": "app",
    });
    let source = QueryDiagnosisContextLike::from(build_query_diagnosis_context(Some(&input)));
    let descriptor = build_fix_sql_action(&source, Some(&Value::String(suggested.to_owned())));
    let draft = descriptor.draft.as_ref().unwrap();
    assert_eq!(draft.original_sql, original);
    assert_eq!(draft.sql, suggested);
    assert_eq!(draft.draft_sql, suggested);
    assert!(draft.diff.changed);
    assert_eq!(draft.diff.removed_lines, vec!["WHERE x = 1"]);
    assert_eq!(draft.diff.added_lines, vec!["WHERE x = 2"]);
    assert_eq!(draft.diff.diff_text, "- WHERE x = 1\n+ WHERE x = 2");

    let unchanged = build_fix_sql_action(&source, Some(&Value::String(original.to_owned())));
    assert!(!unchanged.draft.as_ref().unwrap().diff.changed);
    assert_eq!(unchanged.draft.as_ref().unwrap().diff.diff_text, "");
}

#[test]
fn fix_sql_accepts_the_object_alias_and_falls_back_on_unknown_values() {
    let alias = json!({ "suggestedSql": "  SELECT 2  " });
    let descriptor = build_fix_sql_action(&source(), Some(&alias));
    assert_eq!(descriptor.draft.as_ref().unwrap().sql, "SELECT 2");
    for bad in [Value::Null, json!(42), json!({}), json!([])] {
        let descriptor = build_fix_sql_action(&source(), Some(&bad));
        assert!(!descriptor.enabled);
        assert_eq!(
            descriptor.error.as_ref().map(|e| e.code),
            Some(QueryActionErrorCode::MissingSuggestedSql)
        );
    }
    // A disabled descriptor returns None without calling the callback.
    let empty = build_fix_sql_action(&QueryDiagnosisContextLike::Null, Some(&json!("SELECT 2")));
    assert!(!empty.enabled);
    assert!(empty
        .apply_to_editor(|_| panic!("disabled descriptors must not apply"))
        .is_none());
}

#[test]
fn apply_to_editor_hands_a_copy_and_reports_no_execution() {
    let descriptor = build_fix_sql_action(&source(), Some(&Value::String("SELECT 2".to_owned())));
    let mut seen = String::new();
    let applied = descriptor
        .apply_to_editor(|draft| seen = draft.sql.clone())
        .unwrap();
    assert_eq!(seen, "SELECT 2");
    assert_eq!(applied.sql, "SELECT 2");
    assert_eq!(applied.original_sql, "SELECT * FROM users WHERE id = 1");
    // Mutating the returned copy cannot change the descriptor.
    assert_eq!(descriptor.draft.as_ref().unwrap().sql, "SELECT 2");
}

#[test]
fn bound_param_types_are_whitelisted_and_compared_canonically() {
    let raw = json!({
        "s": "text",
        "n": 42,
        "f": 1.5,
        "b": true,
        "nil": null,
        "object": { "x": 1 },
        "array": [1, 2],
    });
    let params = bound_params_from_json(Some(&raw));
    assert_eq!(params.len(), 5);
    assert_eq!(params["s"], BoundParamValue::String("text".to_owned()));
    assert_eq!(params["n"], BoundParamValue::Number(42.0));
    assert_eq!(params["f"], BoundParamValue::Number(1.5));
    assert_eq!(params["b"], BoundParamValue::Bool(true));
    assert_eq!(params["nil"], BoundParamValue::Null);
    assert!(!params.contains_key("object"));
    assert!(!params.contains_key("array"));

    let mut reordered = BoundParams::new();
    for (key, value) in params.iter().rev() {
        reordered.insert(key.clone(), value.clone());
    }
    assert!(equal_bound_params(&params, &reordered));
    let mut changed = params.clone();
    changed.insert("n".to_owned(), BoundParamValue::Number(43.0));
    assert!(!equal_bound_params(&params, &changed));
}

#[test]
fn retry_validation_guards_context_sql_and_params_in_order() {
    let params = bound_params_from_json(Some(&json!({"id": 1})));
    let descriptor = build_retry_action(&source(), Some(&params));
    assert!(descriptor.enabled);
    assert_eq!(
        descriptor.request.as_ref().unwrap().sql,
        "SELECT * FROM users WHERE id = 1"
    );
    assert_eq!(descriptor.input, descriptor.request);

    let fingerprint = descriptor
        .request
        .as_ref()
        .unwrap()
        .context_fingerprint
        .clone();
    let valid = RetryValidationInput {
        sql: "SELECT * FROM users WHERE id = 1".to_owned(),
        context_fingerprint: Some(fingerprint.clone()),
        bound_params: Some(params.clone()),
        params: None,
    };
    assert!(descriptor.validate(&valid).is_ok());

    let mut wrong_context = valid.clone();
    wrong_context.context_fingerprint = Some("qctx-deadbeef".to_owned());
    assert_eq!(
        descriptor.validate(&wrong_context).error().map(|e| e.code),
        Some(QueryActionErrorCode::ContextChanged)
    );
    let mut wrong_sql = valid.clone();
    wrong_sql.sql = "SELECT 2".to_owned();
    assert_eq!(
        descriptor.validate(&wrong_sql).error().map(|e| e.code),
        Some(QueryActionErrorCode::SqlChanged)
    );
    let mut wrong_params = valid.clone();
    wrong_params.params = Some(bound_params_from_json(Some(&json!({"id": 2}))));
    wrong_params.bound_params = None;
    assert_eq!(
        descriptor.validate(&wrong_params).error().map(|e| e.code),
        Some(QueryActionErrorCode::ParamsChanged)
    );

    let mut called = 0;
    let result = descriptor.invoke(&valid, |_| called += 1);
    assert!(result.is_ok());
    assert_eq!(called, 1);
    let result = descriptor.invoke(&wrong_sql, |_| called += 1);
    assert!(!result.is_ok());
    assert_eq!(called, 1);
}

#[test]
fn retry_on_a_nullish_context_fails_closed() {
    let descriptor = build_retry_action(&QueryDiagnosisContextLike::Null, None);
    assert!(!descriptor.enabled);
    assert!(descriptor.request.is_none());
    assert_eq!(
        descriptor.error.as_ref().map(|e| e.code),
        Some(QueryActionErrorCode::EmptyContext)
    );
    assert_eq!(
        descriptor
            .validate(&RetryValidationInput::default())
            .error()
            .map(|e| e.code),
        Some(QueryActionErrorCode::EmptyContext)
    );
}
