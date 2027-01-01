use super::*;

#[test]
fn scans_words_parens_and_semicolons_with_depth() {
    let tokens = scan_sql("SELECT * FROM t WHERE (a=1); DROP TABLE x");
    let kinds: Vec<_> = tokens.iter().map(|tok| tok.kind).collect();
    assert!(kinds.contains(&SqlTokenKind::Semicolon));
    assert!(kinds.contains(&SqlTokenKind::OpenParen));
    assert!(kinds.contains(&SqlTokenKind::CloseParen));
    let semi = tokens
        .iter()
        .find(|tok| tok.kind == SqlTokenKind::Semicolon)
        .unwrap();
    assert_eq!(semi.paren_depth, 0);
    let drop = tokens.iter().find(|tok| tok.text == "DROP").unwrap();
    assert_eq!(drop.text, "DROP");
}

#[test]
fn semicolons_inside_literals_and_comments_are_not_tokens() {
    let tokens = scan_sql("SELECT 'a;b', \"c;d\"; /* e;f */ SELECT 1 -- g;h\n; SELECT 2");
    let semis: Vec<_> = tokens
        .iter()
        .filter(|tok| tok.kind == SqlTokenKind::Semicolon)
        .collect();
    assert_eq!(semis.len(), 2);
}

#[test]
fn handles_bracket_backtick_and_dollar_quotes() {
    let tokens = scan_sql("SELECT [a;b], `c;d`, $tag$e;f$tag$; SELECT 2");
    assert_eq!(
        tokens
            .iter()
            .filter(|tok| tok.kind == SqlTokenKind::Semicolon)
            .count(),
        1
    );
    assert!(tokens
        .iter()
        .any(|tok| tok.kind == SqlTokenKind::BracketQuoted));
    assert!(tokens
        .iter()
        .any(|tok| tok.kind == SqlTokenKind::BacktickQuoted));
    assert!(tokens
        .iter()
        .any(|tok| tok.kind == SqlTokenKind::DollarQuoted));
}

#[test]
fn fullwidth_latin_maps_to_ascii() {
    assert_eq!(normalize_fullwidth("ＤＲＯＰ"), "DROP");
    assert_eq!(normalize_fullwidth("SELECT 你好"), "SELECT 你好");
    assert_eq!(normalize_fullwidth(""), "");
}
