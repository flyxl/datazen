use super::*;

fn target() -> NativeQueryDatabase {
    NativeQueryDatabase {
        connection_id: "fixture-connection".into(),
        database: "database".into(),
    }
}

#[test]
fn typed_request_preserves_the_verified_redacted_fields() {
    let target = target();
    let long = format!(
        "  SELECT '{}', password='fixture-sensitive';  ",
        "🦀".repeat(2200)
    );
    // Fixed vectors from the former direct equivalence check against the old
    // JSON context builder. This tests the actual Native DTO, not a duplicate
    // implementation retained as a test oracle.
    let truncated = format!("  SELECT '{}", "🦀".repeat(1995));
    let samples = [
        (
            "  SELECT bad;\n",
            "  syntax error  ",
            "  SELECT bad;\n",
            "syntax error",
        ),
        (
            "SELECT '{\"token\":\"fixture-json-secret\"}', password='fixture-secret'",
            "\tquery failed: Bearer fixture-token  ",
            "SELECT '{[REDACTED]}', [REDACTED]",
            "query failed: Bearer [REDACTED]",
        ),
        (
            long.as_str(),
            "  token='fixture-sensitive-token'  ",
            truncated.as_str(),
            "[REDACTED]",
        ),
    ];
    for (sql, error, expected_sql, expected_error) in samples {
        let actual = NativeQueryDiagnosisRequest::for_failed_query(
            BuiltinLanguage::English,
            &target,
            "sqlite",
            sql,
            error,
        )
        .expect("valid actual request");
        assert_eq!(actual.sql, expected_sql);
        assert_eq!(actual.error_message, expected_error);
        assert_eq!(actual.target, target);
        assert_eq!(actual.language, BuiltinLanguage::English);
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
