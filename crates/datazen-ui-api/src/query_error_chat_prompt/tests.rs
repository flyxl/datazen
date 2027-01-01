use super::*;

#[test]
fn real_prompt_bounds_are_pinned() {
    assert_eq!(MAX_PROMPT_SQL_LENGTH, 4_000);
    assert_eq!(MAX_PROMPT_ERROR_LENGTH, 4_000);
}

#[test]
fn the_prompt_keeps_the_exact_line_layout() {
    let prompt = build_native_query_error_chat_prompt(
        "SELECT 1",
        "boom",
        "postgresql",
        "app",
        Some("public"),
    );
    assert_eq!(
        prompt,
        [
            "I need help understanding and fixing a database query error.",
            "",
            "Database type: postgresql",
            "Database: app",
            "Schema: public",
            "",
            "SQL:",
            "```sql",
            "SELECT 1",
            "```",
            "",
            "Error:",
            "```",
            "boom",
            "```",
        ]
        .join("\n")
    );
}

#[test]
fn an_absent_schema_drops_only_the_schema_line() {
    let prompt =
        build_native_query_error_chat_prompt("SELECT 1", "boom", "postgresql", "app", None);
    assert!(!prompt.contains("Schema:"));
    assert!(prompt.contains("Database type: postgresql\nDatabase: app\n\nSQL:"));
}

#[test]
fn native_query_error_prompt_redacts_sensitive_sql_and_error_without_session_identity() {
    let prompt = build_native_query_error_chat_prompt(
        "SELECT 'password=fixture-secret'",
        "token=error-secret",
        "postgresql",
        "app",
        None,
    );
    assert!(prompt.contains("Database type: postgresql"));
    assert!(prompt.contains("Database: app"));
    assert!(prompt.contains("[REDACTED]"));
    assert!(!prompt.contains("fixture-secret"));
    assert!(!prompt.contains("error-secret"));
}

#[test]
fn sql_and_error_are_capped_independently_by_utf16_units() {
    let prompt = build_native_query_error_chat_prompt(
        &"a".repeat(4_010),
        &"e".repeat(4_005),
        "postgresql",
        "app",
        Some("public"),
    );
    assert!(prompt.contains(&format!("```sql\n{}\n```", "a".repeat(4_000))));
    assert!(!prompt.contains(&"a".repeat(4_001)));
    assert!(prompt.contains(&format!("```\n{}\n```", "e".repeat(4_000))));
    assert!(!prompt.contains(&"e".repeat(4_001)));
}

#[test]
fn actual_draft_keeps_non_bmp_utf16_bounds() {
    let prompt = build_native_query_error_chat_prompt(
        &"😀".repeat(2001),
        &"界".repeat(4001),
        "postgresql",
        "app",
        None,
    );
    assert!(prompt.contains(&format!("```sql\n{}\n```", "😀".repeat(2000))));
    assert!(!prompt.contains(&"😀".repeat(2001)));
    assert!(prompt.contains(&format!("```\n{}\n```", "界".repeat(4000))));
    assert!(!prompt.contains(&"界".repeat(4001)));
}

#[test]
fn crate_root_reexports_the_real_prompt_and_bounds() {
    assert_eq!(crate::MAX_PROMPT_SQL_LENGTH, 4_000);
    assert_eq!(crate::MAX_PROMPT_ERROR_LENGTH, 4_000);
    assert!(crate::build_native_query_error_chat_prompt(
        "SELECT 1",
        "boom",
        "postgresql",
        "app",
        Some("public")
    )
    .contains("Database type: postgresql"));
}
