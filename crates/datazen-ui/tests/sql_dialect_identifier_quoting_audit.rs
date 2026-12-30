//! Identifier quoting, escaping and reserved words for the completion engine.
use datazen_ui::support::sql_dialects as sd;
use datazen_ui::support::sql_dialects::dialect_profile::{
    resolve_dialect_profile, DeclaredSqlDialectProfile, FoldCase, QuoteStyle,
};

// ---- identifierQuoting (the React file's rules, one test each) ---------------

#[test]
fn quoting_rules_follow_react_identifier_quoting() {
    // foldIdentifier is the case fold only.
    assert_eq!(sd::fold_identifier("Users", FoldCase::Lower), "users");
    assert_eq!(sd::fold_identifier("Users", FoldCase::Upper), "USERS");
    assert_eq!(sd::fold_identifier("Users", FoldCase::Preserve), "Users");

    // needsQuoting: empty quotes; 'none' never quotes; non-plain quotes.
    assert!(sd::needs_quoting(
        "",
        QuoteStyle::Double,
        FoldCase::Lower,
        None
    ));
    assert!(!sd::needs_quoting(
        "order",
        QuoteStyle::None,
        FoldCase::Lower,
        None
    ));
    assert!(sd::needs_quoting(
        "with space",
        QuoteStyle::Double,
        FoldCase::Lower,
        None
    ));
    assert!(sd::needs_quoting(
        "9lives",
        QuoteStyle::Double,
        FoldCase::Lower,
        None
    ));
    assert!(sd::needs_quoting(
        "a-b",
        QuoteStyle::Double,
        FoldCase::Lower,
        None
    ));
    // `$` is a plain-identifier character in the React regex.
    assert!(!sd::needs_quoting(
        "c$",
        QuoteStyle::Double,
        FoldCase::Lower,
        None
    ));
    // Reserved words quote (checked through the lowercase).
    assert!(sd::needs_quoting(
        "FROM",
        QuoteStyle::Double,
        FoldCase::Lower,
        None
    ));
    assert!(sd::needs_quoting(
        "from",
        QuoteStyle::Double,
        FoldCase::Lower,
        None
    ));
    assert!(!sd::needs_quoting(
        "fr om",
        QuoteStyle::None,
        FoldCase::Lower,
        None
    ));
    // Extra reserved words only when provided.
    assert!(!sd::needs_quoting(
        "lateral_join",
        QuoteStyle::Double,
        FoldCase::Lower,
        None
    ));
    let extras = vec!["lateral_join".to_string()];
    assert!(sd::needs_quoting(
        "lateral_join",
        QuoteStyle::Double,
        FoldCase::Lower,
        Some(&extras)
    ));
    assert!(!sd::needs_quoting(
        "other",
        QuoteStyle::Double,
        FoldCase::Lower,
        Some(&extras)
    ));
    // Case that folding would change quotes; preserve never does.
    assert!(sd::needs_quoting(
        "Col",
        QuoteStyle::Double,
        FoldCase::Lower,
        None
    ));
    assert!(sd::needs_quoting(
        "col",
        QuoteStyle::Double,
        FoldCase::Upper,
        None
    ));
    assert!(!sd::needs_quoting(
        "Col",
        QuoteStyle::Double,
        FoldCase::Preserve,
        None
    ));

    // wrapQuoted doubles the inner delimiter for double and bracket.
    assert_eq!(sd::wrap_quoted("a\"b", QuoteStyle::Double), "\"a\"\"b\"");
    assert_eq!(sd::wrap_quoted("a]b", QuoteStyle::Bracket), "[a]]b]");
    assert_eq!(sd::wrap_quoted("a`b", QuoteStyle::Backtick), "`a`b`");
    // quoteIdentifierForDialect honours 'none' and the profile's style.
    let profile = resolve_dialect_profile("mysql", None);
    assert_eq!(
        sd::quote_identifier_for_dialect("users", &profile),
        "`users`"
    );
    let declared_none = DeclaredSqlDialectProfile {
        quote_style: Some(QuoteStyle::None),
        ..DeclaredSqlDialectProfile::default()
    };
    let none_profile = resolve_dialect_profile("mysql", Some(&declared_none));
    assert_eq!(
        sd::quote_identifier_for_dialect("users", &none_profile),
        "users"
    );
}

#[test]
fn reserved_keyword_table_matches_react_rows() {
    // Every keyword the React Set carries answers true, exactly once each.
    for kw in sd::SQL_RESERVED_IDENTIFIER_KEYWORDS {
        assert!(sd::is_reserved_keyword(kw), "{kw} must be in the table");
    }
    // Near-misses and casing.
    assert!(!sd::is_reserved_keyword("selects"));
    assert!(!sd::is_reserved_keyword(""));
    assert!(
        !sd::is_reserved_keyword("SELECT"),
        "the table is lowercase-exact"
    );
    // The full React count (identifierQuoting.ts's Set literal size).
    assert_eq!(sd::SQL_RESERVED_IDENTIFIER_KEYWORDS.len(), 108);
}
