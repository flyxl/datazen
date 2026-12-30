//! The live editor uses the dialect adapter to quote completion candidates.

use datazen_ui::components::sql_editor::completion::SqlCompletionDialect;

#[test]
fn dialect_facade_quotes_folds_and_gates() {
    let pg = SqlCompletionDialect::for_dialect_id("postgresql");
    let mysql = SqlCompletionDialect::for_dialect_id("mysql");
    let unknown = SqlCompletionDialect::for_dialect_id("not-a-dialect");

    // Quote styles: double quotes (escaped), backticks, and the unknown-id
    // fallback resolving to standard.
    assert_eq!(pg.quote_identifier("order"), "\"order\"");
    assert_eq!(pg.quote_identifier("we\"ird"), "\"we\"\"ird\"");
    assert_eq!(mysql.quote_identifier("order"), "`order`");
    assert_eq!(unknown.quote_identifier("x"), "\"x\"");

    // Folding: postgres folds lower, comparison is fold-equality.
    assert_eq!(pg.fold_unquoted_identifier("Users"), "users");
    assert!(pg.compare_identifiers("Users", "users"));
    assert!(!pg.compare_identifiers("users", "orders"));

    // The must-quote gate: reserved words quote, non-plain names quote,
    // fold-case drift quotes, plain lowercase names do not.
    assert!(pg.should_quote_identifier("order"));
    assert!(pg.should_quote_identifier("has-dash"));
    assert!(pg.should_quote_identifier("MixedCase"));
    assert!(!pg.should_quote_identifier("name"));
    assert!(!mysql.should_quote_identifier("name"));
}
