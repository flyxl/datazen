use super::*;

fn target() -> NativeQueryDatabase {
    NativeQueryDatabase {
        connection_id: "fixture-connection".into(),
        database: "database".into(),
    }
}

#[test]
fn typed_request_exactly_matches_the_old_redacted_fields() {
    let target = target();
    let long = format!(
        "  SELECT '{}', password='fixture-sensitive';  ",
        "🦀".repeat(2200)
    );
    let samples = [
        ("  SELECT bad;\n", "  syntax error  "),
        (
            "SELECT '{\"token\":\"fixture-json-secret\"}', password='fixture-secret'",
            "\tquery failed: Bearer fixture-token  ",
        ),
        (long.as_str(), "  token='fixture-sensitive-token'  "),
    ];
    for (sql, error) in samples {
        let value = serde_json::json!({
            "sql": sql, "errorMessage": error, "connectionId": target.connection_id,
            "dbSessionId": target.connection_id, "databaseType": "sqlite", "database": target.database,
            "schemaContext": {"tables": [], "views": [], "columns": {}}
        });
        let old = crate::build_query_diagnosis_context(Some(&value));
        let crate::QueryActionBuildResult::Success(old) = old else {
            panic!("valid original context")
        };
        let actual = NativeQueryDiagnosisRequest::for_failed_query(
            BuiltinLanguage::English,
            &target,
            "sqlite",
            sql,
            error,
        )
        .expect("valid actual request");
        assert_eq!(actual.sql, old.context.safe_sql);
        assert_eq!(actual.error_message, old.context.safe_error_message);
        assert_eq!(actual.target, target);
        assert_eq!(actual.language, BuiltinLanguage::English);
        assert_eq!(
            old.context.sql, sql,
            "original statement is not redacted in the editor"
        );
    }
}

#[test]
fn typed_request_rejects_every_required_blank_field_and_preserves_actual_target() {
    let target = target();
    let target_without_connection = NativeQueryDatabase {
        connection_id: " ".into(),
        ..target.clone()
    };
    let target_without_database = NativeQueryDatabase {
        database: " ".into(),
        ..target.clone()
    };
    for (target, engine, sql, error) in [
        (&target_without_connection, "sqlite", "SELECT 1", "failure"),
        (&target_without_database, "sqlite", "SELECT 1", "failure"),
        (&target, " ", "SELECT 1", "failure"),
        (&target, "sqlite", " ", "failure"),
        (&target, "sqlite", "SELECT 1", " "),
    ] {
        assert!(!NativeQueryDiagnosisRequest::can_build(
            target, engine, sql, error
        ));
        assert!(NativeQueryDiagnosisRequest::for_failed_query(
            BuiltinLanguage::English,
            target,
            engine,
            sql,
            error
        )
        .is_none());
    }
    let target_with_literal_spaces = NativeQueryDatabase {
        connection_id: " c ".into(),
        database: " db ".into(),
    };
    let request = NativeQueryDiagnosisRequest::for_failed_query(
        BuiltinLanguage::SimplifiedChinese,
        &target_with_literal_spaces,
        "sqlite",
        "SELECT 1",
        " failure ",
    )
    .expect("literal target values remain exact");
    assert_eq!(request.target, target_with_literal_spaces);
    assert_eq!(request.error_message, "failure");
    assert_eq!(request.language, BuiltinLanguage::SimplifiedChinese);
}
