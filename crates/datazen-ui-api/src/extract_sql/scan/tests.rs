use super::*;

#[test]
fn statement_keywords_require_a_word_boundary() {
    for keyword in SQL_KEYWORDS {
        assert!(starts_sql_statement(keyword));
        assert!(starts_sql_statement(&format!("  {keyword}\nnext")));
    }
    assert!(starts_sql_statement("SELECT * FROM t"));
    assert!(!starts_sql_statement("SELECTED * FROM t"));
    assert!(!starts_sql_statement("select_1"));
    assert!(!starts_sql_statement("  -- SELECT"));
    assert!(looks_like_sql("explain select 1"));
    assert!(!looks_like_sql(""));
}

#[test]
fn fence_tags_are_case_insensitive_and_require_a_newline() {
    assert!(find_fence("```sql\nSELECT 1\n```", true, true).is_some());
    assert!(find_fence("```SQL\nSELECT 1\n```", true, true).is_some());
    assert!(find_fence("```postgresql\nSELECT 1\n```", true, true).is_some());
    assert!(find_fence("```sqlite\nSELECT 1\n```", true, true).is_some());
    assert!(find_fence("```sql SELECT 1```", true, true).is_none());
    assert!(find_fence("```json\n{}\n```", true, true).is_none());
    assert!(find_fence("```json\n{}\n```", false, true).is_none());
    assert!(find_fence("```\n{}\n```", false, true).is_some());
}

#[test]
fn closed_and_unclosed_fences_are_both_supported() {
    assert_eq!(
        find_fence("```sql\nSELECT 1\n```", true, true).as_deref(),
        Some("SELECT 1\n")
    );
    assert_eq!(
        find_fence("```sql\nSELECT 1", true, false).as_deref(),
        Some("SELECT 1")
    );
    assert_eq!(
        find_fence("```\nSELECT 2\n```", false, true).as_deref(),
        Some("SELECT 2\n")
    );
    assert_eq!(
        find_fence("```\nSELECT 2", false, false).as_deref(),
        Some("SELECT 2")
    );
}

#[test]
fn the_first_satisfying_marker_wins() {
    assert_eq!(
        find_fence("```json\n{}\n```\n```sql\nSELECT 1\n```", true, true).as_deref(),
        Some("SELECT 1\n")
    );
}

#[test]
fn continuation_keywords_need_the_exact_delimiter() {
    assert!(is_sql_continuation("FROM users"));
    assert!(is_sql_continuation("FROM\tusers"));
    assert!(is_sql_continuation("WHERE"));
    assert!(!is_sql_continuation("FROMAGE users"));
    assert!(is_sql_continuation("  nested"));
    assert!(!is_sql_continuation("Note: something"));
    assert!(is_sql_continuation("  Note something"));
    assert!(is_sql_continuation(")"));
    assert!(is_sql_continuation(","));
    assert!(is_sql_continuation(";"));
    assert!(is_sql_continuation("( x = 1"));
    assert!(is_sql_continuation("- x = 1"));
    assert!(is_sql_continuation("+ x = 1"));
    assert!(is_sql_continuation("* x = 1"));
    assert!(is_sql_continuation("/ x = 1"));
    assert!(is_sql_continuation("% x = 1"));
    assert!(is_sql_continuation("| x = 1"));
    assert!(is_sql_continuation("& x = 1"));
    assert!(is_sql_continuation("AND x = 1"));
    assert!(!is_sql_continuation("random prose"));
}

#[test]
fn line_extraction_keeps_original_indentation_and_blank_lines_in_block() {
    let text = "intro\nSELECT a,\n  b\nFROM t;\n\nnope\nSELECT 2";
    assert_eq!(extract_sql_lines(text), "SELECT a,\nSELECT 2");
    assert_eq!(extract_sql_lines("nothing here"), "");
}
