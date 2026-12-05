//! Product-linked SQLite framing evidence for a future editor targeting oracle.
//! No statement is executed, and no database or editor setting is created.
use std::{ffi::CStr, ops::Range};

use datazen_driver_sqlite::sqlite_statement_ranges;

fn evidence(sql: &str, expected: &[Range<usize>]) {
    let actual = sqlite_statement_ranges(sql).expect("the linked SQLite parser must frame the document");
    assert_eq!(actual, expected);
    for span in actual {
        assert!(sql.get(span.clone()).is_some(), "non-scalar framing: {span:?}");
        if span.end != sql.len() {
            assert_eq!(sql.as_bytes()[span.end], b';', "boundary must be a real ASCII separator");
        }
    }
}

#[test]
fn complete_cte_and_quoted_semicolons_keep_exact_utf8_coordinates() {
    let leading = "SELECT 0";
    let cte = "\n WITH x AS (SELECT '😀;a''b' AS [a;b]) SELECT * FROM x \t";
    let last = " SELECT 7";
    let sql = format!("{leading};{cte};{last};");
    let cte_start = leading.len() + 1;
    let last_start = cte_start + cte.len() + 1;
    evidence(&sql, &[0..leading.len(), cte_start..last_start - 1, last_start..sql.len() - 1]);
}

#[test]
fn duplicate_sql_owns_different_ranges_and_comment_final_semicolon_is_not_separator() {
    let first = "SELECT 1";
    let second = " /* ; note */ SELECT 1";
    let trailing = " SELECT 1 -- note ;";
    let sql = format!("{first};{second};{trailing}");
    let second_start = first.len() + 1;
    let third_start = second_start + second.len() + 1;
    let spans = [0..first.len(), second_start..third_start - 1, third_start..sql.len()];
    evidence(&sql, &spans);
    assert_eq!(&sql[spans[2].clone()], trailing);
    let duplicates = "SELECT 1; SELECT 1;";
    evidence(duplicates, &[0..8, 9..18]);
}

#[test]
fn trigger_frames_once_despite_internal_semicolons_and_incomplete_suffix_never_admits_prefix() {
    let trigger = "CREATE TRIGGER t AFTER INSERT ON r BEGIN SELECT 5; SELECT 6; END";
    let sql = format!("{trigger}; SELECT 7;");
    evidence(&sql, &[0..trigger.len(), trigger.len() + 1..sql.len() - 1]);
    assert!(sqlite_statement_ranges("SELECT 1;\0 SELECT 2").is_err());
    assert!(sqlite_statement_ranges("SELECT 1; SELECT 'unterminated;").is_err());
    assert!(sqlite_statement_ranges("SELECT 1; CREATE TRIGGER t AFTER INSERT ON r BEGIN SELECT 5;").is_err());

    // SAFETY: SQLite returns a static nul-terminated linked library version.
    let linked = unsafe { CStr::from_ptr(libsqlite3_sys::sqlite3_libversion()) }
        .to_str()
        .expect("SQLite version is ASCII");
    assert!(!linked.is_empty());
    eprintln!("linked SQLite parser version: {linked}");
}
