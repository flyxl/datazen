use crate::{
    bound_params_from_json, build_explain_action, build_fix_sql_action,
    build_query_diagnosis_context, build_retry_action, equal_bound_params, BoundParamValue,
    QueryActionBuildResult, QueryActionErrorCode, QueryDiagnosisContextLike,
};
use serde_json::{json, Value};

fn valid() -> Value {
    json!({
        "sql": "SELECT 1",
        "errorMessage": "boom",
        "connectionId": "c",
        "dbSessionId": "s",
        "driverType": "sqlite",
        "currentDatabase": "main",
        "schemaContext": { "rows": [{"id": 1}], "tables": ["users"] },
    })
}

/// The crate-root surface is a shipped export; pin every name against
/// removal the same way `ai_providers` pins its six exports.
#[test]
fn react_surface_is_reexported_at_the_crate_root() {
    let built = build_query_diagnosis_context(Some(&valid()));
    let source = QueryDiagnosisContextLike::from(built);
    assert!(build_explain_action(&source).enabled);
    assert!(build_fix_sql_action(&source, Some(&Value::String("SELECT 2".into()))).enabled);
    let params = bound_params_from_json(Some(&json!({"id": 1})));
    assert_eq!(params["id"], BoundParamValue::Number(1.0));
    assert!(equal_bound_params(&params, &params.clone()));
    assert!(build_retry_action(&source, Some(&params)).enabled);
    assert_eq!(QueryActionErrorCode::EmptyContext.as_str(), "empty-context");
    assert!(matches!(
        build_query_diagnosis_context(None),
        QueryActionBuildResult::Failure(_)
    ));
}
