
use datazen_ui::components::sql_editor::completion::SqlCompletionDialect;

#[test]
fn dialect_facade_quotes_folds_and_gates() {
    let pg = SqlCompletionDialect::for_dialect_id("postgresql");
    let mysql = SqlCompletionDialect::for_dialect_id("mysql");
    let unknown = SqlCompletionDialect::for_dialect_id("not-a-dialect");

    assert_eq!(pg.quote_identifier("order"), "\"order\"");
    assert_eq!(pg.quote_identifier("we\"ird"), "\"we\"\"ird\"");
    assert_eq!(mysql.quote_identifier("order"), "`order`");
    assert_eq!(unknown.quote_identifier("x"), "\"x\"");

    assert_eq!(pg.fold_unquoted_identifier("Users"), "users");
    assert!(pg.compare_identifiers("Users", "users"));
    assert!(!pg.compare_identifiers("users", "orders"));

    assert!(pg.should_quote_identifier("order"));
    assert!(pg.should_quote_identifier("has-dash"));
    assert!(pg.should_quote_identifier("MixedCase"));
    assert!(!pg.should_quote_identifier("name"));
    assert!(!mysql.should_quote_identifier("name"));
}
