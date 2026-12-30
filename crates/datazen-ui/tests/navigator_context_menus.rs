use datazen_ui::views::navigator::utils::{
    extract_error_message, quote_relation_name, resolve_drop_database_fallback,
};
use serde_json::json;

#[test]
fn quote_relation_name_uses_the_drivers_quote_char() {
    // PostgreSQL default.
    assert_eq!(
        quote_relation_name("users", Some("public"), "\""),
        "\"public\".\"users\""
    );
    assert_eq!(quote_relation_name("users", None, "\""), "\"users\"");
    // MySQL backticks, doubled inside.
    assert_eq!(quote_relation_name("ta`ble", None, "`"), "`ta``ble`");
    // SQL Server brackets.
    assert_eq!(
        quote_relation_name("or]der", Some("sc]h"), "["),
        "[sc]]h].[or]]der]"
    );
    // A driver with no quoting (Redis) gets the name as-is.
    assert_eq!(quote_relation_name("users", None, ""), "users");
}

#[test]
fn extract_error_message_prefers_the_message_shapes() {
    assert_eq!(extract_error_message(&json!("boom"), "fallback"), "boom");
    assert_eq!(extract_error_message(&json!("  "), "fallback"), "fallback");
    assert_eq!(
        extract_error_message(&json!({ "message": "driver said no" }), "fallback"),
        "driver said no"
    );
    assert_eq!(
        extract_error_message(&json!({ "message": "" }), "fallback"),
        "fallback"
    );
    assert_eq!(
        extract_error_message(&json!({ "code": 42 }), "fallback"),
        "fallback"
    );
    assert_eq!(extract_error_message(&json!(null), "fallback"), "fallback");
}

#[test]
fn the_drop_fallback_prefers_postgres_then_the_configured_then_anything() {
    let dbs = |names: &[&str]| -> Vec<String> { names.iter().map(|s| (*s).to_owned()).collect() };
    // postgres first, even mid-list.
    assert_eq!(
        resolve_drop_database_fallback(&dbs(&["db1", "postgres", "db2"]), "db1", Some("db2")),
        Some("postgres".into())
    );
    // Dropping postgres itself skips it.
    assert_eq!(
        resolve_drop_database_fallback(&dbs(&["db1", "postgres"]), "postgres", Some("db1")),
        Some("db1".into())
    );
    // No postgres: the configured database, when it is not the dropped one.
    assert_eq!(
        resolve_drop_database_fallback(&dbs(&["db1", "db2"]), "db1", Some("db2")),
        Some("db2".into())
    );
    // The configured db is the dropped one: fall through to any other.
    assert_eq!(
        resolve_drop_database_fallback(&dbs(&["db1", "db2"]), "db1", Some("db1")),
        Some("db2".into())
    );
    // Whitespace-only configured db reads as absent.
    assert_eq!(
        resolve_drop_database_fallback(&dbs(&["db1", "db2"]), "db1", Some("  ")),
        Some("db2".into())
    );
    // The last database standing: nowhere to go.
    assert_eq!(
        resolve_drop_database_fallback(&dbs(&["db1"]), "db1", None),
        None
    );
    assert_eq!(resolve_drop_database_fallback(&[], "db1", None), None);
}
