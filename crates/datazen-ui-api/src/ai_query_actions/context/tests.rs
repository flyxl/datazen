use super::*;
use serde_json::json;

fn base() -> Value {
    json!({
        "sql": "SELECT * FROM users WHERE id = 1",
        "error": "syntax error near id",
        "connectionId": "conn-1",
        "dbSessionId": "sess-1",
        "databaseType": "postgres",
        "database": "app",
    })
}

fn context(value: &Value) -> QueryDiagnosisContext {
    match build_query_diagnosis_context(Some(value)) {
        QueryActionBuildResult::Success(success) => success.context,
        QueryActionBuildResult::Failure(failure) => panic!("{:?}", failure.error),
    }
}

#[test]
fn happy_context_keeps_sql_verbatim_and_redacts_only_the_copy() {
    let mut input = base();
    input["sql"] = json!("SELECT 'password=secret' AS x FROM t");
    let built = context(&input);
    // The editor SQL is byte-for-byte the input.
    assert_eq!(built.sql, "SELECT 'password=secret' AS x FROM t");
    assert_ne!(built.safe_sql, built.sql);
    assert!(built.safe_sql.contains("[REDACTED]"));
    assert_eq!(built.diagnosis_params.sql, built.safe_sql);
    assert_eq!(built.prompt_context.sql, built.safe_sql);
    assert_eq!(built.safe_error_message, built.error_message);
    assert!(built.context_fingerprint.starts_with("qctx-"));
    assert_eq!(built.context_fingerprint.len(), 13);
}

#[test]
fn error_alias_error_message_wins_but_error_is_accepted() {
    let mut alias = base();
    alias["errorMessage"] = json!({ "message": "wrapped error" });
    // `errorMessage ?? error`: the alias wins even when it is an object.
    assert_eq!(context(&alias).safe_error_message, "wrapped error");
    let mut via_error = base();
    via_error["error"] = json!({ "detail": "detail text" });
    assert_eq!(context(&via_error).safe_error_message, "detail text");
    let mut nullish = base();
    nullish["errorMessage"] = Value::Null;
    assert_eq!(context(&nullish).safe_error_message, "syntax error near id");
    // `??` is nullish-only: an empty alias string does NOT fall through
    // to `error` — it normalizes to null and fails with `missing-error`.
    let mut empty_alias = base();
    empty_alias["errorMessage"] = json!("   ");
    assert!(matches!(
        build_query_diagnosis_context(Some(&empty_alias)),
        QueryActionBuildResult::Failure(f)
            if f.error.code == QueryActionErrorCode::MissingError
    ));
}

#[test]
fn connection_context_is_a_safe_allowlist() {
    let mut input = base();
    input["connectionContext"] = json!({
        "connectionId": "ctx-conn",
        "id": "ctx-id",
        "dbSessionId": "ctx-sess",
        "connectionName": "prod",
        "host": "alice:pw@db.local",
        "port": 5432,
        "serverVersion": "16.2",
        "readOnly": true,
        "password": "hunter2",
        "connectionString": "postgres://alice:pw@db.local/app",
        "extraUnknownField": "must be dropped",
    });
    let built = context(&input);
    let ctx = &built.connection_context;
    assert_eq!(ctx.connection_id, "conn-1");
    assert_eq!(ctx.db_session_id, "sess-1");
    assert_eq!(ctx.name.as_deref(), Some("prod"));
    assert_eq!(ctx.host.as_deref(), Some("[REDACTED]@db.local"));
    assert_eq!(ctx.port, Some(5432.0));
    assert_eq!(ctx.server_version.as_deref(), Some("16.2"));
    assert_eq!(ctx.read_only, Some(true));
    // The prompt projection carries neither identifier and no extra keys.
    let prompt = &built.prompt_context.connection_context;
    assert_eq!(prompt.name.as_deref(), Some("prod"));
    assert_eq!(prompt.port, Some(5432.0));
}

#[test]
fn missing_and_unknown_values_take_the_safe_failure_path() {
    assert_eq!(
        build_query_diagnosis_context(None),
        QueryActionBuildResult::fail(
            QueryActionErrorCode::EmptyContext,
            "Query action context is empty."
        )
    );
    assert_eq!(
        build_query_diagnosis_context(Some(&json!([]))),
        QueryActionBuildResult::fail(
            QueryActionErrorCode::EmptyContext,
            "Query action context is empty."
        )
    );
    assert_eq!(
        build_query_diagnosis_context(Some(&json!({}))),
        QueryActionBuildResult::fail(
            QueryActionErrorCode::EmptyContext,
            "Query action context is empty."
        )
    );
    let mut no_sql = base();
    no_sql["sql"] = json!(42);
    assert!(matches!(
        build_query_diagnosis_context(Some(&no_sql)),
        QueryActionBuildResult::Failure(f) if f.error.code == QueryActionErrorCode::MissingSql
    ));
    let mut no_conn = base();
    no_conn.as_object_mut().unwrap().remove("connectionId");
    assert!(matches!(
        build_query_diagnosis_context(Some(&no_conn)),
        QueryActionBuildResult::Failure(f) if f.error.code == QueryActionErrorCode::MissingConnection
    ));
    let mut no_session = base();
    no_session.as_object_mut().unwrap().remove("dbSessionId");
    assert!(matches!(
        build_query_diagnosis_context(Some(&no_session)),
        QueryActionBuildResult::Failure(f) if f.error.code == QueryActionErrorCode::MissingSession
    ));
}

#[test]
fn fingerprint_changes_only_with_context_fields() {
    let first = context(&base());
    let mut sql_changed = base();
    sql_changed["sql"] = json!("SELECT 2");
    assert_eq!(
        context(&sql_changed).context_fingerprint,
        first.context_fingerprint
    );
    let mut db_changed = base();
    db_changed["database"] = json!("other");
    assert_ne!(
        context(&db_changed).context_fingerprint,
        first.context_fingerprint
    );
    // Every field the React fingerprint object includes is pinned: the
    // session, the schema and the sanitized schema context.
    let mut session_changed = base();
    session_changed["dbSessionId"] = json!("sess-2");
    assert_ne!(
        context(&session_changed).context_fingerprint,
        first.context_fingerprint
    );
    let mut schema_changed = base();
    schema_changed["schema"] = json!("public");
    assert_ne!(
        context(&schema_changed).context_fingerprint,
        first.context_fingerprint
    );
    let mut schema_ctx_changed = base();
    schema_ctx_changed["schemaContext"] = json!({"tables": ["users"]});
    assert_ne!(
        context(&schema_ctx_changed).context_fingerprint,
        first.context_fingerprint
    );
}

#[test]
fn resolve_context_covers_all_four_arms() {
    let built = build_query_diagnosis_context(Some(&base()));
    let (some, err) = resolve_context(&QueryDiagnosisContextLike::from(built));
    assert!(some.is_some() && err.is_none());
    let (none, err) = resolve_context(&QueryDiagnosisContextLike::Null);
    assert!(none.is_none());
    assert_eq!(
        err.map(|e| e.code),
        Some(QueryActionErrorCode::EmptyContext)
    );
    let failed = build_query_diagnosis_context(Some(&json!({})));
    let (none, err) = resolve_context(&QueryDiagnosisContextLike::from(failed));
    assert!(none.is_none());
    assert_eq!(
        err.map(|e| e.code),
        Some(QueryActionErrorCode::EmptyContext)
    );
}
